# Exit TikTok — Windows PowerShell installation helper (Docker Desktop + WSL2)
# Requires Windows 10/11 with WSL2 and Docker Desktop configured for Linux containers.
#
# Usage:
#   .\install-windows.ps1 [-Version "v0.16.0"] [-InstallDir ".\exit-tiktok"]

param(
    [string]$Version = "latest",
    [string]$InstallDir = ".\exit-tiktok",
    [string]$BaseUrlOverride = ""
)

$ErrorActionPreference = "Stop"
$Repo = "lagraviereScience/tiktokCollectionDownloader"

Write-Host "==> Checking Docker and Docker Compose..."
if (-not (Get-Command docker -ErrorAction SilentlyContinue)) {
    throw "Docker is not installed. Install Docker Desktop (with WSL2 Linux containers): https://docs.docker.com/desktop/install/windows-install/"
}

docker compose version | Out-Null
if ($LASTEXITCODE -ne 0) {
    throw "Docker Compose plugin is not available. Ensure Docker Desktop is installed and updated."
}

$osType = (docker info --format "{{.OSType}}" 2>$null)
if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($osType)) {
    throw "Docker Desktop is not running. Start Docker Desktop and wait until it reports healthy."
}
if ($osType.Trim().ToLower() -ne "linux") {
    throw "Docker Desktop is using '$($osType.Trim())' containers. Switch Docker Desktop to Linux containers and retry."
}

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Push-Location $InstallDir
try {
    if (-not [string]::IsNullOrWhiteSpace($BaseUrlOverride)) {
        $BaseUrl = $BaseUrlOverride.TrimEnd("/")
    } elseif ($Version -eq "latest") {
        $BaseUrl = "https://github.com/$Repo/releases/latest/download"
    } else {
        $BaseUrl = "https://github.com/$Repo/releases/download/$Version"
    }

    Write-Host "==> Downloading release files from $BaseUrl ..."
    Invoke-WebRequest -Uri "$BaseUrl/compose.yaml" -OutFile "compose.yaml" -UseBasicParsing
    Invoke-WebRequest -Uri "$BaseUrl/.env.example" -OutFile ".env.example" -UseBasicParsing

    if (-not (Test-Path ".env")) {
        Copy-Item ".env.example" ".env"
        Write-Host "==> Created .env from .env.example"
    } else {
        Write-Host "==> Keeping existing .env"
    }

    Write-Host "==> Pulling Exit TikTok container image..."
    docker compose pull
    if ($LASTEXITCODE -ne 0) { throw "docker compose pull failed." }

    Write-Host "==> Starting Exit TikTok..."
    docker compose up -d
    if ($LASTEXITCODE -ne 0) { throw "docker compose up -d failed." }

    $Port = "8080"
    $portLine = Get-Content ".env" | Where-Object { $_ -match "^HOST_PORT=" } | Select-Object -First 1
    if ($portLine) {
        $Port = ($portLine -split "=", 2)[1].Trim()
    }

    $HealthUrl = "http://127.0.0.1:$Port/api/health"
    Write-Host "==> Waiting for health check at $HealthUrl ..."
    for ($i = 0; $i -lt 30; $i++) {
        try {
            $resp = Invoke-RestMethod -Uri $HealthUrl -TimeoutSec 3
            if ($resp.status -eq "ok") {
                Write-Host "==> Exit TikTok is healthy! Open: http://localhost:$Port"
                exit 0
            }
        } catch {
            Start-Sleep -Seconds 2
        }
    }

    Write-Warning "Health check did not pass within 60s. Run 'docker compose logs -f' to inspect."
    exit 1
} finally {
    Pop-Location
}
