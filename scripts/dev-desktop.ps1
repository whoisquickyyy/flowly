$ErrorActionPreference = "Stop"

$Root = Resolve-Path (Join-Path $PSScriptRoot "..")
$LogsDir = Join-Path $Root "logs"
if (-not (Test-Path $LogsDir)) {
    New-Item -ItemType Directory -Force -Path $LogsDir | Out-Null
}

$wvDev = Join-Path $env:LOCALAPPDATA "com.flowly.music\EBWebView-dev"
if (-not (Test-Path $wvDev)) {
    New-Item -ItemType Directory -Force -Path $wvDev | Out-Null
}
$env:WEBVIEW2_USER_DATA_FOLDER = $wvDev

$viteOut = Join-Path $LogsDir "vite-dev.out.log"
$viteErr = Join-Path $LogsDir "vite-dev.err.log"

$portListening = $false
try {
    $conn = Get-NetTCPConnection -LocalPort 1420 -State Listen -ErrorAction SilentlyContinue
    if ($conn) { $portListening = $true }
} catch {}

if (-not $portListening) {
    Write-Host "==> Starting independent Vite dev server (port 1420)..." -ForegroundColor Cyan
    Start-Process -FilePath "cmd.exe" `
        -ArgumentList "/c", "npm run dev" `
        -WorkingDirectory $Root `
        -WindowStyle Hidden `
        -RedirectStandardOutput $viteOut `
        -RedirectStandardError $viteErr | Out-Null

    for ($i = 0; $i -lt 30; $i++) {
        Start-Sleep -Milliseconds 300
        try {
            $c = Get-NetTCPConnection -LocalPort 1420 -State Listen -ErrorAction SilentlyContinue
            if ($c) { break }
        } catch {}
    }
}

$ExePath = Join-Path $Root "src-tauri\target\debug\aura-music.exe"
if (-not (Test-Path $ExePath)) {
    throw "Dev binary not found at $ExePath. Run cargo build --manifest-path src-tauri/Cargo.toml first."
}

Write-Host "==> Launching Flowly Desktop (dev) independently..." -ForegroundColor Cyan
Write-Host "    WebView2 dev profile : $wvDev"
Write-Host "    Vite logs            : $viteOut"
Start-Process -FilePath $ExePath -WorkingDirectory $Root | Out-Null
