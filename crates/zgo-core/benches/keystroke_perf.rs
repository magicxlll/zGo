use std::time::Instant;

use criterion::{black_box, criterion_group, criterion_main, Criterion, Throughput};
use zgo_core::{InputEvent, InputSession, LogicalKey};

fn replay_word(session: &mut InputSession, word: &str) {
    session.reset();
    for ch in word.chars() {
        let ev = match ch {
            ' ' => InputEvent::from_key(LogicalKey::Space, false),
            other => InputEvent::from_char(other),
        };
        black_box(session.handle(&ev));
    }
}

fn bench_keystroke_perf(c: &mut Criterion) {
    let mut session = InputSession::default();
    let word = "truowngf ";
    let key_count = word.chars().count() as u64;

    let mut group = c.benchmark_group("keystroke_hot_path");
    group.throughput(Throughput::Elements(key_count));
    group.bench_function("telex_word_truowngf_space", |b| {
        b.iter(|| replay_word(&mut session, black_box(word)))
    });

    let peek_ev = InputEvent::from_char('f');
    group.throughput(Throughput::Elements(1));
    group.bench_function("session_peek_dry_run", |b| {
        session.reset();
        for ch in "truowng".chars() {
            session.handle(&InputEvent::from_char(ch));
        }
        b.iter(|| black_box(session.peek(black_box(&peek_ev))))
    });
    group.finish();

    // Exact XKey KeystrokePerfTests.swift parity check: 20,000 iterations of "truowngf "
    let start = Instant::now();
    for _ in 0..20_000 {
        replay_word(&mut session, black_box(word));
    }
    let elapsed = start.elapsed();
    let per_key_us = (elapsed.as_secs_f64() * 1_000_000.0) / (20_000.0 * key_count as f64);
    println!(
        "\nKEYSTROKE_PERF 20000x9_keys: total={:.3}ms, per_keystroke={:.3} us/keystroke",
        elapsed.as_secs_f64() * 1000.0,
        per_key_us
    );
    assert!(
        per_key_us < 1.5,
        "keystroke latency {per_key_us:.3} us exceeded 1.5 us budget"
    );
}

criterion_group!(benches, bench_keystroke_perf);
criterion_main!(benches);
