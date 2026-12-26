<#
.SYNOPSIS
Builds Camber Camera (Camber.Camera.dll) and runs its tests, into native\build.

.DESCRIPTION
Uses the newest Visual Studio C++ tools with a Windows 11 SDK, found with vswhere. Pass
-CompilerRoot to use a portable copy of the MSVC tools and the SDK instead. Needs CMake and Ninja.
Never registers the camera: Setup does that.

.PARAMETER CompilerRoot
A folder holding VC\Tools\MSVC and Windows Kits\10, as a portable compiler is laid out.
#>
[CmdletBinding()]
param([string]$CompilerRoot)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot

if ($CompilerRoot) {
    $CompilerRoot = (Resolve-Path -LiteralPath $CompilerRoot).Path
    $vc = Get-ChildItem (Join-Path $CompilerRoot 'VC/Tools/MSVC') -Directory | Sort-Object Name -Descending | Select-Object -First 1 -ExpandProperty FullName
    $sdk = Join-Path $CompilerRoot 'Windows Kits/10'
} else {
    $locator = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
    if (-not (Test-Path -LiteralPath $locator)) { throw 'Install the Visual Studio C++ tools and the Windows 11 SDK, or pass -CompilerRoot.' }
    $installation = & $locator -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (-not $installation) { throw 'No Visual Studio installation with the C++ tools was found.' }
    $vc = Get-ChildItem (Join-Path $installation 'VC/Tools/MSVC') -Directory | Sort-Object Name -Descending | Select-Object -First 1 -ExpandProperty FullName
    $sdk = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10'
}
# The virtual camera API arrived with the Windows 11 SDK.
$sdkVersion = Get-ChildItem (Join-Path $sdk 'Include') -Directory |
    Where-Object { Test-Path (Join-Path $_.FullName 'um/mfvirtualcamera.h') } |
    Sort-Object Name -Descending | Select-Object -First 1 -ExpandProperty Name
if (-not $vc -or -not $sdkVersion) { throw 'MSVC and a Windows 11 SDK are needed.' }

# Only the compiler and SDK paths, the same way for an installed and a portable compiler.
$env:PATH = "$vc/bin/Hostx64/x64;$sdk/bin/$sdkVersion/x64;" + $env:PATH
$env:INCLUDE = "$vc/include;$sdk/Include/$sdkVersion/ucrt;$sdk/Include/$sdkVersion/shared;$sdk/Include/$sdkVersion/um;$sdk/Include/$sdkVersion/winrt;$sdk/Include/$sdkVersion/cppwinrt"
$env:LIB = "$vc/lib/x64;$sdk/Lib/$sdkVersion/ucrt/x64;$sdk/Lib/$sdkVersion/um/x64"
$env:VSCMD_ARG_TGT_ARCH = 'x64'

$build = Join-Path $PSScriptRoot 'build'
Push-Location $repo
# CMake and the compiler write progress to stderr, which Windows PowerShell would treat as an error.
# Their exit codes decide instead.
$ErrorActionPreference = 'Continue'
try {
    cmake --fresh -S native -B $build -G Ninja '-DCMAKE_CXX_COMPILER=cl.exe' '-DCMAKE_RC_COMPILER=rc.exe' '-DCMAKE_MT=mt.exe' '-DCMAKE_BUILD_TYPE=Release'
    if ($LASTEXITCODE -ne 0) { throw 'CMake could not configure the native build.' }
    cmake --build $build
    if ($LASTEXITCODE -ne 0) { throw 'The native build failed.' }
    ctest --test-dir $build --output-on-failure
    if ($LASTEXITCODE -ne 0) { throw 'The native tests failed.' }
} finally {
    Pop-Location
}
Write-Host "Camber Camera: $(Join-Path $build 'Camber.Camera.dll')"
