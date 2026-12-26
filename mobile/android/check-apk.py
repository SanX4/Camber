"""Checks an Android app before it is offered for download.

Usage: python mobile/android/check-apk.py <app.apk>

- Every 64-bit native library is aligned to 16 KB pages, in the ELF file and in the zip, as
  Android 15 and later require on 16 KB devices and Google Play asks of new apps.
- The bundled MediaPipe gesture model is the unchanged one named in THIRD-PARTY-LICENSES.txt.
Reads only; prints what it found and exits 1 if anything is wrong.
"""
import hashlib
import struct
import sys
import zipfile
from pathlib import Path

PAGE = 16384
MODEL = 'assets/gesture_recognizer.task'
# gesture_recognizer/float16/1 from storage.googleapis.com/mediapipe-models.
MODEL_SHA256 = '97952348cf6a6a4915c2ea1496b4b37ebabc50cbbf80571435643c455f2b0482'


def check(apk):
    problems, libraries = [], 0
    with zipfile.ZipFile(apk) as archive, open(apk, 'rb') as raw:
        for info in archive.infolist():
            name = info.filename
            if name == MODEL:
                digest = hashlib.sha256(archive.read(info)).hexdigest()
                if digest != MODEL_SHA256:
                    problems.append(f'{name} is not the expected model (SHA-256 {digest}).')
            if not (name.startswith(('lib/arm64-v8a/', 'lib/x86_64/')) and name.endswith('.so')):
                continue
            libraries += 1
            data = archive.read(info)
            if data[:5] != b'\x7fELF\x02':
                problems.append(f'{name} is not a 64-bit ELF library.')
                continue
            offset = struct.unpack_from('<Q', data, 32)[0]
            size, count = struct.unpack_from('<HH', data, 54)
            loads = [struct.unpack_from('<Q', data, offset + i * size + 48)[0]
                     for i in range(count) if struct.unpack_from('<I', data, offset + i * size)[0] == 1]
            if not loads or min(loads) < PAGE:
                problems.append(f'{name}: segments are aligned to {min(loads, default=0)} bytes, not 16 KB.')
            raw.seek(info.header_offset)
            name_length, extra_length = struct.unpack_from('<HH', raw.read(30), 26)
            if info.compress_type == zipfile.ZIP_STORED and (info.header_offset + 30 + name_length + extra_length) % PAGE:
                problems.append(f'{name} is stored in the zip without 16 KB alignment.')
        if MODEL not in archive.namelist():
            problems.append(f'{MODEL} is missing.')
    if not libraries:
        problems.append('No 64-bit native libraries were found.')
    return libraries, problems


if __name__ == '__main__':
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    count, problems = check(Path(sys.argv[1]))
    for problem in problems:
        print('FAIL', problem)
    if problems:
        sys.exit(1)
    print(f'PASS: {count} native libraries aligned to 16 KB; gesture model unchanged.')
