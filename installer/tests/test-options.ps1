# Compiles installer/tests/options-fixture.iss and checks Setup's two optional shortcuts:
# fresh installs with each choice, a custom folder with spaces, upgrades that turn a choice off,
# and an uninstall that removes only what it made. Needs no administrator rights.
[CmdletBinding()]
param([string]$ReportDirectory,[string]$FixtureProgram)
$ErrorActionPreference='Stop'
$projectRoot=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
# $PSScriptRoot is empty in param() defaults under Windows PowerShell 5.1, so defaults are set here.
if(-not $ReportDirectory){$ReportDirectory=Join-Path $projectRoot 'target\installer-options-tests'}
$reportPath=[IO.Path]::GetFullPath($ReportDirectory)
$targetPath=[IO.Path]::GetFullPath((Join-Path $projectRoot 'target'))+[IO.Path]::DirectorySeparatorChar
if(!$reportPath.StartsWith($targetPath,[StringComparison]::OrdinalIgnoreCase)){throw 'Test output must stay inside target.'}
if(Test-Path -LiteralPath $reportPath){Remove-Item -LiteralPath $reportPath -Recurse -Force}
New-Item -ItemType Directory -Force $reportPath | Out-Null
$compiler=@((Join-Path $projectRoot '.tools\InnoSetup\ISCC.exe'),"${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe","$env:ProgramFiles\Inno Setup 6\ISCC.exe") | Where-Object {Test-Path -LiteralPath $_} | Select-Object -First 1
if(!$compiler){throw 'Inno Setup 6.6 or later is needed (ISCC.exe).'}
$executable='Camber.exe'
$startupArguments='--background'
$results=[Collections.Generic.List[string]]::new()
$shell=New-Object -ComObject WScript.Shell

function Invoke-Fixture([string]$fixture,[string]$target,[string]$tasks,[string]$label) {
    $arguments=@('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART',"/DIR=`"$target`"","/TASKS=`"$tasks`"","/LOG=`"$(Join-Path $reportPath "$label.log")`"")
    $process=Start-Process -FilePath $fixture -ArgumentList $arguments -WindowStyle Hidden -PassThru
    if(!$process.WaitForExit(30000)){Stop-Process -Id $process.Id;throw "Fixture timed out: $label"}
    if($process.ExitCode -ne 0){throw "Fixture failed: $label ($($process.ExitCode))"}
    $process.Dispose()
    foreach($task in @('desktopicon','startup')) {
        $folder=if($task -eq 'startup'){'test-startup'}else{'test-desktop'}
        $link=Join-Path $target "$folder\Camber Camera.lnk"
        $selected=$task -in $tasks.Split(',')
        if((Test-Path -LiteralPath $link) -ne $selected){throw "Wrong $task shortcut state: $label"}
        if($selected) {
            $shortcut=$shell.CreateShortcut($link)
            if($shortcut.TargetPath -ne (Join-Path $target $executable)){throw "Shortcut lost the custom folder or program: $label"}
            if($shortcut.WorkingDirectory -ne $target){throw "Shortcut working folder is wrong: $label"}
            $expected=if($task -eq 'startup'){$startupArguments}else{''}
            if($shortcut.Arguments -ne $expected){throw "Shortcut arguments are wrong: $label"}
        }
    }
    $results.Add("PASS $label")
}

function Remove-Fixture([string]$target,[string]$label) {
    $process=Start-Process -FilePath (Join-Path $target 'unins000.exe') -ArgumentList @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART',"/LOG=`"$(Join-Path $reportPath "$label-uninstall.log")`"") -WindowStyle Hidden -PassThru
    if(!$process.WaitForExit(30000)){Stop-Process -Id $process.Id;throw "Uninstall timed out: $label"}
    if($process.ExitCode -ne 0){throw "Uninstall failed: $label"}
    $process.Dispose()
    foreach($relative in @($executable,'test-desktop\Camber Camera.lnk','test-startup\Camber Camera.lnk')) {
        if(Test-Path -LiteralPath (Join-Path $target $relative)){throw "Uninstall left $relative behind: $label"}
    }
    $results.Add("PASS $label uninstall")
}

try {
    $name='Camber-Installer-Options-Fixture'
    $defines=@()
    if($FixtureProgram){$defines+="/DFixtureProgram=$([IO.Path]::GetFullPath($FixtureProgram))"}
    elseif(!(Test-Path -LiteralPath (Join-Path $projectRoot 'native\build\Camber.ImageTests.exe'))){throw 'Build native\build first (native\build.ps1) or pass -FixtureProgram.'}
    & $compiler '/Q' "/O$reportPath" "/F$name" @defines (Join-Path $PSScriptRoot 'options-fixture.iss')
    if($LASTEXITCODE -ne 0){throw 'The fixture did not compile.'}
    $fixture=Join-Path $reportPath "$name.exe"
    foreach($case in @(@('none',''),@('desktop','desktopicon'),@('startup','startup'),@('both','desktopicon,startup'))) {
        $target=Join-Path $reportPath "Custom folder with spaces\$($case[0])"
        Invoke-Fixture $fixture $target $case[1] "fresh-$($case[0])"
        Remove-Fixture $target $case[0]
    }
    $target=Join-Path $reportPath 'Custom folder with spaces\upgrade'
    Invoke-Fixture $fixture $target 'desktopicon,startup' 'upgrade-both'
    Invoke-Fixture $fixture $target 'desktopicon' 'upgrade-drop-startup'
    Invoke-Fixture $fixture $target '' 'upgrade-drop-both'
    Remove-Fixture $target 'upgrade'
    $results | ForEach-Object {Write-Host $_}
    Write-Host 'The fixture covers shortcuts only; elevation, the camera registration and the firewall rules are tested by installing Setup.'
} finally {[Runtime.InteropServices.Marshal]::ReleaseComObject($shell) | Out-Null}
