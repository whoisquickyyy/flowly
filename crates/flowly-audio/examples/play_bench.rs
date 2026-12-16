use std::path::PathBuf;
use std::time::{Duration, Instant};

use flowly_audio::{EngineState, NativeAudioEngine};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: play_bench <path-to-mp3-or-flac> [play_secs]");
        std::process::exit(2);
    }
    let path = PathBuf::from(&args[1]);
    let play_secs: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(4);

    let mut engine = NativeAudioEngine::new();
    let devices = engine.list_devices().unwrap_or_default();
    println!("Output devices ({}):", devices.len());
    for d in &devices {
        println!("  {} {}", if d.is_default { "*" } else { "-" }, d.name);
    }

    let info = engine
        .play_file(&path)
        .unwrap_or_else(|e| panic!("Failed to play {}: {e}", path.display()));
    println!(
        "Playing: {} (src {} Hz, {} ch, {:.2}s)",
        path.display(),
        info.sample_rate,
        info.channels,
        info.duration_sec
    );

    let t0 = Instant::now();
    let half = (play_secs / 2).max(1);
    std::thread::sleep(Duration::from_secs(half));

    let mid = engine.snapshot();
    println!(
        "Mid snapshot: state={:?} pos={:.3}s sr={} callbacks={} underruns={}",
        mid.state, mid.position_sec, mid.sample_rate, mid.callback_count, mid.underrun_count
    );

    // Verify pause -> resume -> seek
    engine.pause();
    std::thread::sleep(Duration::from_millis(120));
    let paused = engine.snapshot();
    assert_eq!(paused.state, EngineState::Paused);

    engine.resume();
    if info.duration_sec > 12.0 {
        engine.seek(10.0).expect("seek failed");
    }
    std::thread::sleep(Duration::from_secs(play_secs.saturating_sub(half).max(1)));

    let end = engine.snapshot();
    let wall = t0.elapsed().as_secs_f64();
    println!(
        "End snapshot ({:.2}s wall): state={:?} pos={:.3}s sr={} callbacks={} underruns={} gen={}",
        wall,
        end.state,
        end.position_sec,
        end.sample_rate,
        end.callback_count,
        end.underrun_count,
        end.generation
    );
    engine.stop();
}
