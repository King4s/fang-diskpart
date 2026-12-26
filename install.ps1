# FANG-DISKPART Windows installer (curl / PowerShell one-liner)
# Usage:
#   curl.exe -fsSL https://raw.githubusercontent.com/King4s/fang-diskpart/main/install.ps1 | powershell -NoProfile -ExecutionPolicy Bypass -
#   irm https://raw.githubusercontent.com/King4s/fang-diskpart/main/install.ps1 | iex
param(
    [string]$Version = "latest",
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "Programs\fang-diskpart"),
    [string]$Repo = "King4s/fang-diskpart",
    [switch]$NoPath,
    [switch]$NoShortcut,
    [switch]$Uninstall
)

$ErrorActionPreference = "Stop"
$ArchiveName = "fang-diskpart-windows-x64.zip"
$ChecksumName = "$ArchiveName.sha256"
$StartMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
$ShortcutPath = Join-Path $StartMenuDir "FANG-DISKPART.lnk"

function Remove-FromUserPath([string]$Dir) {
    $current = [Environment]::GetEnvironmentVariable("Path", "User")
    if ([string]::IsNullOrWhiteSpace($current)) { return }
    $parts = $current.Split(';', [System.StringSplitOptions]::RemoveEmptyEntries) |
        Where-Object { $_.TrimEnd('\') -ine $Dir.TrimEnd('\') }
    [Environment]::SetEnvironmentVariable("Path", ($parts -join ';'), "User")
}

if ($Uninstall) {
    Write-Host "Afinstallerer FANG-DISKPART fra $InstallDir..." -ForegroundColor Yellow
    if (Test-Path $ShortcutPath) { Remove-Item -Force $ShortcutPath }
    Remove-FromUserPath $InstallDir
    if (Test-Path $InstallDir) { Remove-Item -Recurse -Force $InstallDir }
    Write-Host "FANG-DISKPART er afinstalleret." -ForegroundColor Green
    exit 0
}

Write-Host "Installerer FANG-DISKPART ($Version) fra $Repo..." -ForegroundColor Cyan
if ($Version -eq "latest") {
    $apiUrl = "https://api.github.com/repos/$Repo/releases/latest"
    $release = Invoke-RestMethod -Uri $apiUrl -Headers @{ "User-Agent" = "fang-diskpart-installer" }
    $tag = $release.tag_name
} else {
    $tag = $Version
}

if ([string]::IsNullOrWhiteSpace($tag)) {
    throw "Kunne ikke finde en gyldig release-tag for $Repo."
}

$baseUrl = "https://github.com/$Repo/releases/download/$tag"
$tmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("fang-diskpart-install-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null

try {
    $zipPath = Join-Path $tmpDir $ArchiveName
    $shaPath = Join-Path $tmpDir $ChecksumName
    Write-Host "Downloader $baseUrl/$ArchiveName..."
    Invoke-WebRequest -Uri "$baseUrl/$ArchiveName" -OutFile $zipPath -UseBasicParsing
    Invoke-WebRequest -Uri "$baseUrl/$ChecksumName" -OutFile $shaPath -UseBasicParsing

    $expectedLine = (Get-Content -Raw $shaPath).Trim()
    $expectedHash = ($expectedLine -split '\s+')[0].ToLowerInvariant()
    $actualHash = (Get-FileHash -Algorithm SHA256 -Path $zipPath).Hash.ToLowerInvariant()
    if ($expectedHash -ne $actualHash) {
        throw "SHA-256 mismatch! Forventet $expectedHash, men fik $actualHash."
    }
    Write-Host "SHA-256 verificeret: $actualHash" -ForegroundColor Green

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    Expand-Archive -Path $zipPath -DestinationPath $InstallDir -Force
} finally {
    if (Test-Path $tmpDir) { Remove-Item -Recurse -Force $tmpDir }
}

if (-not $NoPath) {
    $current = [Environment]::GetEnvironmentVariable("Path", "User")
    $existing = if ([string]::IsNullOrWhiteSpace($current)) { @() } else {
        $current.Split(';', [System.StringSplitOptions]::RemoveEmptyEntries)
    }
    $alreadyPresent = $existing | Where-Object { $_.TrimEnd('\') -ieq $InstallDir.TrimEnd('\') }
    if (-not $alreadyPresent) {
        $updated = (($existing + $InstallDir) -join ';')
        [Environment]::SetEnvironmentVariable("Path", $updated, "User")
        Write-Host "Tilføjede $InstallDir til bruger-PATH." -ForegroundColor Green
    }
}

if (-not $NoShortcut) {
    $exePath = Join-Path $InstallDir "fang-diskpart.exe"
    if (Test-Path $exePath) {
        $ws = New-Object -ComObject WScript.Shell
        $sc = $ws.CreateShortcut($ShortcutPath)
        $sc.TargetPath = $exePath
        $sc.WorkingDirectory = $InstallDir
        $sc.Description = "FANG-DISKPART — Formelt verificeret diskmanager"
        $sc.Save()
        Write-Host "Oprettede Startmenu-genvej: $ShortcutPath" -ForegroundColor Green
    }
}

Write-Host "Færdig! Start programmet med: fang-diskpart" -ForegroundColor Green
