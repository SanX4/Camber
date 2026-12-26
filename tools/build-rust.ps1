[CmdletBinding()]
param(
    # Build the native camera source with the portable compiler in .tools instead of an installed one.
    [switch]$LocalCompiler,
    # Take Camber.Camera.dll from this folder instead of building the native targets.
    [string]$NativeDirectory,
    [switch]$Installer,
    [switch]$ReleasePackage
)
# Packages the Rust build of Camber for Windows: Camber.exe and the Camber Camera source, plus
# Setup when asked. Never installs, registers or changes firewall rules on this PC.
$ErrorActionPreference='Stop'
. "$PSScriptRoot/build-context.ps1"
Set-Location $CamberProjectRoot
# Cargo writes progress to stderr. Windows PowerShell turns redirected stderr into errors, so the
# exit code alone decides whether a tool failed.
function RunChecked([scriptblock]$Action){
    $previous=$ErrorActionPreference;$ErrorActionPreference='Continue'
    try{& $Action}finally{$ErrorActionPreference=$previous}
    if($LASTEXITCODE -ne 0){throw 'Build or verification failed.'}
}

# Camber.exe reports the Cargo workspace version, so its package and Setup use it too.
$manifest=Get-Content -LiteralPath (Join-Path $CamberProjectRoot 'Cargo.toml') -Raw -Encoding UTF8
if($manifest -notmatch '(?ms)^\[workspace\.package\][^\[]*?^version\s*=\s*"([^"]+)"'){throw 'The Cargo workspace version is missing.'}
$version=$Matches[1]
if($version -notmatch '^\d+\.\d+\.\d+[-.a-zA-Z0-9]*$'){throw 'Invalid build version.'}
$output=Join-Path $CamberProjectRoot "artifacts/$version"
$package=Join-Path $output 'windows-rust'

$cargo=(Get-Command cargo -ErrorAction SilentlyContinue).Source
if(!$cargo -and $env:CARGO_HOME){$cargo=Join-Path $env:CARGO_HOME 'bin/cargo.exe'}
if(!$cargo -or !(Test-Path -LiteralPath $cargo)){throw 'Install Rust (rustup) or set CARGO_HOME. rust-toolchain.toml pins the version.'}
RunChecked {& $cargo build --release -p camber-app --locked}
$targetDirectory=if($env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR}else{Join-Path $CamberProjectRoot 'target'}

if($NativeDirectory){$nativeOutput=(Resolve-Path -LiteralPath $NativeDirectory).Path}
elseif($LocalCompiler){& "$PSScriptRoot/build-native-local.ps1";$nativeOutput=Join-Path $CamberProjectRoot 'native/build-msvc-local'}
else {
    & "$PSScriptRoot/bootstrap.ps1"
    & "$PSScriptRoot/build-native-installed.ps1"
    $nativeOutput=Join-Path $CamberProjectRoot 'native/build-installed'
}

# Start from an empty package so files from an earlier layout never reach Setup.
$artifacts=[IO.Path]::GetFullPath((Join-Path $CamberProjectRoot 'artifacts'))+[IO.Path]::DirectorySeparatorChar
if(![IO.Path]::GetFullPath($package).StartsWith($artifacts,[StringComparison]::OrdinalIgnoreCase)){throw 'The package must stay inside project artifacts.'}
if(Test-Path -LiteralPath $package){Remove-Item -LiteralPath $package -Recurse -Force}
New-Item -ItemType Directory -Force $package,(Join-Path $package 'licenses'),(Join-Path $package 'docs') | Out-Null
Copy-Item -LiteralPath (Join-Path $targetDirectory 'release/Camber.exe') -Destination $package
Copy-Item -LiteralPath (Join-Path $nativeOutput 'Camber.Camera.dll') -Destination $package
Copy-Item third_party/licenses/* (Join-Path $package 'licenses') -Recurse -Force
Copy-Item docs/* (Join-Path $package 'docs') -Recurse -Force
Copy-Item README.md,docs/PRIVACY.md -Destination $package -Force
$userGuide=(Get-Content docs/USER-GUIDE.md -Raw -Encoding UTF8).Replace('](CONNECTING.md)','](docs/CONNECTING.md)')
Set-Content -LiteralPath (Join-Path $package 'USER-GUIDE.md') -Value $userGuide -Encoding UTF8 -NoNewline
Copy-Item third_party/NOTICE.md -Destination (Join-Path $package 'licenses/NOTICE.md') -Force
& "$PSScriptRoot/test-windows-package.ps1" -PublishDirectory $package -Rust

if($ReleasePackage){
    if(!$env:CAMBER_SIGNING_CERT_SHA1){throw 'Configure the Windows signing certificate. Internal builds remain unsigned.'}
    foreach($binary in @('Camber.exe','Camber.Camera.dll')){
        $path=Join-Path $package $binary
        RunChecked {signtool sign /sha1 $env:CAMBER_SIGNING_CERT_SHA1 /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 $path}
        RunChecked {signtool verify /pa /all $path}
    }
}
if($Installer -or $ReleasePackage){
    $iscc=Join-Path $CamberProjectRoot '.tools/InnoSetup/ISCC.exe'
    if(!(Test-Path -LiteralPath $iscc)){$iscc=(Get-Command ISCC -ErrorAction Stop).Source}
    $installerOutput=Join-Path $output 'windows-installer'
    New-Item -ItemType Directory -Force $installerOutput | Out-Null
    RunChecked {& $iscc "/DAppVersion=$version" "/DPublishDirectory=$package" "/O$installerOutput" installer/CamberRust.iss}
    $setup=Join-Path $installerOutput "Camber-Setup-$version.exe"
    if($ReleasePackage){
        RunChecked {signtool sign /sha1 $env:CAMBER_SIGNING_CERT_SHA1 /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 $setup}
        RunChecked {signtool verify /pa /all $setup}
        RunChecked {python "$PSScriptRoot/beta-readiness.py" --evidence "$CamberProjectRoot/artifacts/beta/evidence.json"}
    }
    Write-Host "Windows Setup: $setup"
}
Write-Host "Windows package (Rust): $package"
Write-Host 'No installation or deployment was performed. Security and physical-device release gates still apply.'
