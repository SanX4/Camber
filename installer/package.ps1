<#
.SYNOPSIS
Builds everything a Camber release offers for download, into target\dist\release: the Windows
setup program, the Android app if one is given, and SHA256SUMS.txt.

.DESCRIPTION
Needs Rust (rust-toolchain.toml pins the version), CMake, Ninja, the MSVC build tools with a
Windows 11 SDK, Python and Inno Setup 6.6 or newer. The version comes from Cargo.toml. Builds and
checks only: never installs, registers the camera or changes firewall rules on this PC.

.PARAMETER NativeDirectory
Take Camber.Camera.dll from this folder instead of building it with native\build.ps1.

.PARAMETER CompilerRoot
Build the camera with a portable copy of the MSVC tools and the Windows SDK (see native\build.ps1).

.PARAMETER AndroidApk
Also offer this Android app, renamed Camber-<version>-android.apk.

.PARAMETER SkipBuild
Package the Camber.exe and Camber.Camera.dll already in target\dist instead of building them again.

.PARAMETER Sign
Sign Camber.exe, Camber.Camera.dll and Setup with signtool and the certificate whose SHA-1
thumbprint is in CAMBER_SIGNING_CERT_SHA1, and check the signatures. Without it the files are
unsigned, as early releases are.
#>
[CmdletBinding()]
param([string]$NativeDirectory, [string]$CompilerRoot, [string]$AndroidApk, [switch]$SkipBuild, [switch]$Sign)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$utf8 = New-Object Text.UTF8Encoding $false

# Cargo, CMake and the compilers write progress to stderr, which Windows PowerShell would treat as an
# error; their exit codes decide instead.
function Invoke-Checked([string]$What, [scriptblock]$Action) {
    $before = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try { & $Action } finally { $ErrorActionPreference = $before }
    if ($LASTEXITCODE -ne 0) { throw "$What failed." }
}

$cargoToml = [IO.File]::ReadAllText((Join-Path $repo 'Cargo.toml'))
if ($cargoToml -notmatch '(?ms)^\[workspace\.package\][^\[]*?^version\s*=\s*"([^"]+)"') { throw 'No version found in Cargo.toml.' }
$version = $Matches[1]

$compiler = @(
    (Join-Path $repo '.tools\InnoSetup\ISCC.exe')
    (Get-Command iscc.exe -ErrorAction SilentlyContinue | ForEach-Object Source)
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $compiler) { throw 'Inno Setup was not found. Get it from https://jrsoftware.org/isdl.php' }
$python = (Get-Command python -ErrorAction SilentlyContinue | ForEach-Object Source)
if (-not $python) { throw 'Python was not found.' }

$dist = Join-Path $repo 'target\dist'
$built = Join-Path $dist 'x86_64-pc-windows-msvc\release'
$camera = Join-Path $dist 'Camber.Camera.dll'

# The licences in the download must list exactly what Camber.exe is built from.
Invoke-Checked 'The licence check' { & $python (Join-Path $PSScriptRoot 'notices.py') --check }

if (-not $SkipBuild) {
    # .cargo/config.toml links the C runtime in. The builder's folder names are kept out of the program.
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    # The encoded form separates flags with 0x1F, so a folder name with spaces stays one flag.
    $before = $env:CARGO_ENCODED_RUSTFLAGS
    $env:CARGO_ENCODED_RUSTFLAGS = @('-Ctarget-feature=+crt-static', "--remap-path-prefix=$cargoHome\registry\src=crates", "--remap-path-prefix=$repo=camber") -join [char]0x1F
    Push-Location $repo
    try {
        Invoke-Checked 'cargo build' { cargo build --release -p camber-app --locked --target x86_64-pc-windows-msvc --target-dir target\dist }
    } finally {
        Pop-Location
        $env:CARGO_ENCODED_RUSTFLAGS = $before
    }
    if ($NativeDirectory) {
        Copy-Item -LiteralPath (Join-Path (Resolve-Path -LiteralPath $NativeDirectory) 'Camber.Camera.dll') -Destination $camera -Force
    } else {
        $nativeArgs = @{}
        if ($CompilerRoot) { $nativeArgs.CompilerRoot = $CompilerRoot }
        & (Join-Path $repo 'native\build.ps1') @nativeArgs
        Copy-Item -LiteralPath (Join-Path $repo 'native\build\Camber.Camera.dll') -Destination $camera -Force
    }
}

$release = Join-Path $dist 'release'
$stage = Join-Path $dist 'stage'
foreach ($folder in $release, $stage) {
    if (Test-Path $folder) { Remove-Item $folder -Recurse -Force }
}
New-Item -ItemType Directory -Force $release, $stage | Out-Null

