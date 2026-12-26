"""Write THIRD-PARTY-LICENSES.txt: the licences of everything built into Camber's downloads.

Lists the crates that `cargo build --release -p camber-app --locked` compiles into Camber.exe for
x86_64-pc-windows-msvc (normal dependencies, including compile-time macros; build scripts' own
dependencies and dev-dependencies are not shipped), with the licence texts each one ships, then
the Slint licence option Camber uses, the Rust standard library's notices, the code Camber Camera
borrows, and the libraries in the Android app.

Run it after changing Cargo.lock or the pinned toolchain. --check only compares and fails when
the file is out of date. Needs cargo and rustc from the toolchain pinned in rust-toolchain.toml.
"""
import argparse
import hashlib
import html.parser
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / 'THIRD-PARTY-LICENSES.txt'
TARGET = 'x86_64-pc-windows-msvc'
PACKAGE = 'camber-app'
MYCAM = ROOT / 'native/virtual-camera/MyCam-LICENSE.txt'
# Libraries in the Android app, as pinned in mobile/android/app/build.gradle.kts and its lock files.
ANDROID = [
    ('AndroidX Activity, Lifecycle and Jetpack Compose (Material 3)', 'Apache-2.0',
     'https://developer.android.com/jetpack/androidx'),
    ('Kotlin standard library', 'Apache-2.0', 'https://github.com/JetBrains/kotlin'),
    ('OkHttp 4.12.0 and Okio', 'Apache-2.0', 'https://github.com/square/okhttp'),
    ('ZXing Android Embedded 4.3.0 and ZXing core', 'Apache-2.0',
     'https://github.com/journeyapps/zxing-android-embedded'),
    ('MediaPipe Tasks Vision 0.10.35, and the Gesture Recognizer model (float16, revision 1), unchanged',
     'Apache-2.0', 'https://github.com/google-ai-edge/mediapipe'),
    ('Guava 33.7.2-android and Protocol Buffers Java Lite 4.28.2', 'Apache-2.0 and BSD-3-Clause',
     'https://github.com/google/guava, https://github.com/protocolbuffers/protobuf'),
    ('WebRTC for Android (io.github.webrtc-sdk:android 150.7871.04), built from Google WebRTC',
     'BSD-3-Clause, with the notices of its own third-party code inside the library',
     'https://github.com/webrtc-sdk/android, https://webrtc.googlesource.com/src'),
]
WEBRTC_LICENSE = """Copyright (c) 2011, The WebRTC project authors. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

  * Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.

  * Redistributions in binary form must reproduce the above copyright
    notice, this list of conditions and the following disclaimer in
    the documentation and/or other materials provided with the
    distribution.

  * Neither the name of Google nor the names of its contributors may
    be used to endorse or promote products derived from this software
    without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE."""
SLINT_OPTION = 'LicenseRef-Slint-Royalty-free-2.0'
# Slint is offered as GPL-3.0-only OR Royalty-free 2.0 OR Software 3.0. Camber uses Royalty-free 2.0,
# so the texts of the options it does not use are left out.
SLINT_UNUSED = re.compile(r'(?i)GPL-3\.0|Slint-Software')
LICENSE_NAME = re.compile(r'(?i)^(licen[cs]e|copying|copyright|notice|unlicense)')
# License files that a crate keeps below its top folder, for code it bundles.
EXTRA_FILES = {'aws-lc-sys': ['aws-lc/third_party/fiat/LICENSE']}
RULE = '=' * 78


def tool(name):
    found = shutil.which(name)
    if not found and os.environ.get('CARGO_HOME'):
        candidate = Path(os.environ['CARGO_HOME']) / 'bin' / (name + '.exe' if os.name == 'nt' else name)
        found = str(candidate) if candidate.exists() else None
    if not found:
        sys.exit(f'{name} was not found. Install Rust (rustup) or set CARGO_HOME.')
    return found


