//! A stopping watch on the vocabulary a frame calls.
//!
//! No harness and no dependency: `cargo bench -p vn-core` prints one line per function,
//! which is enough to notice a regression in the class-F modules and too little to
//! pretend to be a benchmark suite. The numbers are wall time on the machine that runs it,
//! not a promise about another one.

use std::hint::black_box;
use std::time::Instant;

/// Run `call` `iterations` times and print the mean cost.
fn bench(name: &str, iterations: u32, mut call: impl FnMut()) {
    // A short warm-up so the first measurement is not the allocator's first page.
    for _ in 0..iterations.min(1_000) {
        call();
    }
    let start = Instant::now();
    for _ in 0..iterations {
        call();
    }
    let nanos = start.elapsed().as_nanos() as f64 / f64::from(iterations);
    println!("{name:<36} {nanos:>8.1} ns/call");
}

fn main() {
    let sentence = "Uma frase normal, com acentos: ação, coração e pão.";
    bench("text::elide (already fits)", 200_000, || {
        black_box(vn_core::text::elide(black_box(sentence), 200));
    });
    bench("text::elide (cuts)", 200_000, || {
        black_box(vn_core::text::elide(black_box(sentence), 16));
    });

    let query = vn_core::search::Query::new("acao");
    bench("search::find (accent-insensitive)", 200_000, || {
        black_box(vn_core::search::find(black_box(sentence), &query));
    });

    let mut window: vn_core::window::Window<f64> = vn_core::window::Window::new(64);
    let mut value = 0.0_f64;
    bench("window::Window::push (full)", 200_000, || {
        value += 1.0;
        black_box(window.push(black_box(value)));
    });
}
