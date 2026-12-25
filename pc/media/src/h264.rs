//! H.264 through Windows Media Foundation: the system decoder for incoming video and the system
//! encoder for self-tests. Both exchange tightly packed NV12 and Annex-B byte streams.

use anyhow::{Context, Result, bail};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::core::Interface;

/// A decoded picture: tightly packed NV12 (Y plane, then interleaved UV), even dimensions.
#[derive(Clone, Debug)]
pub struct Nv12Frame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl Nv12Frame {
    pub fn new(width: u32, height: u32) -> Self {
        let mut data = vec![16u8; (width * height * 3 / 2) as usize];
        data[(width * height) as usize..].fill(128);
        Self { width, height, data }
    }
}

/// Per-thread COM and Media Foundation start-up, released when the thread ends.
pub struct MfThread(());

impl MfThread {
    pub fn enter() -> Result<Self> {
        // SAFETY: plain initialization calls; balanced by Drop on the same thread.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).context("Media Foundation is unavailable")?;
        }
        Ok(Self(()))
    }
}

impl Drop for MfThread {
    fn drop(&mut self) {
        // SAFETY: balances MFStartup in `enter`.
        unsafe {
            let _ = MFShutdown();
        }
    }
}

fn frame_size(width: u32, height: u32) -> u64 {
    (u64::from(width) << 32) | u64::from(height)
}

fn sample_from(bytes: &[u8], time: i64, duration: i64) -> Result<IMFSample> {
    // SAFETY: the buffer is locked only while copying `bytes.len()` bytes into it.
    unsafe {
        let buffer = MFCreateMemoryBuffer(bytes.len() as u32)?;
        let mut pointer = std::ptr::null_mut();
        buffer.Lock(&mut pointer, None, None)?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer, bytes.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(bytes.len() as u32)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(time)?;
        sample.SetSampleDuration(duration)?;
        Ok(sample)
    }
}

fn read_sample(sample: &IMFSample) -> Result<Vec<u8>> {
    // SAFETY: the contiguous buffer is locked while its current length is copied out.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let mut pointer = std::ptr::null_mut();
        let mut length = 0u32;
        buffer.Lock(&mut pointer, None, Some(&mut length))?;
        let bytes = std::slice::from_raw_parts(pointer, length as usize).to_vec();
        buffer.Unlock()?;
        Ok(bytes)
    }
}

enum Output {
    Sample(IMFSample),
    NeedInput,
    StreamChange,
}

fn process_output(transform: &IMFTransform, allocate: Option<u32>) -> Result<Output> {
    // SAFETY: the output buffer array lives on this stack frame; any returned events are released.
    unsafe {
        let sample = match allocate {
            Some(size) => {
                let sample = MFCreateSample()?;
                sample.AddBuffer(&MFCreateMemoryBuffer(size)?)?;
                Some(sample)
            }
            None => None,
        };
        let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
            dwStreamID: 0,
            pSample: std::mem::ManuallyDrop::new(sample),
            dwStatus: 0,
            pEvents: std::mem::ManuallyDrop::new(None),
        }];
        let mut status = 0u32;
        let result = transform.ProcessOutput(0, &mut buffers, &mut status);
        let produced = std::mem::ManuallyDrop::take(&mut buffers[0].pSample);
        drop(std::mem::ManuallyDrop::take(&mut buffers[0].pEvents));
        match result {
            Ok(()) => produced.map(Output::Sample).context("decoder returned no picture"),
            Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => Ok(Output::NeedInput),
            Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => Ok(Output::StreamChange),
            Err(e) => Err(e.into()),
        }
    }
}

fn output_allocation(transform: &IMFTransform) -> Result<Option<u32>> {
    // SAFETY: simple query on a live transform.
    unsafe {
        let info = transform.GetOutputStreamInfo(0)?;
        let provides = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0 as u32);
        Ok(if provides != 0 { None } else { Some(info.cbSize.max(1)) })
    }
}

/// The Windows H.264 decoder in low-latency mode, producing NV12.
pub struct Decoder {
    transform: IMFTransform,
    allocate: Option<u32>,
    width: u32,
    height: u32,
    stride: u32,
    rows: u32,
    time: i64,
}