def run(*args):
    result = subprocess.run(args, cwd=ROOT, capture_output=True, text=True, encoding='utf-8')
    if result.returncode != 0:
        sys.exit(f'{" ".join(args[:2])} failed:\n{result.stderr}')
    return result.stdout


def normalize(text):
    lines = [line.rstrip() for line in text.replace('\r\n', '\n').replace('\r', '\n').split('\n')]
    return '\n'.join(lines).strip('\n')


def read_text(path):
    data = path.read_bytes()
    try:
        return normalize(data.decode('utf-8-sig'))
    except UnicodeDecodeError:
        return normalize(data.decode('latin-1'))


def license_ids(expression):
    words = re.split(r'[\s()/]+', expression or '')
    return [word for word in words if word and word not in ('OR', 'AND', 'WITH')]


def lock_digest():
    text = (ROOT / 'Cargo.lock').read_text(encoding='utf-8').replace('\r\n', '\n')
    return hashlib.sha256(text.encode('utf-8')).hexdigest()


def crate_files(package):
    folder = Path(package['manifest_path']).parent
    files = [path for path in folder.iterdir() if path.is_file() and LICENSE_NAME.match(path.name)]
    if (folder / 'LICENSES').is_dir():
        files += [path for path in (folder / 'LICENSES').iterdir() if path.is_file()]
    if package.get('license_file'):
        files.append(folder / package['license_file'])
    files += [folder / name for name in EXTRA_FILES.get(package['name'], [])]
    if SLINT_OPTION in (package.get('license') or ''):
        files = [path for path in files if not SLINT_UNUSED.search(path.name)]
    unique = {path.resolve(): path for path in files if path.is_file()}
    return folder, sorted(unique.values(), key=lambda path: path.relative_to(folder).as_posix().lower())


