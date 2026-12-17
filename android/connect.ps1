param([switch]$Pair,[switch]$Read,[switch]$Direct)
$ErrorActionPreference = 'Stop'
if ($Direct) {
    $name = (tailscale status --json | ConvertFrom-Json).Self.DNSName.TrimEnd('.')
    if (!$name) { throw 'Connect to Tailscale first.' }
    Write-Output "https://$($name):8443"
    return
}
$folder = Join-Path $env:LOCALAPPDATA 'Lithocode'
$keyFile = Join-Path $folder 'bridge.dpapi'
New-Item -ItemType Directory -Force -Path $folder | Out-Null
if (!(Test-Path $keyFile)) {
    $buffer = New-Object byte[] 32
    $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
    try { $rng.GetBytes($buffer) } finally { $rng.Dispose() }
    $secret = ConvertTo-SecureString ([Convert]::ToBase64String($buffer)) -AsPlainText -Force
    ConvertFrom-SecureString $secret | Set-Content -Encoding ascii $keyFile
}
$secure = ConvertTo-SecureString (Get-Content $keyFile)
$credential = New-Object System.Net.NetworkCredential('local',$secure)
$hostName = (tailscale status --json | ConvertFrom-Json).Self.DNSName.TrimEnd('.')
if (!$hostName) { throw 'Connect to Tailscale first.' }
if ($Pair) {
    Write-Output "Server address  https://$($hostName):8446"
    Write-Output ('Access token    ' + $credential.Password)
    return
}
$routes = tailscale serve status | Out-String
if ($routes.Contains(':8446') -and $routes -notmatch ':8446[^\n]*\n[^\n]*127\.0\.0\.1:8787') {
    throw 'Tailscale port 8446 already has a different route.'
}
if (Get-NetTCPConnection -LocalPort 8787 -State Listen -ErrorAction SilentlyContinue) {
    throw 'Port 8787 is in use. Stop the previous bridge before restarting.'
}
$params = @{ FilePath=(Get-Command litho-bridge.exe).Source; WindowStyle='Hidden'; WorkingDirectory=(Get-Location).Path; PassThru=$true }
if ($Read) { $params.ArgumentList='--read' }
$previous = $env:LITHO_BRIDGE_TOKEN
try {
    $env:LITHO_BRIDGE_TOKEN = $credential.Password
    $child = Start-Process @params
} finally { $env:LITHO_BRIDGE_TOKEN = $previous }
try {
    Start-Sleep -Milliseconds 800
    if ($child.HasExited) { throw 'Bridge failed to start.' }
    $headers = @{Authorization='Bearer '+$credential.Password}
    $health = Invoke-RestMethod -Uri 'http://127.0.0.1:8787/health' -Headers $headers
    if ($health.status -ne 'ok') { throw 'Bridge health check failed.' }
    if (!$routes.Contains(':8446')) { tailscale serve --bg --https=8446 http://127.0.0.1:8787 }
    if ($LASTEXITCODE) { throw 'Tailscale Serve failed.' }
} catch {
    if (!$child.HasExited) { $child.Kill() }
    throw
}
Write-Output 'Bridge ready. Use -Pair to display private connection details.'