impl Decoder {
    pub fn new() -> Result<Self> {
        // SAFETY: COM creation and media type setup on the calling MF thread.
        unsafe {
            let transform: IMFTransform =
                CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER).context("The Windows H.264 decoder is unavailable")?;
            if let Ok(attributes) = transform.GetAttributes() {
                let _ = attributes.SetUINT32(&MF_LOW_LATENCY, 1);
            }
            let input = MFCreateMediaType()?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            transform.SetInputType(0, &input, 0).context("H.264 input rejected")?;
            let mut decoder = Self { transform, allocate: None, width: 0, height: 0, stride: 0, rows: 0, time: 0 };
            decoder.select_output()?;
            let _ = decoder.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
            let _ = decoder.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
            Ok(decoder)
        }
    }

    fn select_output(&mut self) -> Result<()> {
        // SAFETY: enumerating and setting output types on a live transform.
        unsafe {
            let mut index = 0;
            loop {
                let candidate = self.transform.GetOutputAvailableType(0, index).context("NV12 output unavailable")?;
                if candidate.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12 {
                    self.transform.SetOutputType(0, &candidate, 0)?;
                    if let Ok(size) = candidate.GetUINT64(&MF_MT_FRAME_SIZE) {
                        self.stride = (size >> 32) as u32;
                        self.rows = size as u32;
                        self.width = self.stride;
                        self.height = self.rows;
                    }
                    if let Ok(stride) = candidate.GetUINT32(&MF_MT_DEFAULT_STRIDE) {
                        if stride as i32 > 0 {
                            self.stride = stride;
                        }
                    }
                    let mut aperture = MFVideoArea::default();
                    let bytes = std::slice::from_raw_parts_mut((&mut aperture as *mut MFVideoArea).cast::<u8>(), size_of::<MFVideoArea>());
                    if candidate.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, None).is_ok()
                        && aperture.Area.cx > 0
                        && aperture.Area.cy > 0
                        && aperture.OffsetX.value == 0
                        && aperture.OffsetY.value == 0
                    {
                        self.width = aperture.Area.cx as u32;
                        self.height = aperture.Area.cy as u32;
                    }
                    self.allocate = output_allocation(&self.transform)?;
                    return Ok(());
                }
                index += 1;
            }
        }
    }

    /// Decodes one access unit (Annex-B). Returns every picture that became ready.
    pub fn decode(&mut self, access_unit: &[u8]) -> Result<Vec<Nv12Frame>> {
        self.time += 333_333;
        let sample = sample_from(access_unit, self.time, 333_333)?;
        // SAFETY: feeding a valid sample to a live transform.
        let accepted = unsafe { self.transform.ProcessInput(0, &sample, 0) };
        let mut pictures = Vec::new();
        if let Err(error) = accepted {
            if error.code() != MF_E_NOTACCEPTING {
                return Err(error).context("The decoder rejected the video");
            }
            self.drain_into(&mut pictures)?;
            // SAFETY: as above.
            unsafe { self.transform.ProcessInput(0, &sample, 0)? };
        }
        self.drain_into(&mut pictures)?;
        Ok(pictures)
    }

    fn drain_into(&mut self, pictures: &mut Vec<Nv12Frame>) -> Result<()> {
        for _ in 0..8 {
            match process_output(&self.transform, self.allocate)? {
                Output::NeedInput => return Ok(()),
                Output::StreamChange => self.select_output()?,
                Output::Sample(sample) => {
                    if let Some(frame) = self.extract(&sample)? {
                        pictures.push(frame);
                    }
                }
            }
        }
        Ok(())
    }

    fn extract(&self, sample: &IMFSample) -> Result<Option<Nv12Frame>> {
        let (width, height, stride, rows) = (self.width & !1, self.height & !1, self.stride, self.rows);
        if width == 0 || height == 0 {
            return Ok(None);
        }
        let bytes = read_sample(sample)?;
        let needed = stride as usize * rows as usize * 3 / 2;
        if bytes.len() < needed || stride < width || rows < height {
            bail!("decoded picture is smaller than its format");
        }
        let mut data = Vec::with_capacity((width * height * 3 / 2) as usize);
        for y in 0..height as usize {
            let start = y * stride as usize;
            data.extend_from_slice(&bytes[start..start + width as usize]);
        }
        let uv = stride as usize * rows as usize;
        for y in 0..(height / 2) as usize {
            let start = uv + y * stride as usize;
            data.extend_from_slice(&bytes[start..start + width as usize]);
        }
        Ok(Some(Nv12Frame { width, height, data }))
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: best-effort stream shutdown on a live transform.
        unsafe {
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
        }
    }
}

/// The Windows H.264 encoder, used to produce real phone-like streams for self-tests.
pub struct Encoder {
    transform: IMFTransform,
    allocate: Option<u32>,
    width: u32,
    height: u32,
    time: i64,
}

