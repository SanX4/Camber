//! The handoff to "Camber Camera", the Media Foundation virtual camera installed with Camber.
//!
//! Frame ABI 2, shared with the installed camera source (`Camber.Camera.dll`):
//! the source creates `Global\Camber.<SID>` (a 4096-byte header followed by up to 1920×1080 NV12)
//! and the mutex `<name>.lock`. This process writes frames under the mutex, then bumps `seq` and
//! sets `enabled`. A frame is shown only when the header carries the SHA-256 digest of a 32-byte
//! token that this process also hands to the source through `SendCameraProperty`, so no other
//! process can inject pixels. Output turns neutral when disabled or when a frame is 1 s old.

use anyhow::{Context, Result, bail};
use rand::RngCore;
use sha2::{Digest, Sha256};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::Media::KernelStreaming::KSPROPERTY_TYPE_SET;
use windows::Win32::Media::MediaFoundation::{
    IMFVirtualCamera, MFCreateVirtualCamera, MFVirtualCameraAccess_CurrentUser, MFVirtualCameraLifetime_System,
    MFVirtualCameraType_SoftwareCameraSource,
};
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW, GetSecurityInfo, SE_KERNEL_OBJECT};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetTokenInformation, IsValidSid, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows::Win32::System::Memory::{FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenMutexW, OpenProcessToken, ReleaseMutex, SYNCHRONIZATION_ACCESS_RIGHTS, WaitForSingleObject,
};
use windows::core::{GUID, HSTRING, PCWSTR, PWSTR};

use crate::h264::Nv12Frame;

pub const SHARED_MAGIC: u32 = 0x4341_4D42;
pub const SHARED_VERSION: u32 = 2;
pub const HEADER_BYTES: usize = 4096;
pub const MAX_WIDTH: usize = 1920;
pub const MAX_HEIGHT: usize = 1080;
pub const SHARED_BYTES: usize = HEADER_BYTES + MAX_WIDTH * MAX_HEIGHT * 3 / 2;

pub const CAMERA_CLSID: &str = "{6822F780-10B7-490C-9169-BE18BA49D653}";
pub const CAMERA_NAME: &str = "Camber Camera";
const MAPPING_ATTRIBUTE: GUID = GUID::from_u128(0xce642b08_591e_48ce_82e3_8a52acdbe991);
const OWNER_ATTRIBUTE: GUID = GUID::from_u128(0x74d3467d_f1d2_4846_9484_626bd22dad20);
const OWNERSHIP_PROPERTY_SET: GUID = GUID::from_u128(0x3cd809a3_0e8a_45fc_b1ba_2b175051ca99);
const OWNERSHIP_PROPERTY_ID: u32 = 1;

/// Byte-for-byte the `SharedHeader` of `native/common/shared_frame.h`.
#[repr(C)]
#[derive(Debug, Default)]
pub struct SharedHeader {
    pub magic: u32,
    pub version: u32,
    pub seq: i32,
    pub enabled: i32,
    pub width: u32,
    pub height: u32,
    pub rotation: u32,
    pub mirror: u32,
    pub fill: u32,
    pub frame_tick: u64,
    pub consumer_tick: u64,
    pub owner_proof_digest: [u8; 32],
}

const _: () = assert!(size_of::<SharedHeader>() == 88);
const _: () = assert!(std::mem::offset_of!(SharedHeader, frame_tick) == 40);
const _: () = assert!(std::mem::offset_of!(SharedHeader, owner_proof_digest) == 56);

pub fn tick() -> u64 {
    // SAFETY: no preconditions.
    unsafe { GetTickCount64() }
}

/// A bearer token for the camera source plus its digest for the shared header.
pub struct FrameProof {
    token: [u8; 32],
    digest: [u8; 32],
}

impl FrameProof {
    pub fn new() -> Self {
        let mut token = [0u8; 32];
        while token.iter().all(|&b| b == 0) {
            rand::rng().fill_bytes(&mut token);
        }
        let digest = Sha256::digest(token).into();
        Self { token, digest }
    }

    pub fn digest(&self) -> &[u8; 32] {
        &self.digest
    }

