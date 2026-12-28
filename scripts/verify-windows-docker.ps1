# Exit TikTok — Physical Windows Host Verification Script (Docker Desktop + WSL2)
# Runs a real end-to-end Linux-container smoke test against the public GHCR
# image on an isolated project/port/volume without touching any existing stack.
#
# Usage on a Windows 10/11 PC with Docker Desktop (WSL2, Linux containers):
#   .\scripts\verify-windows-docker.ps1 -Version "0.16.2"

param(
    [string]$Version = "0.16.2",
    [int]$Port = 18082
)

$ErrorActionPreference = "Stop"
$Project = "et-win-verify"
$TempDir = Join-Path $env:TEMP ("et-win-verify-" + [System.Guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Force -Path $TempDir | Out-Null

try {
    $osType = (docker info --format "{{.OSType}}").Trim().ToLower()
    if ($osType -ne "linux") {
        throw "Docker Desktop must be set to Linux containers (currently '$osType')."
    }

    $BaseUrl = "https://github.com/lagraviereScience/tiktokCollectionDownloader/releases/download/v$Version"
    Write-Host "==> Downloading release assets for v$Version ..."
    Invoke-WebRequest -Uri "$BaseUrl/compose.yaml" -OutFile (Join-Path $TempDir "compose.yaml") -UseBasicParsing
    Invoke-WebRequest -Uri "$BaseUrl/env.example" -OutFile (Join-Path $TempDir ".env") -UseBasicParsing

    $compose = Get-Content (Join-Path $TempDir "compose.yaml") -Raw
    $compose = $compose -replace "^name: .*", "name: $Project" -replace "container_name: exit-tiktok", "container_name: $Project"
    Set-Content (Join-Path $TempDir "compose.yaml") $compose

    $envText = Get-Content (Join-Path $TempDir ".env") -Raw
    $envText = $envText -replace "(?m)^HOST_PORT=.*", "HOST_PORT=$Port" -replace "(?m)^PUBLIC_ORIGIN=.*", "PUBLIC_ORIGIN=http://127.0.0.1:$Port"
    Set-Content (Join-Path $TempDir ".env") $envText

    Push-Location $TempDir
    try {
        Write-Host "==> Pulling public GHCR image..."
        docker compose -p $Project pull
        if ($LASTEXITCODE -ne 0) { throw "docker compose pull failed" }

        Write-Host "==> Starting container..."
        docker compose -p $Project up -d
        if ($LASTEXITCODE -ne 0) { throw "docker compose up -d failed" }

        $HealthUrl = "http://127.0.0.1:$Port/api/health"
        $ok = $false
        for ($i = 0; $i -lt 30; $i++) {
            try {
                $h = Invoke-RestMethod -Uri $HealthUrl -TimeoutSec 3
                if ($h.status -eq "ok" -and $h.database -eq $true -and $h.version -eq $Version) {
                    $ok = $true
                    Write-Host "==> Health OK: $($h | ConvertTo-Json -Compress)"
                    break
                }
            } catch { Start-Sleep -Seconds 2 }
        }
        if (-not $ok) { throw "Health check failed or version mismatch." }

        Write-Host "==> Testing account persistence across restart..."
        $sess = New-Object Microsoft.PowerShell.Commands.WebRequestSession
        Invoke-RestMethod -Uri "http://127.0.0.1:$Port/api/auth/register" -Method POST `
            -ContentType "application/json" -Headers @{ Origin = "http://127.0.0.1:$Port" } `
            -Body '{"login":"winverifyuser","password":"win-verify-password-123"}' -WebSession $sess | Out-Null

        docker compose -p $Project restart | Out-Null
        Start-Sleep -Seconds 3
        $me = Invoke-RestMethod -Uri "http://127.0.0.1:$Port/api/auth/me" -WebSession $sess
        if ($me.login -ne "winverifyuser") { throw "Persistence check failed after restart." }
        Write-Host "==> PASSED: Real Windows Docker Desktop + WSL2 install, pull, health & persistence verified!"
    } finally {
        docker compose -p $Project down -v | Out-Null
        Pop-Location
    }
} finally {
    Remove-Item -Recurse -Force $TempDir -ErrorAction SilentlyContinue
}
