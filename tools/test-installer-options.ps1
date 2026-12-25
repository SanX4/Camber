[CmdletBinding()]
param([string]$ReportDirectory,[string]$FixtureProgram)
$ErrorActionPreference='Stop'
$projectRoot=Split-Path $PSScriptRoot -Parent
# $PSScriptRoot is empty in param() defaults for [CmdletBinding()] scripts run with -File on Windows PowerShell 5.1.
if(-not $ReportDirectory){$ReportDirectory=Join-Path $PSScriptRoot '../artifacts/installer-options-tests'}
$reportPath=[IO.Path]::GetFullPath($ReportDirectory)
$artifactPath=[IO.Path]::GetFullPath((Join-Path $projectRoot 'artifacts'))+[IO.Path]::DirectorySeparatorChar
if(!$reportPath.StartsWith($artifactPath,[StringComparison]::OrdinalIgnoreCase)){throw 'Test output must stay inside project artifacts.'}
New-Item -ItemType Directory -Force $reportPath | Out-Null
$compiler=Join-Path $projectRoot '.tools/InnoSetup/ISCC.exe'
# Production Setup shares options.iss between the C# build and the Rust build; test both layouts.
$layouts=@(
    @{Name='csharp';Executable='Camber.Desktop.exe';Startup='--startup'},
    @{Name='rust';Executable='Camber.exe';Startup='--background'}
)
$results=[Collections.Generic.List[string]]::new()
$shell=New-Object -ComObject WScript.Shell
function RunFixture([string]$fixture,[hashtable]$layout,[string]$target,[string]$tasks,[string]$label) {
    $arguments=@('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART',"/DIR=`"$target`"","/TASKS=`"$tasks`"","/LOG=`"$(Join-Path $reportPath "$label.log")`"")
    $process=Start-Process -FilePath $fixture -ArgumentList $arguments -WindowStyle Hidden -PassThru
    if(!$process.WaitForExit(30000)){Stop-Process -Id $process.Id;throw 'Fixture timed out.'}
    if($process.ExitCode -ne 0){throw "Fixture failed: $label ($($process.ExitCode))"}
    $process.Dispose()
    foreach($task in @('desktopicon','startup')) {
        $folder=if($task -eq 'startup'){'test-startup'}else{'test-desktop'}
        $link=Join-Path $target "$folder/Camber Camera.lnk"
        $selected=$task -in $tasks.Split(',')
        if((Test-Path -LiteralPath $link) -ne $selected){throw "Incorrect $task selection: $label"}
        if($selected) {
            $shortcut=$shell.CreateShortcut($link)
            if($shortcut.TargetPath -ne (Join-Path $target $layout.Executable)){throw "Shortcut target lost the custom installation folder or program: $label"}
            if($shortcut.WorkingDirectory -ne $target){throw "Shortcut working directory is incorrect: $label"}
            $expected=if($task -eq 'startup'){$layout.Startup}else{''}
            if($shortcut.Arguments -ne $expected){throw "Shortcut has incorrect startup arguments: $label"}
        }
    }
    $results.Add("PASS $label - selected links, custom folder, $($layout.Executable) target, working directory and startup arguments")
}
function UninstallFixture([hashtable]$layout,[string]$target,[string]$label) {
    $uninstaller=Join-Path $target 'unins000.exe'
    $process=Start-Process -FilePath $uninstaller -ArgumentList @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART',"/LOG=`"$(Join-Path $reportPath "$label-uninstall.log")`"") -WindowStyle Hidden -PassThru
    if(!$process.WaitForExit(30000)){Stop-Process -Id $process.Id;throw 'Fixture uninstall timed out.'}
    if($process.ExitCode -ne 0){throw 'Fixture uninstall failed.'}
    $process.Dispose()
    foreach($relative in @($layout.Executable,'test-desktop/Camber Camera.lnk','test-startup/Camber Camera.lnk')) {
        if(Test-Path -LiteralPath (Join-Path $target $relative)){throw "Fixture left a managed file: $relative"}
    }
    $results.Add("PASS $label - uninstall removes only fixture executable and selected links")
}
try {
    foreach($layout in $layouts) {
        $name="Camber-Installer-Options-Fixture-$($layout.Name)"
        $defines=@("/DCamberExecutable=$($layout.Executable)","/DCamberStartupArguments=$($layout.Startup)")
        if($FixtureProgram){$defines+="/DFixtureProgram=$([IO.Path]::GetFullPath($FixtureProgram))"}
        & $compiler '/Q' "/O$reportPath" "/F$name" @defines (Join-Path $projectRoot 'installer/tests/options-fixture.iss')
        if($LASTEXITCODE -ne 0){throw "Fixture compilation failed: $($layout.Name)"}
        $fixture=Join-Path $reportPath "$name.exe"
        foreach($case in @(@('none',''),@('desktop','desktopicon'),@('startup','startup'),@('both','desktopicon,startup'))) {
            $target=Join-Path $reportPath "Custom location with spaces/$($layout.Name)/$($case[0])"
            RunFixture $fixture $layout $target $case[1] "$($layout.Name)-fresh-$($case[0])"
            UninstallFixture $layout $target "$($layout.Name)-$($case[0])"
        }
        $target=Join-Path $reportPath "Custom location with spaces/$($layout.Name)/upgrade"
        RunFixture $fixture $layout $target 'desktopicon,startup' "$($layout.Name)-upgrade-before"
        RunFixture $fixture $layout $target 'desktopicon' "$($layout.Name)-upgrade-disable-startup"
        RunFixture $fixture $layout $target '' "$($layout.Name)-upgrade-disable-both"
        UninstallFixture $layout $target "$($layout.Name)-upgrade"
    }
    $results | Set-Content -LiteralPath (Join-Path $reportPath 'results.txt') -Encoding UTF8
    $results | ForEach-Object {Write-Host $_}
    Write-Host 'Fixture only: actual elevation, common shell folders, camera registration and firewall lifecycle remain separate tests.'
} finally {[Runtime.InteropServices.Marshal]::ReleaseComObject($shell) | Out-Null}
