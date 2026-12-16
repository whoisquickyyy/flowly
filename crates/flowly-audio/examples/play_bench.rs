use std::path::PathBuf;
use std::time::{Duration, Instant};

use flowly_audio::{DeckId, EngineState, NativeAudioEngine};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: play_bench <track-a> [track-b]");
        std::process::exit(2);
    }
    let path_a = PathBuf::from(&args[1]);
    let path_b = args.get(2).map(PathBuf::from);

    let mut engine = NativeAudioEngine::new();
    let devices = engine.list_devices().unwrap_or_default();
    println!("Output devices ({}):", devices.len());
    for d in &devices {
        println!(
            "  {} {} ({} Hz)",
            if d.is_default { "*" } else { "-" },
            d.name,
            d.default_sample_rate
        );
    }

    let info_a = engine
        .load_deck_file(DeckId::A, &path_a, true)
        .unwrap_or_else(|e| panic!("Failed to play {}: {e}", path_a.display()));
    println!(
        "Deck A playing: {} (src {} Hz, {} ch, {:.2}s)",
        path_a.display(),
        info_a.sample_rate,
        info_a.channels,
        info_a.duration_sec
    );

    let t0 = Instant::now();
    std::thread::sleep(Duration::from_millis(900));

    engine.pause_deck(DeckId::A);
    std::thread::sleep(Duration::from_millis(120));
    assert_eq!(engine.snapshot().state, EngineState::Paused);
    engine.resume_deck(DeckId::A);

    if info_a.duration_sec > 12.0 {
        engine.seek_deck(DeckId::A, 10.0).expect("seek A failed");
    }
    std::thread::sleep(Duration::from_millis(600));
    let after_seek = engine.snapshot();
    println!(
        "After seek: deck={:?} pos={:.3}s underruns={} callbacks={} gen={}",
        after_seek.active_deck,
        after_seek.position_sec,
        after_seek.underrun_count,
        after_seek.callback_count,
        after_seek.generation
    );

    if let Some(pb) = path_b {
        let info_b = engine
            .load_deck_file(DeckId::B, &pb, false)
            .unwrap_or_else(|e| panic!("Failed to preload {}: {e}", pb.display()));
        println!(
            "Deck B preloaded: {} (src {} Hz, {} ch, {:.2}s, ready={})",
            pb.display(),
            info_b.sample_rate,
            info_b.channels,
            info_b.duration_sec,
            engine.is_deck_ready(DeckId::B)
        );
        assert!(engine.is_deck_ready(DeckId::B));

        let planned = engine
            .schedule_fx_transition(
                DeckId::A,
                DeckId::B,
                0.15,
                1.2,
                flowly_audio::LegacyFxPreset::BassSwap,
                flowly_audio::FxVolumeCurve::EqualPower,
            )
            .expect("schedule_fx_transition failed");
        std::thread::sleep(Duration::from_millis(1800));
        let post_xf = engine.snapshot();
        println!(
            "Post crossfade (planned_frame={}): active={:?} posA={:.3}s posB={:.3}s timing_err={:.3}ms underruns={} callbacks={}",
            planned,
            post_xf.active_deck,
            post_xf.deck_a.position_sec,
            post_xf.deck_b.position_sec,
            post_xf.transition_timing_error_ms,
            post_xf.underrun_count,
            post_xf.callback_count
        );
    }

    let wall = t0.elapsed().as_secs_f64();
    let end = engine.snapshot();
    println!(
        "Done ({:.2}s wall): active={:?} sr={} underruns={} callbacks={}",
        wall, end.active_deck, end.sample_rate, end.underrun_count, end.callback_count
    );
    engine.stop();
}