def generate():
    cargo, rustc = tool('cargo'), tool('rustc')
    metadata = json.loads(run(cargo, 'metadata', '--format-version', '1', '--locked', '--filter-platform', TARGET))
    packages = {(item['name'], item['version']): item for item in metadata['packages']}
    tree = run(cargo, 'tree', '-p', PACKAGE, '-e', 'normal', '--target', TARGET, '--prefix', 'none',
               '--format', '{p}', '--locked')
    crates = set()
    for line in tree.splitlines():
        match = re.match(r'(\S+) v(\S+)', line)
        if match and packages[match.groups()]['source'] is not None:
            crates.add(match.groups())
    if not crates:
        sys.exit('cargo tree listed no crates.')

    rust_version = run(rustc, '--version').strip()
    sysroot = Path(run(rustc, '--print', 'sysroot').strip())
    doc = sysroot / 'share/doc/rust'
    standard_texts = {path.stem: read_text(path) for path in (doc / 'licenses').glob('*.txt')}

    notices = {}  # text with whitespace collapsed -> notice number
    notice_texts = []
    users = []

    def notice(text):
        key = re.sub(r'\s+', ' ', text).strip()
        if key not in notices:
            notices[key] = len(notice_texts) + 1
            notice_texts.append(text)
            users.append([])
        return notices[key]

    entries = []
    for name, version in sorted(crates, key=lambda key: (key[0].lower(), key[1])):
        package = packages[(name, version)]
        folder, files = crate_files(package)
        kinds = {kind for target in package['targets'] for kind in target['kind']}
        refs = []
        for path in files:
            number = notice(read_text(path))
            refs.append(f'{path.relative_to(folder).as_posix()}: notice {number}')
            users[number - 1].append(f'{name} {version}')
        entries.append({'name': name, 'version': version, 'package': package, 'refs': refs,
                        'macro': 'proc-macro' in kinds, 'no_file': not refs})

    # A crate package without a license file still names its license in Cargo.toml: give the
    # standard text, from the Rust toolchain or from another crate that ships only that license.
    for entry in entries:
        if not entry['no_file']:
            continue
        name, version, package = entry['name'], entry['version'], entry['package']
        for license_id in license_ids(package.get('license')):
            text = standard_texts.get(license_id)
            if text is None:
                donors = [other for other in entries if not other['no_file']
                          and other['package'].get('license') == license_id and len(other['refs']) == 1]
                if not donors:
                    sys.exit(f'No license text for {name} {version} ({license_id}).')
                text = read_text(crate_files(donors[0]['package'])[1][0])
            number = notice(text)
            entry['refs'].append(f'standard {license_id} text: notice {number}')
            users[number - 1].append(f'{name} {version}')

    slint = next((packages[key] for key in crates if key[0] == 'slint'), None)
    if slint is None:
        sys.exit('Slint is no longer a dependency: review the Slint notices in this script.')
    slint_text = read_text(Path(slint['manifest_path']).parent / 'LICENSES' / (SLINT_OPTION + '.md'))
    app_ui = (ROOT / 'crates/camber-app/ui/app.slint').read_text(encoding='utf-8')
    if not re.search(r'component AboutPage\b(?:(?!\ncomponent )[\s\S])*\bAboutSlint\s*\{', app_ui):
        sys.exit('The About page no longer shows AboutSlint, which the Slint Royalty-free license requires.')

    std_text = html_to_text((doc / 'COPYRIGHT-library.html').read_text(encoding='utf-8'))
    out = [
        'THIRD-PARTY SOFTWARE IN CAMBER',
        '',
        'Camber\'s own code is copyright (c) 2026 SanX4; see LICENSE. Its downloads also contain the',
        'software below, each under its own licence.',
        '',
        'Generated by installer/notices.py; do not edit by hand.',
        f'Package {PACKAGE}, target {TARGET}, {rust_version}.',
        f'Cargo.lock SHA-256 (LF line endings): {lock_digest()}',
        '',
        'Camber.exe is statically linked from the Rust packages below. Packages marked "compile-time',
        'macro" run only while building and are listed because their generated code is part of',
        'Camber.exe. Tools used only by build scripts are not part of Camber.exe and are not listed.',
        'Each package lists the licence files from its crates.io package and the notice below that',
        'holds the text. Where a package offers a choice (for example "MIT OR Apache-2.0"), all the',
        'texts it ships are kept. A package with no licence file is given the standard text of the',
        'licence named in its Cargo.toml, with its authors.',
        '',
        'Slint (packages slint, slint-macros and i-slint-*) is offered under GPL-3.0-only OR the Slint',
        'Royalty-free Desktop, Mobile, and Web Applications License 2.0 OR the Slint Software License',
        '3.0. Camber, a desktop application, uses the Royalty-free License 2.0, whose text is below. It',
        'meets the attribution condition in section 2(a) by showing the AboutSlint widget on its About',
        'page, which is in the app\'s main navigation.',
        '',
        'Camber.exe links the Microsoft Visual C++ runtime statically, and Setup installs the Visual',
        'C++ Redistributable for Camber.Camera.dll, both under the Visual Studio licence terms.',
        '',
        '',
        RULE,
        f'CAMBER.EXE: RUST PACKAGES ({len(entries)})',
        RULE,
        '',
    ]
    for entry in entries:
        package = entry['package']
        title = f'{entry["name"]} {entry["version"]}' + ('  (compile-time macro)' if entry['macro'] else '')
        out.append(title)
        out.append(f'    Licence: {package.get("license") or "see licence files"}')
        if package.get('repository'):
            out.append(f'    Source:  {package["repository"]}')
        if entry['no_file']:
            authors = ', '.join(package.get('authors') or []) or 'not stated'
            out.append(f'    No licence file in the package. Authors (Cargo.toml): {authors}')
        out.extend(f'    {ref}' for ref in entry['refs'])
        out.append('')
    out += ['', RULE, f'NOTICES ({len(notice_texts)})', RULE, '']
    for number, text in enumerate(notice_texts, 1):
        line = f'Notice {number}, used by:'
        for crate in users[number - 1]:
            if len(line) + len(crate) + 2 > 78:
                out.append(line)
                line = ' '
            line += ' ' + crate + ','
        out.append(line.rstrip(','))
        out.append('-' * 78)
        out.append(text)
        out.append('')
        out.append('')
    out += ['', RULE, 'SLINT ROYALTY-FREE DESKTOP, MOBILE, AND WEB APPLICATIONS LICENSE 2.0', RULE, '', slint_text, '']
    out += ['', RULE, 'THE RUST STANDARD LIBRARY', RULE, '',
            'Every Rust program links the Rust standard library. Its notices, from the pinned toolchain:',
            '', std_text, '']
    out += ['', RULE, 'CAMBER CAMERA (Camber.Camera.dll)', RULE, '',
            'native/virtual-camera/media_source.*, dllmain.cpp and frame_transform.* derive from MyCam by',
            'whoissaaif (https://github.com/whoissaaif/mycam), commit c951bbc63ee38c952396debf9790941db3782d2d,',
            'under the MIT licence below. Camber adds a separate COM class, limited modes, per-user frame',
            'mappings, restricted access rules, privacy gating and a one-second stale-frame cutoff, and',
            'replaces the frame reader.', '', read_text(MYCAM), '']
    out += ['', RULE, 'THE ANDROID APP', RULE, '',
            'The Android app contains these libraries. The gesture model is bundled unchanged; the gesture',
            'rules, and all reaction artwork and animation, are Camber\'s own code.', '']
    for name, licence, url in ANDROID:
        out += [name, f'    Licence: {licence}', f'    Source:  {url}', '']
    out += ['Apache License 2.0', '-' * 78, standard_texts['Apache-2.0'], '', '',
            'WebRTC (BSD-3-Clause)', '-' * 78, WEBRTC_LICENSE, '']
    return ('\n'.join(out).rstrip('\n') + '\n').encode('utf-8')


