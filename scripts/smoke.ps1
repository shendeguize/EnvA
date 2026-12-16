# Product smoke test for a built Enva binary on Windows.
#
# Usage (from the repository root):
#   pwsh -File scripts/smoke.ps1 -BinaryPath release\enva-windows-x86_64.exe
#
# Exercises the shipped binary surfaces only: version, vault self-test, a
# throwaway vault (init/set/get/assign/export) in a temp directory, and the
# embedded web UI answering HTTP 200. The temp directory is removed on exit.

[CmdletBinding()]
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [string]$BinaryPath
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

if (-not (Test-Path -LiteralPath $BinaryPath -PathType Leaf)) {
    throw "error: binary not found: $BinaryPath"
}

$binary = (Resolve-Path -LiteralPath $BinaryPath).Path
$tempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("enva-smoke-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tempDir -Force | Out-Null

$vaultPath = Join-Path $tempDir "smoke.vault.json"
$serveLog = Join-Path $tempDir "serve.log"
$serverProcess = $null

function Invoke-Enva {
    param([string[]]$Arguments)

    & $binary @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "error: enva $($Arguments -join ' ') exited with code $LASTEXITCODE"
    }
}

try {
    $env:ENVA_PASSWORD = "enva-smoke-password"

    Write-Host "==> enva --version"
    Invoke-Enva @("--version")

    Write-Host "==> enva completions powershell"
    $completions = (& $binary "completions" "powershell" | Out-String)
    if ($LASTEXITCODE -ne 0) {
        throw "error: enva completions powershell exited with code $LASTEXITCODE"
    }
    if ($completions -notmatch "enva") {
        throw "error: PowerShell completions did not mention enva"
    }

    Write-Host "==> enva vault self-test"
    Invoke-Enva @("vault", "self-test")

    Write-Host "==> vault init / set / get"
    Invoke-Enva @("vault", "init", "--vault", $vaultPath)
    Invoke-Enva @("vault", "set", "smoke-alias", "-k", "SMOKE_KEY", "-V", "smoke-value", "--vault", $vaultPath)
    $value = (& $binary "vault" "get" "smoke-alias" "--vault" $vaultPath | Out-String)
    if ($LASTEXITCODE -ne 0) {
        throw "error: enva vault get exited with code $LASTEXITCODE"
    }
    if ($value -notmatch "smoke-value") {
        throw "error: vault get did not return the stored value"
    }

    Write-Host "==> enva vault list --json"
    $listJson = (& $binary "vault" "list" "--json" "--vault" $vaultPath | Out-String)
    if ($LASTEXITCODE -ne 0) {
        throw "error: enva vault list --json exited with code $LASTEXITCODE"
    }
    if ($listJson -notmatch '"alias": "smoke-alias"') {
        throw "error: vault list --json did not contain smoke-alias"
    }
    if ($listJson -match "smoke-value") {
        throw "error: vault list --json leaked the secret value"
    }

    Write-Host "==> enva doctor --json"
    $doctorJson = (& $binary "doctor" "--json" "--vault" $vaultPath | Out-String)
    if ($LASTEXITCODE -ne 0) {
        throw "error: enva doctor --json exited with code $LASTEXITCODE"
    }
    if ($doctorJson -notmatch '"vault_exists": true') {
        throw "error: doctor did not report the smoke vault as existing"
    }
    if ($doctorJson -notmatch '"web"') {
        throw "error: doctor JSON did not include web settings"
    }
    if ($doctorJson -notmatch '"vault_format": "2.1"') {
        throw "error: doctor JSON did not report vault format 2.1"
    }
    if ($doctorJson -notmatch '"vault_parseable": true') {
        throw "error: doctor JSON did not report a parseable vault"
    }
    if ($doctorJson -notmatch '"config_files":' -or $doctorJson -notmatch '"config_files_valid":') {
        throw "error: doctor JSON did not report effective config files"
    }
    if ($doctorJson -notmatch '"vault_readable": true' -or $doctorJson -notmatch '"vault_writable": true') {
        throw "error: doctor JSON did not report a readable/writable vault"
    }
    if ($doctorJson -notmatch '"vault_size_bytes":') {
        throw "error: doctor JSON did not report vault size"
    }

    Write-Host "==> enva doctor --strict (missing vault)"
    & $binary "doctor" "--strict" "--json" "--vault" (Join-Path $tempDir "missing-vault.json") | Out-Null
    if ($LASTEXITCODE -ne 1) {
        throw "error: doctor --strict did not fail for a missing vault (exit $LASTEXITCODE)"
    }

    Write-Host "==> enva doctor --strict"
    Invoke-Enva @("doctor", "--strict", "--vault", $vaultPath)

    Write-Host "==> vault assign"
    Invoke-Enva @("vault", "assign", "smoke-alias", "--app", "smoke-app", "--vault", $vaultPath)

    Write-Host "==> vault export"
    $exported = (& $binary "vault" "export" "--vault" $vaultPath "--format" "env" | Out-String)
    if ($LASTEXITCODE -ne 0) {
        throw "error: enva vault export exited with code $LASTEXITCODE"
    }
    if ($exported -notmatch "SMOKE_KEY") {
        throw "error: vault export did not contain SMOKE_KEY"
    }

    Write-Host "==> enva serve"
    $port = Get-Random -Minimum 20000 -Maximum 40000
    $serverProcess = Start-Process -FilePath $binary `
        -ArgumentList @("serve", "--host", "127.0.0.1", "--port", "$port", "--no-open", "--vault", $vaultPath) `
        -PassThru -NoNewWindow -RedirectStandardOutput $serveLog -RedirectStandardError "$serveLog.err"

    $ready = $false
    for ($attempt = 0; $attempt -lt 40; $attempt++) {
        Start-Sleep -Milliseconds 250
        try {
            $response = Invoke-WebRequest -Uri "http://127.0.0.1:$port/" -UseBasicParsing -TimeoutSec 2
            if ($response.StatusCode -eq 200) {
                $ready = $true
                break
            }
        }
        catch {
            # Server not listening yet; keep polling.
        }
    }
    if (-not $ready) {
        if (Test-Path -LiteralPath $serveLog) {
            Get-Content -LiteralPath $serveLog -ErrorAction SilentlyContinue | Write-Host
        }
        throw "error: web UI did not answer HTTP 200 on port $port"
    }
    if ($response.Headers["Origin-Agent-Cluster"] -ne "?1") {
        throw "error: Origin-Agent-Cluster header missing"
    }
    if ($response.Headers["X-Permitted-Cross-Domain-Policies"] -ne "none") {
        throw "error: X-Permitted-Cross-Domain-Policies header missing"
    }
    $doctorConfig = Join-Path $tempDir "doctor.yaml"
    Set-Content -LiteralPath $doctorConfig -Value @('web:', '  host: "127.0.0.1"', "  port: $port")
    $doctorLive = (& $binary "doctor" "--json" "--vault" $vaultPath "--config" $doctorConfig | Out-String)
    if ($LASTEXITCODE -ne 0) {
        throw "error: enva doctor --json exited with code $LASTEXITCODE"
    }
    if ($doctorLive -notmatch '"reachable": true') {
        throw "error: doctor did not report the running server as reachable"
    }
    Write-Host "web UI responded HTTP 200 with security headers"

    Write-Host "Enva smoke test passed"
}
finally {
    if ($null -ne $serverProcess) {
        Stop-Process -Id $serverProcess.Id -Force -ErrorAction SilentlyContinue
    }
    Remove-Item Env:ENVA_PASSWORD -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue
}
