#![allow(missing_docs, unused_crate_dependencies)]

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use hyperpuzzle::{Puzzle, build_standard_catalog};
use hypuz_core::Catalog;

criterion_group!(benches, bench_random_moves);
criterion_main!(benches);

fn bench_random_moves(c: &mut Criterion) {
    // Construct the puzzle once; this is expensive.
    let catalog = build_standard_catalog(false);

    bench_random_moves_on_puzzle(c, &catalog, "hypercube_ft(3)");
    bench_random_moves_on_puzzle(c, &catalog, "120cell_ft_shallow");
    bench_random_moves_on_puzzle(c, &catalog, "600cell_ft_shallow");
}

fn bench_random_moves_on_puzzle(c: &mut Criterion, catalog: &Catalog, puzzle_id: &str) {
    println!("Building {puzzle_id} ...");
    let puzzle = catalog
        .build_blocking::<Puzzle>(&puzzle_id.parse().unwrap())
        .expect("failed to build 600-cell puzzle")
        .object;
    let benchmark_name = format!("{puzzle_id}/move");
    let mut state = puzzle.new_solved_state();
    let mut rng = hypuz_core::util::rng_from_seed(&benchmark_name);
    c.bench_function(&benchmark_name, |b| {
        b.iter_batched(
            || (puzzle.random_move)(&mut rng).expect("600-cell has no moves"),
            |mv| {
                let new_state = state
                    .do_twist_dyn(&mv)
                    .expect("600-cell move should not fail");
                state = black_box(new_state);
            },
            criterion::BatchSize::SmallInput,
        );
    });
}