class _Text(html.parser.HTMLParser):
    """Keeps the words of an HTML page, with a line break where a block ends."""

    BLOCKS = {'p', 'div', 'br', 'li', 'tr', 'h1', 'h2', 'h3', 'h4', 'pre', 'section', 'dt', 'dd'}

    def __init__(self):
        super().__init__()
        self.parts, self.skip = [], 0

    def handle_starttag(self, tag, attrs):
        if tag in ('style', 'script', 'head'):
            self.skip += 1
        elif tag in self.BLOCKS:
            self.parts.append('\n')

    def handle_endtag(self, tag):
        if tag in ('style', 'script', 'head'):
            self.skip -= 1
        elif tag in self.BLOCKS:
            self.parts.append('\n')

    def handle_data(self, data):
        if not self.skip:
            self.parts.append(data)


def html_to_text(page):
    parser = _Text()
    parser.feed(page)
    lines = [re.sub(r'[ \t]+', ' ', line).strip() for line in ''.join(parser.parts).split('\n')]
    return re.sub(r'\n{3,}', '\n\n', '\n'.join(lines)).strip('\n')


def comparable(data):
    return data.replace(b'\r\n', b'\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--check', action='store_true', help='fail if THIRD-PARTY-LICENSES.txt is out of date')
    args = parser.parse_args()
    data = generate()
    if args.check:
        if not OUTPUT.exists() or comparable(OUTPUT.read_bytes()) != comparable(data):
            sys.exit('THIRD-PARTY-LICENSES.txt is out of date. Run python installer/notices.py.')
        print('PASS: THIRD-PARTY-LICENSES.txt matches Cargo.lock and the pinned toolchain.')
        return
    OUTPUT.write_bytes(data)
    print(f'Wrote {OUTPUT.name}.')


if __name__ == '__main__':
    main()
