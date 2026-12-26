[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$PublishDirectory,
    [switch]$Launch,
    [switch]$ImplementationOnly,
    # Check the Rust package (Camber.exe and Camber.Camera.dll) instead of the C# one.
    [switch]$Rust,
    [ValidateRange(1, 30)][int]$StartupTimeoutSeconds = 8
)
$ErrorActionPreference = 'Stop'
$publishPath = (Resolve-Path -LiteralPath $PublishDirectory).Path
$rootPath=$publishPath
if($Rust){
    foreach($name in @('Camber.exe','Camber.Camera.dll')){
        $file=Join-Path $publishPath $name
        if(!(Test-Path -LiteralPath $file -PathType Leaf) -or (Get-Item -LiteralPath $file).Length -eq 0){throw "The Rust package is missing $name."}
    }
    $camber=Join-Path $publishPath 'Camber.exe'
    # Setup runs Camber.exe before it installs the Visual C++ runtime, so the C runtime must be linked in.
    $image=[Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($camber))
    if($image -match '(?i)vcruntime140(_1)?\.dll|msvcp140'){throw 'Camber.exe depends on the Visual C++ runtime; build with .cargo/config.toml (crt-static).'}
    Write-Host 'PASS: Camber.exe and Camber.Camera.dll are packaged; Camber.exe needs no Visual C++ runtime.'
    # The notices for the crates in Camber.exe must ship with it and match this Cargo.lock.
    $licenses=Join-Path $publishPath 'licenses'
    foreach($name in @('NOTICE.md','Rust-crates.txt','Rust-standard-library.html','Slint-Royalty-free-2.0.md')){
        $file=Join-Path $licenses $name
        if(!(Test-Path -LiteralPath $file -PathType Leaf) -or (Get-Item -LiteralPath $file).Length -eq 0){throw "The Rust package is missing licenses/$name."}
    }
    $lock=(Get-Content -LiteralPath (Join-Path $PSScriptRoot '../Cargo.lock') -Raw -Encoding UTF8).Replace("`r`n","`n")
    $sha=[Security.Cryptography.SHA256]::Create()
    try{$digest=-join ($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($lock)) | ForEach-Object {$_.ToString('x2')})}finally{$sha.Dispose()}
    $crates=Get-Content -LiteralPath (Join-Path $licenses 'Rust-crates.txt') -Raw -Encoding UTF8
    if(!$crates.Contains("Cargo.lock SHA-256 (LF line endings): $digest")){throw 'licenses/Rust-crates.txt does not match Cargo.lock. Run python tools/rust-notices.py.'}
    if(!$crates.Contains('LicenseRef-Slint-Royalty-free-2.0')){throw 'licenses/Rust-crates.txt has no Slint license notice.'}
    Write-Host 'PASS: Rust crate, standard library and Slint notices are packaged and match Cargo.lock.'
    # Read-only: lists processes and exits. 20 only means a Camber is open on this PC right now.
    $check=Start-Process -FilePath $camber -ArgumentList '--check-running' -WindowStyle Hidden -Wait -PassThru
    if($check.ExitCode -notin @(0,20)){throw "Camber.exe --check-running failed ($($check.ExitCode))."}
    Write-Host "PASS: Camber.exe --check-running answers Setup (exit $($check.ExitCode))."
    return
}
if(Test-Path -LiteralPath (Join-Path $publishPath 'app')){$publishPath=Join-Path $publishPath 'app'}
foreach ($name in @('Camber.Desktop.exe', 'Camber.Desktop.dll', 'Camber.Desktop.pri', 'Camber.Desktop.runtimeconfig.json', 'Microsoft.ui.xaml.dll')) {
    $file = Join-Path $publishPath $name
    if (!(Test-Path -LiteralPath $file -PathType Leaf) -or (Get-Item -LiteralPath $file).Length -eq 0) {
        throw "The Windows package is missing a required startup file: $name"
    }
}
Write-Host 'PASS: required Windows startup files are packaged.'
if(!$ImplementationOnly){
    foreach($name in @('Camber.Media.exe','Camber.Camera.dll','Camber.UpgradeCheck.exe','libwebrtc.dll')){
        if(!(Test-Path -LiteralPath (Join-Path $publishPath $name))){throw "Missing native application file: $name"}
    }
    $launcher=Join-Path $rootPath 'Camber.Desktop.exe'
    if(!(Test-Path -LiteralPath $launcher)){throw 'The root launcher is missing.'}
    & $launcher --verify-layout
    if($LASTEXITCODE -ne 0){throw 'The launcher cannot locate its application.'}
    Write-Host 'PASS: root launcher and native package layout.'
}
if ($Launch) {
    $process = Start-Process -FilePath (Join-Path $publishPath 'Camber.Desktop.exe') -WorkingDirectory $publishPath -WindowStyle Hidden -PassThru
    try {
        if ($process.WaitForExit($StartupTimeoutSeconds * 1000)) {
            throw "Published application exited during startup (code $($process.ExitCode))."
        }
        $process.Refresh()
        if ($process.MainWindowTitle -ne 'Camber Camera') { throw 'Published application did not create the Camber Camera window.' }
        Write-Host 'PASS: published application opens its native window without a startup crash.'
    }
    finally {
        # This is the precise process created above, never another user's app instance.
        if (!$process.HasExited) { Stop-Process -Id $process.Id -ErrorAction SilentlyContinue }
        $process.Dispose()
    }
}
