$ErrorActionPreference = "Stop"

$Root = Resolve-Path (Join-Path $PSScriptRoot "..")
Push-Location $Root
try {
    $wvDev = Join-Path $env:LOCALAPPDATA "com.flowly.music\EBWebView-dev"
    if (-not (Test-Path $wvDev)) {
        New-Item -ItemType Directory -Force -Path $wvDev | Out-Null
    }
    $env:WEBVIEW2_USER_DATA_FOLDER = $wvDev

    Write-Host "==> Starting Flowly Desktop (dev)" -ForegroundColor Cyan
    Write-Host "    WebView2 dev profile : $wvDev"
    Write-Host "    App data (auth/prefs): $(Join-Path $env:APPDATA 'com.flowly.music')"

    npm run tauri dev
}
finally {
    Pop-Location
}