    pub fn token(&self) -> &[u8; 32] {
        &self.token
    }
}

impl Default for FrameProof {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for FrameProof {
    fn drop(&mut self) {
        self.token.iter_mut().for_each(|b| *b = 0);
    }
}

/// The current user's SID, e.g. `S-1-5-21-…`.
pub fn current_user_sid() -> Result<String> {
    // SAFETY: token query with a correctly sized buffer; the SID string is freed with LocalFree.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let mut size = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut size);
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let result = GetTokenInformation(token, TokenUser, Some(buffer.as_mut_ptr().cast()), size, &mut size);
        let _ = CloseHandle(token);
        result?;
        let user = &*(buffer.as_ptr() as *const TOKEN_USER);
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let sid = text.to_string()?;
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(sid)
    }
}

pub fn mapping_name(sid: &str) -> String {
    format!("Global\\Camber.{sid}")
}

struct OwnedSid(PSID);

impl OwnedSid {
    fn parse(text: &str) -> Option<Self> {
        let mut sid = PSID::default();
        // SAFETY: the returned SID is freed with LocalFree in Drop.
        unsafe { ConvertStringSidToSidW(&HSTRING::from(text), &mut sid).ok()? };
        Some(Self(sid))
    }
}

impl Drop for OwnedSid {
    fn drop(&mut self) {
        // SAFETY: allocated by ConvertStringSidToSidW.
        unsafe {
            let _ = LocalFree(Some(HLOCAL(self.0.0)));
        }
    }
}

/// Existing named objects keep the ACL of whoever created them. Before mapping any pixels, verify
/// that only this user, SYSTEM or LOCAL SERVICE own or can open the object.
pub fn restricted_object(object: HANDLE, owner_sid: &str) -> bool {
    let (Some(user), Some(system), Some(service)) = (OwnedSid::parse(owner_sid), OwnedSid::parse("S-1-5-18"), OwnedSid::parse("S-1-5-19")) else {
        return false;
    };
    // SAFETY: GetSecurityInfo returns pointers into `descriptor`, which is freed before returning.
    unsafe {
        let allowed = |sid: PSID| {
            IsValidSid(sid).as_bool() && (EqualSid(sid, user.0).is_ok() || EqualSid(sid, system.0).is_ok() || EqualSid(sid, service.0).is_ok())
        };
        let mut owner = PSID::default();
        let mut acl: *mut ACL = std::ptr::null_mut();
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        let status = GetSecurityInfo(
            object,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            Some(&mut acl),
            None,
            Some(&mut descriptor),
        );
        let mut valid = status.is_ok() && !owner.is_invalid() && !acl.is_null() && allowed(owner) && (*acl).AceCount > 0;
        if valid {
            for index in 0..u32::from((*acl).AceCount) {
                let mut entry = std::ptr::null_mut();
                if GetAce(acl, index, &mut entry).is_err() {
                    valid = false;
                    break;
                }
                let header = &*(entry as *const ACE_HEADER);
                let ace = entry as *const ACCESS_ALLOWED_ACE;
                // ACCESS_ALLOWED_ACE_TYPE is 0.
                if header.AceType != 0 || !allowed(PSID(std::ptr::addr_of!((*ace).SidStart) as *mut _)) {
                    valid = false;
                    break;
                }
            }
        }
        if !descriptor.is_invalid() {
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
        }
        valid
    }
}

struct Mapping {
    map: HANDLE,
    mutex: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: handles and view were opened by `FrameSink::open` and are released exactly once.
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.mutex);
            let _ = CloseHandle(self.map);
        }
    }
}

// SAFETY: the mapping is only touched through &mut FrameSink, from one thread at a time.
unsafe impl Send for Mapping {}

/// Writes frames into the camera source's shared memory, once the source has created it.
pub struct FrameSink {
    name: String,
    owner_sid: String,
    mapping: Option<Mapping>,
    last_attempt: u64,
}

impl FrameSink {
    pub fn new(name: String, owner_sid: String) -> Self {
        Self { name, owner_sid, mapping: None, last_attempt: 0 }
    }

