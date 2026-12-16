param(
    [string]$AppDataDir = (Join-Path $env:APPDATA "com.flowly.music")
)

$ErrorActionPreference = "Stop"

$autoDir = Join-Path $AppDataDir "diagnostics\automix"
$queueDir = Join-Path $AppDataDir "diagnostics\queue"
$indexFile = Join-Path $AppDataDir "music_index_v1.json"

$autoJson = Get-ChildItem $autoDir -Filter "*.json" -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending | Select-Object -First 1
$queueJson = Get-ChildItem $queueDir -Filter "*.json" -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending | Select-Object -First 1

Write-Host "=== Flowly Diagnostics Summary ===" -ForegroundColor Cyan

if ($autoJson) {
    $a = (Get-Content $autoJson.FullName -Raw | ConvertFrom-Json).summary
    $strats = ($a.strategyCounts.PSObject.Properties | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ", "
    $dsps = ($a.dspPresetCounts.PSObject.Properties | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ", "
    Write-Host "AutoMix ($($autoJson.Name)): completed=$($a.completedTransitions) cancelled=$($a.cancelledTransitions) plannerCalls=$($a.plannerCalls) dedup=$($a.dedupHits) preloadDone=$($a.preloadDoneCount) avgErrMs=$($a.avgTimingErrorMs)"
    if ($strats) { Write-Host "  Strategies: $strats | DSP: $dsps" }
} else {
    Write-Host "AutoMix: no session JSON found"
}

if ($queueJson) {
    $q = (Get-Content $queueJson.FullName -Raw | ConvertFrom-Json).summary
    Write-Host "Queue   ($($queueJson.Name)): played=$($q.totalPlayed) unique=$($q.uniqueTracks) coverage=$($q.musicIndexCoveragePct)% modeChanges=$($q.modeChangesCount)"
    Write-Host "AnalysisV2: req=$($q.analysisRequestedCount) pending=$($q.analysisPendingCount) done=$($q.analysisCompletedCount) fail=$($q.analysisFailedCount) cacheHits=$($q.analysisCacheHits) lastErr=$($q.analysisLastFailureReason)"
} else {
    Write-Host "Queue/AnalysisV2: no session JSON found"
}

if (Test-Path $indexFile) {
    $idx = Get-Content $indexFile -Raw | ConvertFrom-Json
    $cnt = ($idx.PSObject.Properties | Measure-Object).Count
    Write-Host "MusicIndex: $cnt track(s)"
}

$procs = Get-Process aura-music -ErrorAction SilentlyContinue
if ($procs) {
    foreach ($p in $procs) {
        $ramMb = [math]::Round($p.WorkingSet64 / 1MB, 1)
        $cpu = if ($null -ne $p.CPU) { [math]::Round($p.CPU, 1) } else { 0 }
        Write-Host "Process PID=$($p.Id): RAM=${ramMb}MB CPU=${cpu}s Path=$($p.Path)"
    }
}
