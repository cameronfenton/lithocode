param([Parameter(Mandatory)][string]$Vsix)
$ErrorActionPreference = 'Stop'
$package = (Resolve-Path $Vsix).Path
$root = Join-Path ([IO.Path]::GetTempPath()) ("litho-vsix-" + [guid]::NewGuid())
$ext = Join-Path $root 'extensions'
$profile = Join-Path $root 'profile'
$driver = Join-Path $root 'driver'
New-Item -ItemType Directory $driver,$ext,$profile | Out-Null
'{"name":"litho-test-driver","publisher":"local","version":"0.0.1","engines":{"vscode":"^1.95.0"}}' | Set-Content "$driver/package.json" -Encoding ascii
$code = (Get-Command code.cmd).Source
$exe = Join-Path (Split-Path (Split-Path $code)) 'Code.exe'
& $code --user-data-dir $profile --extensions-dir $ext --install-extension $package
if ($LASTEXITCODE) { throw 'VSIX installation failed' }
$report = Join-Path $root 'report.json'
$env:LITHO_TEST_REPORT = $report
$env:LITHO_TEST_EXTENSIONS = $ext
try {
    $argsList = @("--user-data-dir=`"$profile`"", "--extensions-dir=`"$ext`"", "--extensionDevelopmentPath=`"$driver`"", "--extensionTestsPath=`"$PSScriptRoot\installed.cjs`"", '--disable-workspace-trust', '--skip-welcome', '--disable-updates')
    $proc = Start-Process -FilePath $exe -ArgumentList $argsList -WindowStyle Hidden -PassThru
    if (!$proc.WaitForExit(60000)) { $proc.Kill(); throw 'VS Code test timed out' }
    $result = Get-Content $report -Raw | ConvertFrom-Json
    if ($proc.ExitCode -or !$result.activated -or !$result.selection -or !$result.commands -or $result.cloudDefault -ne $false) { throw "Extension check failed $($result.error)" }
    $result
} finally {
    Remove-Item Env:LITHO_TEST_REPORT, Env:LITHO_TEST_EXTENSIONS -ErrorAction SilentlyContinue
}