    fn open(&mut self) -> bool {
        if self.mapping.is_some() {
            return true;
        }
        // Opening is cheap but pointless more than a few times a second while no app uses the camera.
        let now = tick();
        if now.saturating_sub(self.last_attempt) < 250 {
            return false;
        }
        self.last_attempt = now;
        // SAFETY: handles are validated and closed on every failure path.
        unsafe {
            let Ok(map) = OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, &HSTRING::from(&self.name)) else { return false };
            let rights = SYNCHRONIZATION_ACCESS_RIGHTS(0x0002_0000 | 0x0010_0000 | 0x0001); // READ_CONTROL | SYNCHRONIZE | MUTEX_MODIFY_STATE
            let Ok(mutex) = OpenMutexW(rights, false, &HSTRING::from(format!("{}.lock", self.name))) else {
                let _ = CloseHandle(map);
                return false;
            };
            if !restricted_object(map, &self.owner_sid) || !restricted_object(mutex, &self.owner_sid) {
                let _ = CloseHandle(map);
                let _ = CloseHandle(mutex);
                return false;
            }
            let view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, SHARED_BYTES);
            if view.Value.is_null() {
                let _ = CloseHandle(map);
                let _ = CloseHandle(mutex);
                return false;
            }
            self.mapping = Some(Mapping { map, mutex, view });
        }
        true
    }

    fn header(mapping: &Mapping) -> *mut SharedHeader {
        mapping.view.Value as *mut SharedHeader
    }

    /// True when an app read a frame during the last two seconds.
    pub fn consumer_active(&mut self) -> bool {
        if !self.open() && self.mapping.is_none() {
            return false;
        }
        let Some(mapping) = &self.mapping else { return false };
        // SAFETY: reading a plain u64 from the mapped header.
        let consumer = unsafe { std::ptr::read_volatile(std::ptr::addr_of!((*Self::header(mapping)).consumer_tick)) };
        consumer != 0 && tick().saturating_sub(consumer) < 2000
    }

    /// Publishes one frame. Returns false when no app has opened the camera yet or the header is unknown.
    pub fn publish(&mut self, frame: &Nv12Frame, rotation: u32, mirror: bool, fill: bool, proof: &FrameProof, frame_tick: u64) -> bool {
        if !camber_core::valid_capture_dimensions(frame.width, frame.height) || frame.data.len() != (frame.width * frame.height * 3 / 2) as usize {
            return false;
        }
        if !self.open() {
            return false;
        }
        let Some(mapping) = &self.mapping else { return false };
        // SAFETY: the header and pixel area lie inside the SHARED_BYTES view; writes happen under
        // the source's mutex, and seq/enabled use the same interlocked semantics as the C++ ABI.
        unsafe {
            let wait = WaitForSingleObject(mapping.mutex, 0);
            if wait != WAIT_OBJECT_0 && wait != WAIT_ABANDONED {
                return false;
            }
            let header = Self::header(mapping);
            if (*header).magic != SHARED_MAGIC || (*header).version != SHARED_VERSION {
                let _ = ReleaseMutex(mapping.mutex);
                return false;
            }
            (*header).owner_proof_digest = *proof.digest();
            let pixels = (mapping.view.Value as *mut u8).add(HEADER_BYTES);
            std::ptr::copy_nonoverlapping(frame.data.as_ptr(), pixels, frame.data.len());
            (*header).width = frame.width;
            (*header).height = frame.height;
            (*header).frame_tick = frame_tick;
            (*header).rotation = rotation;
            (*header).mirror = u32::from(mirror);
            (*header).fill = u32::from(fill);
            let seq = &*(std::ptr::addr_of_mut!((*header).seq) as *const std::sync::atomic::AtomicI32);
            seq.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let enabled = &*(std::ptr::addr_of_mut!((*header).enabled) as *const std::sync::atomic::AtomicI32);
            enabled.store(1, std::sync::atomic::Ordering::SeqCst);
            let _ = ReleaseMutex(mapping.mutex);
        }
        true
    }

    /// Cuts output immediately, then revokes the digest when the mutex is free.
    pub fn disable(&mut self) {
        let Some(mapping) = &self.mapping else { return };
        // SAFETY: as in `publish`.
        unsafe {
            let header = Self::header(mapping);
            let enabled = &*(std::ptr::addr_of_mut!((*header).enabled) as *const std::sync::atomic::AtomicI32);
            enabled.store(0, std::sync::atomic::Ordering::SeqCst);
            let wait = WaitForSingleObject(mapping.mutex, 0);
            if wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED {
                (*header).owner_proof_digest = [0; 32];
                let _ = ReleaseMutex(mapping.mutex);
            }
        }
    }
}

