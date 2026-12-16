#!/usr/bin/env zsh
set -euo pipefail

# Compact diagnostic summary for Flowly iOS exported reports & SSD status (macOS, zero extra deps)
REPORT_PATH="${1:-}"

echo "=== Flowly iOS Diagnostics Summary ==="
df -h / | awk 'NR==2 {printf "Disk (/): avail=%s used=%s (%s)\n", $4, $3, $5}'

if [[ -z "$REPORT_PATH" ]]; then
  REPORT_PATH=$(ls -t "$HOME/Downloads"/flowly_*report*.json "$HOME/Downloads"/flowly_wave_session.json 2>/dev/null | head -n 1 || true)
fi

if [[ -n "$REPORT_PATH" && -f "$REPORT_PATH" ]]; then
  python3 - "$REPORT_PATH" <<'PY'
import json, sys, os
p = sys.argv[1]
print(f"File: {os.path.basename(p)} ({os.path.getsize(p)} bytes)")
with open(p, "r", encoding="utf-8") as f:
    d = json.load(f)

schema = d.get("schema", "")
if "wave_session_recorder" in schema:
    s = d.get("summary", {})
    print(f"WaveRecorder: events={s.get('event_count')} drop={s.get('dropped_events_count')} tracks={s.get('unique_tracks_count')} artists={s.get('unique_artists_count')} batches={s.get('batches_count')}")
    print(f"  /plays ok={s.get('plays_ok')} fail={s.get('plays_fail')} | /feedback ok={s.get('feedback_ok')} fail={s.get('feedback_fail')}")
else:
    am = d.get("autoMixExecutionDiagnostics") or d.get("autoMix") or {}
    wd = d.get("waveDiagnostics") or {}
    sq = d.get("smartQueueDiagnostics") or {}
    if am:
        print(f"AutoMix: planned={am.get('plannedStrategy')} exec={am.get('executedStrategy')} state={am.get('transitionState')} done={am.get('completedTransitions')} cancel={am.get('cancelledTransitions')}")
    if wd:
        print(f"Wave: sid={wd.get('sessionPrefix')} plays={wd.get('playsSentCount')}/{wd.get('playsFailedCount')} fb={wd.get('feedbackSentCount')}/{wd.get('feedbackFailedCount')} starv={wd.get('queueStarvationCount')}")
    if sq:
        print(f"SmartQueue: mode={sq.get('mode')} cand={sq.get('candidateCount')} analyzed={sq.get('analyzedCandidateCount')} hits={sq.get('cacheHits')}")
PY
else
  echo "No diagnostic JSON found in ~/Downloads (pass path as arg 1)."
fi
