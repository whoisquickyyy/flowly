param(
    [ValidateSet("start", "start-vite", "stop", "status")]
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
$ExePath = Join-Path $Root "src-tauri\target\debug\aura-music.exe"

function Get-DevAppProcesses {
    Get-Process aura-music -ErrorAction SilentlyContinue | Where-Object {
        $_.Path -and ($_.Path -ieq $ExePath)
    }
}

function Test-BinaryFreshness {
    if (-not (Test-Path $ExePath)) {
        return @{ Exists = $false; Stale = $false; BinaryTime = $null; LatestRustTime = $null }
    }
    $binTime = (Get-Item $ExePath).LastWriteTime
    $rustFiles = @()
    $tauriSrc = Join-Path $Root "src-tauri\src"
    $coreSrc = Join-Path $Root "crates\flowly-core\src"
    if (Test-Path $tauriSrc) { $rustFiles += Get-ChildItem -Path $tauriSrc -Recurse -Filter "*.rs" -File -ErrorAction SilentlyContinue }
    if (Test-Path $coreSrc) { $rustFiles += Get-ChildItem -Path $coreSrc -Recurse -Filter "*.rs" -File -ErrorAction SilentlyContinue }
    $latest = $rustFiles | Sort-Object LastWriteTime -Descending | Select-Object -First 1
    $stale = $false
    if ($latest -and ($latest.LastWriteTime -gt $binTime)) {
        $stale = $true
    }
    return @{ Exists = $true; Stale = $stale; BinaryTime = $binTime; LatestRustTime = if ($latest) { $latest.LastWriteTime } else { $null } }
}

function Test-ViteReady {
    try {
        $resp = Invoke-WebRequest -Uri $devUrl -UseBasicParsing -TimeoutSec 2 -ErrorAction Stop
        return ($resp.StatusCode -ge 200 -and $resp.StatusCode -lt 400)
    } catch {
        return $false
    }
}

function Stop-DevEnvironment {
    Get-DevAppProcesses | Stop-Process -Force -ErrorAction SilentlyContinue
    $conns = Get-NetTCPConnection -LocalPort 1420 -State Listen -ErrorAction SilentlyContinue
    if ($conns) {
        $pids = $conns | Select-Object -ExpandProperty OwningProcess -Unique
        foreach ($procId in $pids) {
            if ($procId -gt 0) {
                Stop-Process -Id $procId -Force -ErrorAction SilentlyContinue
            }
        }
    }
    Write-Host "==> Stopped Flowly Desktop dev environment (dev aura-music + port 1420)" -ForegroundColor Yellow
}

if ($Action -eq "stop") {
    Stop-DevEnvironment
    exit 0
}

if ($Action -eq "status") {
    $viteUp = Test-ViteReady
    $devProcs = @(Get-DevAppProcesses)
    $allProcs = @(Get-Process aura-music -ErrorAction SilentlyContinue)
    $fresh = Test-BinaryFreshness
    Write-Host ("Vite (1420): {0}" -f ($(if ($viteUp) { "READY" } else { "DOWN" })))
    if ($fresh.Exists) {
        $freshText = if ($fresh.Stale) { "STALE (Rust sources newer than binary)" } else { "FRESH" }
        Write-Host ("Dev binary:  {0} [{1}] ({2})" -f $ExePath, $freshText, $fresh.BinaryTime)
    } else {
        Write-Host ("Dev binary:  MISSING ({0})" -f $ExePath)
    }
    Write-Host ("Dev app:     {0} running" -f $devProcs.Count)
    foreach ($p in $devProcs) {
        Write-Host ("  - PID {0}, WS={1:N1} MB" -f $p.Id, ($p.WorkingSet64 / 1MB))
    }
    $otherCount = $allProcs.Count - $devProcs.Count
    if ($otherCount -gt 0) {
        Write-Host ("Other aura-music instances (untouched): {0}" -f $otherCount)
    }
    exit 0
}

$wvDev = Join-Path $env:LOCALAPPDATA "com.flowly.music\EBWebView-dev"
if (-not (Test-Path $wvDev)) {
    New-Item -ItemType Directory -Force -Path $wvDev | Out-Null
}
$env:WEBVIEW2_USER_DATA_FOLDER = $wvDev

if (Test-ViteReady) {
    Write-Host "==> Reusing healthy Vite dev server ($devUrl)" -ForegroundColor Green
}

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

if (-not (Test-Path $ExePath)) {
    throw "Dev binary not found at $ExePath. Run cargo build --manifest-path src-tauri/Cargo.toml first."
}
$fresh = Test-BinaryFreshness
if ($fresh.Stale) {
    Write-Warning "Dev binary is older than Rust sources ($($fresh.BinaryTime) < $($fresh.LatestRustTime)). Frontend-only changes do not need a Rust rebuild; run cargo build if Rust changed."
}

Get-DevAppProcesses | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 250

Write-Host "==> Launching Flowly Desktop (dev)" -ForegroundColor Cyan
Write-Host "    WebView2 dev profile : $wvDev"
Write-Host "    Vite dev URL         : $devUrl"
Write-Host "    Vite logs            : $viteOut"
Start-Process -FilePath $ExePath `
    -WorkingDirectory $Root `
    -RedirectStandardOutput $appOut `
    -RedirectStandardError $appErr | Out-Null