/// The registered "Camber Camera" device. Lives as long as Camber runs.
pub struct VirtualCamera {
    camera: IMFVirtualCamera,
}

// SAFETY: created and used only on the media control thread, in the multithreaded apartment.
unsafe impl Send for VirtualCamera {}

impl VirtualCamera {
    /// Registers and starts the camera for the current user, pointing it at `mapping`.
    pub fn start(mapping: &str, owner_sid: &str) -> Result<Self> {
        if !camera_source_installed() {
            bail!("Camber Camera is not installed on this PC. Reinstall Camber to add it.");
        }
        // SAFETY: COM calls on an interface owned by this struct.
        unsafe {
            let camera = MFCreateVirtualCamera(
                MFVirtualCameraType_SoftwareCameraSource,
                MFVirtualCameraLifetime_System,
                MFVirtualCameraAccess_CurrentUser,
                &HSTRING::from(CAMERA_NAME),
                &HSTRING::from(CAMERA_CLSID),
                None,
            )
            .context("Windows could not create Camber Camera. Virtual cameras need Windows 11.")?;
            camera.SetString(&MAPPING_ATTRIBUTE, PCWSTR(HSTRING::from(mapping).as_ptr())).context("Configure frame mapping")?;
            camera.SetString(&OWNER_ATTRIBUTE, PCWSTR(HSTRING::from(owner_sid).as_ptr())).context("Configure camera owner")?;
            camera.Start(None).context("Windows could not start Camber Camera")?;
            Ok(Self { camera })
        }
    }

    /// Hands the bearer token to the camera source. Fails when Windows rejects the authorization.
    pub fn authorize(&self, proof: &FrameProof) -> Result<()> {
        let mut token = *proof.token();
        let mut written = 0u32;
        // SAFETY: `token` is a 32-byte stack buffer valid for the call; it is wiped afterwards.
        let result = unsafe {
            self.camera.SendCameraProperty(
                &OWNERSHIP_PROPERTY_SET,
                OWNERSHIP_PROPERTY_ID,
                KSPROPERTY_TYPE_SET,
                None,
                0,
                Some(token.as_mut_ptr().cast()),
                token.len() as u32,
                &mut written,
            )
        };
        token.iter_mut().for_each(|b| *b = 0);
        result.context("Windows could not authorize this camera session")
    }
}

impl Drop for VirtualCamera {
    fn drop(&mut self) {
        // SAFETY: stopping a started camera; registration persists for the next start.
        unsafe {
            let _ = self.camera.Stop();
        }
    }
}

/// Removes this Windows user's "Camber Camera" device. Its registration has System lifetime, so it
/// outlives Camber; the uninstaller runs this (`Camber.exe --remove-camera`) before it unregisters
/// the camera source.
pub fn remove_registration() -> Result<()> {
    let _media_foundation = crate::h264::MfThread::enter()?;
    // SAFETY: COM calls on an interface created and released within this call.
    unsafe {
        let camera = MFCreateVirtualCamera(
            MFVirtualCameraType_SoftwareCameraSource,
            MFVirtualCameraLifetime_System,
            MFVirtualCameraAccess_CurrentUser,
            &HSTRING::from(CAMERA_NAME),
            &HSTRING::from(CAMERA_CLSID),
            None,
        )
        .context("Windows could not open Camber Camera")?;
        camera.Remove().context("Windows could not remove Camber Camera")?;
    }
    Ok(())
}

