"""Write the license notices for the Rust crates that Camber.exe is built from.

Lists the crates that `cargo build --release -p camber-app --locked` compiles into Camber.exe for
x86_64-pc-windows-msvc (normal dependencies, including compile-time macros; build scripts' own
dependencies and dev-dependencies are not shipped), and writes:

  third_party/licenses/Rust-crates.txt              every crate with the license files it ships
  third_party/licenses/Rust-standard-library.html   notices for the Rust standard library
  third_party/licenses/Slint-Royalty-free-2.0.md    the Slint license option Camber uses

Run it after changing Cargo.lock or the pinned toolchain. --check only compares and fails when
the files are out of date. Needs cargo and rustc from the toolchain pinned in rust-toolchain.toml.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LICENSES = ROOT / 'third_party/licenses'
TARGET = 'x86_64-pc-windows-msvc'
PACKAGE = 'camber-app'
CRATES_FILE = 'Rust-crates.txt'
STD_FILE = 'Rust-standard-library.html'
SLINT_FILE = 'Slint-Royalty-free-2.0.md'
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
    app_ui = (ROOT / 'pc/app/ui/app.slint').read_text(encoding='utf-8')
    if not re.search(r'component AboutPage\b(?:(?!\ncomponent )[\s\S])*\bAboutSlint\s*\{', app_ui):
        sys.exit('The About page no longer shows AboutSlint, which the Slint Royalty-free license requires.')

    out = [
        'Third-party Rust crates in Camber.exe',
        RULE,
        '',
        'Generated by tools/rust-notices.py; do not edit by hand.',
        f'Package {PACKAGE}, target {TARGET}, {rust_version}.',
        f'Cargo.lock SHA-256 (LF line endings): {lock_digest()}',
        '',
        'Camber.exe is statically linked from the crates below. Crates marked "compile-time macro"',
        'run only while building and are listed because their generated code is part of Camber.exe.',
        'Tools used only by build scripts are not part of Camber.exe and are not listed.',
        '',
        'Each crate lists the license files from its published crates.io package and the notice',
        'below that holds the text. Where a crate offers a choice of licenses (for example',
        '"MIT OR Apache-2.0"), all the texts it ships are kept. A crate whose package has no license',
        'file is given the standard text of the license named in its Cargo.toml, with its authors.',
        '',
        'Slint (crates slint, slint-macros and i-slint-*) is offered under GPL-3.0-only OR the Slint',
        'Royalty-free Desktop, Mobile, and Web Applications License 2.0 OR the Slint Software License',
        '3.0. Camber, a desktop application, uses the Royalty-free License 2.0, also in',
        f'{SLINT_FILE}. It meets the attribution condition in section 2(a) by showing',
        'the AboutSlint widget on its About page, which is in the app\'s main navigation.',
        '',
        'Notices for the Rust standard library, which every Rust program links, are in',
        f'{STD_FILE}.',
        '',
        '',
        f'Crates ({len(entries)})',
        RULE,
        '',
    ]
    for entry in entries:
        package = entry['package']
        title = f'{entry["name"]} {entry["version"]}' + ('  (compile-time macro)' if entry['macro'] else '')
        out.append(title)
        out.append(f'  License: {package.get("license") or "see license files"}')
        if package.get('repository'):
            out.append(f'  Source: {package["repository"]}')
        if entry['no_file']:
            authors = ', '.join(package.get('authors') or []) or 'not stated'
            out.append(f'  No license file in the crate package. Authors (Cargo.toml): {authors}')
        out.extend(f'  {ref}' for ref in entry['refs'])
        out.append('')
    out += ['', f'Notices ({len(notice_texts)})', RULE, '']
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

    std_notice = (doc / 'COPYRIGHT-library.html').read_bytes()
    return {
        CRATES_FILE: ('\n'.join(out).rstrip('\n') + '\n').encode('utf-8'),
        STD_FILE: std_notice,
        SLINT_FILE: (slint_text + '\n').encode('utf-8'),
    }


def comparable(data):
    return data.replace(b'\r\n', b'\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--check', action='store_true', help='fail if the notices are out of date')
    args = parser.parse_args()
    files = generate()
    if args.check:
        stale = [name for name, data in files.items()
                 if not (LICENSES / name).exists() or comparable((LICENSES / name).read_bytes()) != comparable(data)]
        if stale:
            sys.exit('Out of date: ' + ', '.join(stale) + '. Run python tools/rust-notices.py.')
        print('PASS: Rust notices in third_party/licenses match Cargo.lock and the pinned toolchain.')
        return
    for name, data in files.items():
        (LICENSES / name).write_bytes(data)
    print(f'Wrote {", ".join(files)} to {LICENSES.relative_to(ROOT).as_posix()}.')


if __name__ == '__main__':
    main()
