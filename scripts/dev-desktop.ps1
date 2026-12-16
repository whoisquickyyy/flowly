param(
    [ValidateSet("start", "start-vite", "stop")]
    [string]$Action = "start"
)

$ErrorActionPreference = "Stop"

$Root = Resolve-Path (Join-Path $PSScriptRoot "..")
$LogsDir = Join-Path $Root "logs"
if (-not (Test-Path $LogsDir)) {
    New-Item -ItemType Directory -Force -Path $LogsDir | Out-Null
}

$viteOut = Join-Path $LogsDir "vite-dev.out.log"
$viteErr = Join-Path $LogsDir "vite-dev.err.log"
$devUrl = "http://localhost:1420/"
$appOut = Join-Path $LogsDir "desktop-dev.out.log"
$appErr = Join-Path $LogsDir "desktop-dev.err.log"

function Test-ViteReady {
    try {
        $resp = Invoke-WebRequest -Uri $devUrl -UseBasicParsing -TimeoutSec 2 -ErrorAction Stop
        return ($resp.StatusCode -ge 200 -and $resp.StatusCode -lt 400)
    } catch {
        return $false
    }
}

function Stop-DevEnvironment {
    Get-Process aura-music -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    $conns = Get-NetTCPConnection -LocalPort 1420 -State Listen -ErrorAction SilentlyContinue
    if ($conns) {
        $pids = $conns | Select-Object -ExpandProperty OwningProcess -Unique
        foreach ($procId in $pids) {
            if ($procId -gt 0) {
                Stop-Process -Id $procId -Force -ErrorAction SilentlyContinue
            }
        }
    }
    Write-Host "==> Stopped Flowly Desktop dev environment (aura-music + port 1420)" -ForegroundColor Yellow
}

if ($Action -eq "stop") {
    Stop-DevEnvironment
    exit 0
}

$wvDev = Join-Path $env:LOCALAPPDATA "com.flowly.music\EBWebView-dev"
if (-not (Test-Path $wvDev)) {
    New-Item -ItemType Directory -Force -Path $wvDev | Out-Null
}
$env:WEBVIEW2_USER_DATA_FOLDER = $wvDev

if (-not (Test-ViteReady)) {
    # Clean any stale listener on 1420 that is not serving HTTP 200
    $stale = Get-NetTCPConnection -LocalPort 1420 -State Listen -ErrorAction SilentlyContinue
    if ($stale) {
        $stale | Select-Object -ExpandProperty OwningProcess -Unique | ForEach-Object {
            if ($_ -gt 0) { Stop-Process -Id $_ -Force -ErrorAction SilentlyContinue }
        }
        Start-Sleep -Milliseconds 300
    }

    Write-Host "==> Starting independent Vite dev server ($devUrl)..." -ForegroundColor Cyan
    Start-Process -FilePath "cmd.exe" `
        -ArgumentList "/c", "npm run dev" `
        -WorkingDirectory $Root `
        -WindowStyle Hidden `
        -RedirectStandardOutput $viteOut `
        -RedirectStandardError $viteErr | Out-Null

    $ready = $false
    for ($i = 0; $i -lt 40; $i++) {
        Start-Sleep -Milliseconds 300
        if (Test-ViteReady) {
            $ready = $true
            break
        }
    }
    if (-not $ready) {
        throw "Vite dev server did not respond on $devUrl. Check $viteErr"
    }
}

if ($Action -eq "start-vite") {
    Write-Host "==> Vite dev server ready at $devUrl (logs: $viteOut)" -ForegroundColor Green
    exit 0
}

$ExePath = Join-Path $Root "src-tauri\target\debug\aura-music.exe"
if (-not (Test-Path $ExePath)) {
    throw "Dev binary not found at $ExePath. Run cargo build --manifest-path src-tauri/Cargo.toml first."
}

Get-Process aura-music -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 250

Write-Host "==> Launching Flowly Desktop (dev)" -ForegroundColor Cyan
Write-Host "    WebView2 dev profile : $wvDev"
Write-Host "    Vite dev URL         : $devUrl"
Write-Host "    Vite logs            : $viteOut"
Start-Process -FilePath $ExePath `
    -WorkingDirectory $Root `
    -RedirectStandardOutput $appOut `
    -RedirectStandardError $appErr | Out-Null