/// True when the installer registered the camera source DLL.
pub fn camera_source_installed() -> bool {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW};
    let path = HSTRING::from(format!("SOFTWARE\\Classes\\CLSID\\{CAMERA_CLSID}\\InprocServer32"));
    let mut key = Default::default();
    // SAFETY: read-only registry probe; the key is closed when opened.
    unsafe {
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, &path, Some(0), KEY_READ, &mut key).is_ok() {
            let _ = RegCloseKey(key);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
    use windows::Win32::Security::SECURITY_ATTRIBUTES;
    use windows::Win32::System::Memory::{CreateFileMappingW, PAGE_READWRITE};
    use windows::Win32::System::Threading::CreateMutexW;

    #[test]
    fn proof_digest_is_sha256_of_a_nonzero_token() {
        let proof = FrameProof::new();
        assert!(proof.token().iter().any(|&b| b != 0));
        let expected: [u8; 32] = Sha256::digest(proof.token()).into();
        assert_eq!(proof.digest(), &expected);
        assert_ne!(FrameProof::new().token(), proof.token());
    }

    #[test]
    fn current_user_has_a_sid() {
        let sid = current_user_sid().unwrap();
        assert!(sid.starts_with("S-1-5-"));
        assert_eq!(mapping_name(&sid), format!("Global\\Camber.{sid}"));
    }

    /// Plays the camera source's role with a session-local mapping and checks every header field.
    #[test]
    fn frames_reach_a_compatible_reader_and_disable_revokes_them() {
        let sid = current_user_sid().unwrap();
        let name = format!("Local\\CamberTest.{}", std::process::id());
        // The camera source creates its objects for this user, SYSTEM and LOCAL SERVICE only. The
        // explicit owner matters when tests run elevated: Windows would otherwise make Administrators
        // the owner, which the sink rightly refuses.
        let sddl = HSTRING::from(format!("O:{sid}D:P(A;;GA;;;{sid})(A;;GA;;;SY)(A;;GA;;;LS)"));
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: creating test-owned kernel objects with an explicit descriptor, freed below.
        let (map, mutex) = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, 1, &mut descriptor, None).unwrap();
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            };
            let map =
                CreateFileMappingW(INVALID_HANDLE_VALUE, Some(&attributes), PAGE_READWRITE, 0, SHARED_BYTES as u32, &HSTRING::from(&name)).unwrap();
            let mutex = CreateMutexW(Some(&attributes), false, &HSTRING::from(format!("{name}.lock"))).unwrap();
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
            (map, mutex)
        };
        // SAFETY: mapping the test-owned section to play the reader.
        let view = unsafe { MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, SHARED_BYTES) };
        let header = view.Value as *mut SharedHeader;
        // SAFETY: header lies in the fresh, zeroed view.
        unsafe {
            (*header).magic = SHARED_MAGIC;
            (*header).version = SHARED_VERSION;
        }
        let mut sink = FrameSink::new(name.clone(), sid);
        let mut frame = Nv12Frame::new(1280, 720);
        frame.data[0] = 200;
        let proof = FrameProof::new();
        assert!(sink.publish(&frame, 90, true, false, &proof, 1234));
        // SAFETY: reading back what the sink wrote.
        unsafe {
            assert_eq!((*header).seq, 1);
            assert_eq!((*header).enabled, 1);
            assert_eq!(((*header).width, (*header).height), (1280, 720));
            assert_eq!(((*header).rotation, (*header).mirror, (*header).fill), (90, 1, 0));
            assert_eq!((*header).frame_tick, 1234);
            assert_eq!(&(*header).owner_proof_digest, proof.digest());
            assert_eq!(*(view.Value as *const u8).add(HEADER_BYTES), 200);
        }
        assert!(!sink.publish(&Nv12Frame::new(1920, 1920), 0, false, false, &proof, 1), "over-budget frames are refused");
        sink.disable();
        // SAFETY: as above.
        unsafe {
            assert_eq!((*header).enabled, 0);
            assert_eq!((*header).owner_proof_digest, [0; 32]);
            (*header).version = 1;
        }
        assert!(!sink.publish(&frame, 0, false, false, &proof, 1), "an unknown ABI version is never written");
        drop(sink);
        // SAFETY: releasing test-owned objects.
        unsafe {
            let _ = UnmapViewOfFile(view);
            let _ = CloseHandle(map);
            let _ = CloseHandle(mutex);
        }
    }
}