Copy-Item -LiteralPath (Join-Path $built 'Camber.exe') -Destination $stage
Copy-Item -LiteralPath $camera -Destination $stage
# Text files get Windows line endings, so every editor shows them properly.
function Write-Text([string]$Text, [string]$Path) {
    $text = ($Text -replace "`r`n", "`n") -replace "`n", "`r`n"
    [IO.File]::WriteAllText($Path, $text, $utf8)
}
$readme = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'README.txt')).Replace('{VERSION}', $version)
Write-Text $readme (Join-Path $stage 'README.txt')
Write-Text ([IO.File]::ReadAllText((Join-Path $repo 'LICENSE'))) (Join-Path $stage 'LICENSE.txt')
Write-Text ([IO.File]::ReadAllText((Join-Path $repo 'THIRD-PARTY-LICENSES.txt'))) (Join-Path $stage 'THIRD-PARTY-LICENSES.txt')

if ($Sign -and -not $env:CAMBER_SIGNING_CERT_SHA1) { throw 'Set CAMBER_SIGNING_CERT_SHA1 to the signing certificate thumbprint.' }
function Set-Signature([string]$Path) {
    Invoke-Checked "Signing $(Split-Path -Leaf $Path)" { signtool sign /sha1 $env:CAMBER_SIGNING_CERT_SHA1 /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 $Path }
    Invoke-Checked "Checking the signature of $(Split-Path -Leaf $Path)" { signtool verify /pa /all $Path }
}
if ($Sign) { foreach ($binary in 'Camber.exe', 'Camber.Camera.dll') { Set-Signature (Join-Path $stage $binary) } }

# Checks on what Setup will install.
$exe = Join-Path $stage 'Camber.exe'
foreach ($binary in $exe, (Join-Path $stage 'Camber.Camera.dll')) {
    # Setup runs Camber.exe before it installs anything, and the camera is loaded by Windows' Frame
    # Server, so neither may need the Visual C++ Redistributable.
    $image = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($binary))
    if ($image -match '(?i)vcruntime140(_1)?\.dll|msvcp140\.dll') { throw "$(Split-Path -Leaf $binary) needs the Visual C++ runtime." }
}
$check = Start-Process -FilePath $exe -ArgumentList '--check-running' -WindowStyle Hidden -Wait -PassThru
# 0: no Camber is running; 20: one is (yours, right now). Anything else means Setup cannot ask it.
if ($check.ExitCode -notin 0, 20) { throw "Camber.exe --check-running failed ($($check.ExitCode))." }
$reported = (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion
Write-Host "Checked: Camber.exe $reported and Camber.Camera.dll need no Visual C++ runtime, and Setup can ask Camber.exe whether it is running."

Push-Location $PSScriptRoot
try {
    Invoke-Checked 'Inno Setup' { & $compiler '/Q' "/DAppVersion=$version" "/DPublishDirectory=$stage" "/O$release" 'camber.iss' }
} finally {
    Pop-Location
}
if ($Sign) { Set-Signature (Join-Path $release "Camber-Setup-$version.exe") }

# The portable zip: the same files as Setup, plus scripts that register the camera with Windows.
$portable = Join-Path $dist "Camber-$version-portable"
if (Test-Path $portable) { Remove-Item $portable -Recurse -Force }
Copy-Item -LiteralPath $stage -Destination $portable -Recurse
foreach ($script in 'Set up camera.cmd', 'Remove camera.cmd') {
    Write-Text ([IO.File]::ReadAllText((Join-Path $PSScriptRoot "portable\$script"))) (Join-Path $portable $script)
}
Write-Text ([IO.File]::ReadAllText((Join-Path $PSScriptRoot 'portable\PORTABLE.txt')).Replace('{VERSION}', $version)) (Join-Path $portable 'PORTABLE.txt')
Compress-Archive -Path $portable -DestinationPath (Join-Path $release "Camber-$version-portable.zip") -CompressionLevel Optimal
Remove-Item $portable -Recurse -Force

if ($AndroidApk) {
    Copy-Item -LiteralPath $AndroidApk -Destination (Join-Path $release "Camber-$version-android.apk")
}

$sums = Get-ChildItem $release -File | Sort-Object Name | ForEach-Object {
    '{0}  {1}' -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant(), $_.Name
}
[IO.File]::WriteAllText((Join-Path $release 'SHA256SUMS.txt'), (($sums -join "`r`n") + "`r`n"), $utf8)
Remove-Item $stage -Recurse -Force
Get-ChildItem $release | ForEach-Object { Write-Host ('{0,-40} {1,8:N1} MB' -f $_.Name, ($_.Length / 1MB)) }
Write-Host "Release files: $release"