impl Encoder {
    pub fn new(width: u32, height: u32, fps: u32, bitrate: u32) -> Result<Self> {
        // SAFETY: COM creation and media type setup on the calling MF thread.
        unsafe {
            let transform: IMFTransform =
                CoCreateInstance(&CLSID_MSH264EncoderMFT, None, CLSCTX_INPROC_SERVER).context("The Windows H.264 encoder is unavailable")?;
            let output = MFCreateMediaType()?;
            output.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            output.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            output.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
            output.SetUINT64(&MF_MT_FRAME_SIZE, frame_size(width, height))?;
            output.SetUINT64(&MF_MT_FRAME_RATE, frame_size(fps, 1))?;
            output.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            output.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Base.0 as u32)?;
            transform.SetOutputType(0, &output, 0).context("encoder output rejected")?;
            let input = MFCreateMediaType()?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            input.SetUINT64(&MF_MT_FRAME_SIZE, frame_size(width, height))?;
            input.SetUINT64(&MF_MT_FRAME_RATE, frame_size(fps, 1))?;
            input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            transform.SetInputType(0, &input, 0).context("encoder input rejected")?;
            let allocate = output_allocation(&transform)?;
            let _ = transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
            let _ = transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
            Ok(Self { transform, allocate, width, height, time: 0 })
        }
    }

    /// Encodes one NV12 picture; returns any Annex-B access units that became ready.
    pub fn encode(&mut self, frame: &Nv12Frame) -> Result<Vec<Vec<u8>>> {
        if frame.width != self.width || frame.height != self.height {
            bail!("frame size changed");
        }
        self.time += 333_333;
        let sample = sample_from(&frame.data, self.time, 333_333)?;
        // SAFETY: feeding a valid sample to a live transform.
        unsafe { self.transform.ProcessInput(0, &sample, 0)? };
        self.collect()
    }

    pub fn request_keyframe(&self) {
        // SAFETY: ICodecAPI is optional; failures are ignored.
        unsafe {
            if let Ok(codec) = self.transform.cast::<ICodecAPI>() {
                let value = windows::Win32::System::Variant::VARIANT::from(1u32);
                let _ = codec.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &value);
            }
        }
    }

    pub fn flush(&mut self) -> Result<Vec<Vec<u8>>> {
        // SAFETY: draining a live transform.
        unsafe { self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)? };
        self.collect()
    }

    fn collect(&mut self) -> Result<Vec<Vec<u8>>> {
        let mut units = Vec::new();
        for _ in 0..16 {
            match process_output(&self.transform, self.allocate)? {
                Output::NeedInput => break,
                Output::StreamChange => self.allocate = output_allocation(&self.transform)?,
                Output::Sample(sample) => units.push(read_sample(&sample)?),
            }
        }
        Ok(units)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A moving test card: a bright square sweeping across a mid-grey field.
    pub fn test_card(width: u32, height: u32, index: u32) -> Nv12Frame {
        let mut frame = Nv12Frame::new(width, height);
        let side = height / 4;
        let left = (index * 16) % (width - side);
        for y in height / 3..height / 3 + side {
            for x in left..left + side {
                frame.data[(y * width + x) as usize] = 220;
            }
        }
        for y in 0..height {
            for x in 0..width {
                let i = (y * width + x) as usize;
                if frame.data[i] == 16 {
                    frame.data[i] = 110;
                }
            }
        }
        frame
    }

    #[test]
    fn windows_codecs_round_trip_a_moving_picture() {
        let _mf = MfThread::enter().unwrap();
        let (width, height) = (640, 360);
        let mut encoder = Encoder::new(width, height, 30, 2_000_000).unwrap();
        let mut decoder = Decoder::new().unwrap();
        let mut decoded = Vec::new();
        for i in 0..30 {
            for unit in encoder.encode(&test_card(width, height, i)).unwrap() {
                assert!(unit.starts_with(&[0, 0, 0, 1]) || unit.starts_with(&[0, 0, 1]), "Annex-B output");
                decoded.extend(decoder.decode(&unit).unwrap());
            }
        }
        for unit in encoder.flush().unwrap() {
            decoded.extend(decoder.decode(&unit).unwrap());
        }
        assert!(decoded.len() >= 20, "decoded {} of 30 pictures", decoded.len());
        let last = decoded.last().unwrap();
        assert_eq!((last.width, last.height), (width, height), "display aperture, not the 16-aligned coded size");
        assert_eq!(last.data.len(), (width * height * 3 / 2) as usize);
        let bright = last.data[..(width * height) as usize].iter().filter(|&&v| v > 190).count();
        assert!(bright > 1000, "the bright square survives the round trip");
    }

    #[test]
    fn decoder_handles_1080p_and_reports_display_size() {
        let _mf = MfThread::enter().unwrap();
        let mut encoder = Encoder::new(1920, 1080, 30, 6_000_000).unwrap();
        let mut decoder = Decoder::new().unwrap();
        let mut decoded = Vec::new();
        for i in 0..6 {
            for unit in encoder.encode(&test_card(1920, 1080, i)).unwrap() {
                decoded.extend(decoder.decode(&unit).unwrap());
            }
        }
        for unit in encoder.flush().unwrap() {
            decoded.extend(decoder.decode(&unit).unwrap());
        }
        let frame = decoded.last().expect("a 1080p picture");
        assert_eq!((frame.width, frame.height), (1920, 1080));
    }

    #[test]
    fn garbage_input_fails_without_crashing() {
        let _mf = MfThread::enter().unwrap();
        let mut decoder = Decoder::new().unwrap();
        for _ in 0..5 {
            let _ = decoder.decode(&[0, 0, 0, 1, 0x65, 0xFF, 0x00, 0x12, 0x34]);
        }
    }
}
