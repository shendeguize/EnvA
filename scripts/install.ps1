# Enva installer for Windows.
#
# Usage (PowerShell 5.1+):
#   irm https://raw.githubusercontent.com/YoRHa-Agents/EnvA/main/scripts/install.ps1 | iex
#   # or from a checkout:
#   pwsh -File scripts/install.ps1
#
# Environment:
#   ENVA_RELEASE_TAG       pin a release tag such as v1.4.5 (default: latest)
#   ENVA_RELEASE_REPO      GitHub repository that publishes releases
#                          (default: YoRHa-Agents/EnvA)
#   ENVA_RELEASE_BASE_URL  local mirror/mock release directory URL; when set,
#                          downloads use it instead of GitHub
#   ENVA_INSTALL_DIR       install directory (default: %LOCALAPPDATA%\Enva\bin)
#
# The script downloads the matching enva-windows-*.exe asset plus the release
# SHA256SUMS manifest, verifies the digest with Get-FileHash, installs the
# binary as enva.exe, prints a PATH hint, and runs the vault self-test.

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$repo = $env:ENVA_RELEASE_REPO
if ([string]::IsNullOrWhiteSpace($repo)) {
    $repo = "YoRHa-Agents/EnvA"
}
$version = $env:ENVA_RELEASE_TAG
if ([string]::IsNullOrWhiteSpace($version)) {
    $version = ""
}
$baseUrlOverride = $env:ENVA_RELEASE_BASE_URL
if (-not [string]::IsNullOrWhiteSpace($baseUrlOverride)) {
    $releaseBaseUrl = $baseUrlOverride.TrimEnd("/")
}
elseif ($version -ne "") {
    $releaseBaseUrl = "https://github.com/$repo/releases/download/$version"
}
else {
    $releaseBaseUrl = "https://github.com/$repo/releases/latest/download"
}

if ([string]::IsNullOrWhiteSpace($env:OS) -or $env:OS -ne "Windows_NT") {
    throw "error: install.ps1 only supports Windows; use scripts/install.sh on Linux/macOS."
}

$installDir = $env:ENVA_INSTALL_DIR
if ([string]::IsNullOrWhiteSpace($installDir)) {
    $installDir = Join-Path $env:LOCALAPPDATA "Enva\bin"
}

# PROCESSOR_ARCHITECTURE reports x86 inside a 32-bit process on 64-bit Windows;
# PROCESSOR_ARCHITEW6432 carries the real architecture there.
$architecture = $env:PROCESSOR_ARCHITECTURE
if ($architecture -eq "x86" -and -not [string]::IsNullOrWhiteSpace($env:PROCESSOR_ARCHITEW6432)) {
    $architecture = $env:PROCESSOR_ARCHITEW6432
}
switch ($architecture) {
    "AMD64" { $asset = "enva-windows-x86_64.exe" }
    "ARM64" { $asset = "enva-windows-aarch64.exe" }
    default { throw "error: unsupported Windows architecture: $architecture" }
}

$tempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("enva-install-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tempDir -Force | Out-Null
$downloaded = Join-Path $tempDir $asset
$sumsPath = Join-Path $tempDir "SHA256SUMS"

try {
    $ProgressPreference = "SilentlyContinue"

    Write-Host "Detected platform: $asset"
    Write-Host "Install directory: $installDir"

    Write-Host "Downloading $releaseBaseUrl/SHA256SUMS ..."
    Invoke-WebRequest -Uri "$releaseBaseUrl/SHA256SUMS" -OutFile $sumsPath -UseBasicParsing -MaximumRetryCount 5 -RetryIntervalSec 2

    Write-Host "Downloading $releaseBaseUrl/$asset ..."
    Invoke-WebRequest -Uri "$releaseBaseUrl/$asset" -OutFile $downloaded -UseBasicParsing -MaximumRetryCount 5 -RetryIntervalSec 2

    $expectedHash = $null
    foreach ($line in (Get-Content -LiteralPath $sumsPath)) {
        if ($line -match '^(?<hash>[0-9a-fA-F]{64})\s+\*?(?<name>\S+)\s*$') {
            if ($Matches["name"] -eq $asset) {
                $expectedHash = $Matches["hash"].ToLowerInvariant()
                break
            }
        }
    }
    if ($null -eq $expectedHash) {
        throw "error: SHA256SUMS has no entry for $asset; refusing to install."
    }

    $actualHash = (Get-FileHash -LiteralPath $downloaded -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actualHash -ne $expectedHash) {
        throw "error: checksum mismatch for $asset (expected $expectedHash, got $actualHash); refusing to install."
    }
    Write-Host "Checksum verified: $asset"

    New-Item -ItemType Directory -Path $installDir -Force | Out-Null
    $destination = Join-Path $installDir "enva.exe"
    if (Test-Path -LiteralPath $destination) {
        Remove-Item -LiteralPath $destination -Force
    }
    # Copy (not move): %TEMP% and %LOCALAPPDATA% can live on different volumes,
    # and the temp download is removed in the finally block either way.
    Copy-Item -LiteralPath $downloaded -Destination $destination -Force

    Write-Host ""
    Write-Host "Installed: $destination"
    Write-Host ""

    $pathEntries = @($env:PATH -split ";" | Where-Object { -not [string]::IsNullOrWhiteSpace($_) })
    if (-not ($pathEntries -contains $installDir)) {
        Write-Host "Add to your PATH (new shells):"
        Write-Host "  [Environment]::SetEnvironmentVariable('Path', [Environment]::GetEnvironmentVariable('Path', 'User') + ';$installDir', 'User')"
        Write-Host ""
    }

    Write-Host "Running self-test..."
    & $destination --version
    if ($LASTEXITCODE -ne 0) {
        throw "error: installed binary failed to report its version (exit code $LASTEXITCODE)"
    }
    & $destination vault self-test
    if ($LASTEXITCODE -ne 0) {
        throw "error: installed binary failed its vault self-test (exit code $LASTEXITCODE)"
    }

    Write-Host ""
    Write-Host "Installation complete. Run 'enva --help' to get started."
}
finally {
    Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue
}
