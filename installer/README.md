# Camber Windows Setup

The production script uses the existing machine-wide installation identity and
requires administrator access for its protected files, camera registration and
private-network firewall rules. The modern wizard follows the Windows light/dark
appearance and keeps standard keyboard and accessibility controls.

The folder page is always available, including during upgrades. Both optional
tasks start unchecked on a fresh installation and retain previous selections
on upgrade:

- **Desktop shortcut:** creates Camber's link on the shared desktop.
- **Start at sign-in:** creates Camber's link in the shared Startup folder,
  passing `--startup`. The application starts in the tray; it never approves a
  phone, starts capture or restores a previous consent session.

The wizard explicitly explains that these shortcuts apply to all Windows users.
Shared folders avoid accidentally configuring only an elevation account when a
standard user supplies another administrator's credentials. Deselecting a task
during upgrade removes only its Camber shortcut. Uninstall removes both links.
Pairing and preferences remain in their existing protected per-user locations.

Setup retains the active-session guard. It never closes active calls to proceed.
The completion page offers to open Camber as the original, unelevated user.
Silent installation does not launch the application. Silent task selection uses
the native `/TASKS="desktopicon,startup"` or `/TASKS=""` arguments.

Rebuild the artwork with `python tools/generate-installer-art.py`; it reuses the
approved offset-C mark and requires Pillow only on the developer's machine.
Build the complete offline package with
`./tools/build.ps1 -Native -LocalCompiler -Installer`.

Full installation, repair, relocation, UAC, multi-account and uninstall tests
must use a controlled Windows environment and preserve real user pairing data.

## Rust build

`CamberRust.iss` packages the Rust build: `Camber.exe` and the native
`Camber.Camera.dll`, with no other program files. Build it with
`./tools/build-rust.ps1 -LocalCompiler -Installer` (or `./tools/build.ps1 -Rust
-LocalCompiler -Installer`). `-NativeDirectory <folder>` takes an already built
`Camber.Camera.dll` instead of building the native targets. Setup is written to
`artifacts/<Cargo version>/windows-installer`.

It keeps the C# Setup's identity, so it upgrades an installed C# build in place:

- **Running copies:** Setup extracts `Camber.exe` and runs `--shutdown`, which
  asks this account's Camber to quit. A copy with an active camera session
  declines and shows why. Setup then runs `--check-running`, which lists Camber
  and the earlier C# processes on every account (0 none, 20 running, 21 unknown)
  and fails closed. The uninstaller runs the same two checks with the installed
  `Camber.exe`. `Camber.exe` links the C runtime statically
  (`.cargo/config.toml`) so it runs before Setup installs the Visual C++
  runtime, which `Camber.Camera.dll` still needs.
- **Firewall:** "Camber local signaling" (TCP 47771) and "Camber local video"
  (UDP) both allow `{app}\Camber.exe` on Private networks from the local subnet
  only. Setup deletes both rules by name before adding them, which also removes
  the C# build's rules; uninstall deletes them.
- **Camera:** Setup registers `{app}\Camber.Camera.dll` with `regsvr32`.
  Uninstall runs `Camber.exe --remove-camera` to remove the user's Camber Camera
  device, then unregisters the DLL.
- **Shortcuts:** the same options as above; the startup link runs
  `Camber.exe --background`.
- **Earlier builds:** before copying files, Setup removes the verified pre-0.9
  files (`legacy-cleanup.iss`) and, when `{app}\app` holds the C# build's own
  files, that folder and `{app}\Camber.Desktop.exe`.
