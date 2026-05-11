use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion};

static JSON: &str = include_str!("../testfiles/twitter.json");

// Paths used in benchmarks
const PATHS: &[&str] = &[
    "statuses.0.id",
    "statuses.0.user.name",
    "statuses.0.text",
    "statuses.0.retweet_count",
    "statuses.0.metadata.result_type",
];

fn bench_get_sequential(c: &mut Criterion) {
    let mut group = c.benchmark_group("get_sequential");

    for n in [1usize, 2, 3, 5] {
        let paths = &PATHS[..n];
        group.bench_with_input(BenchmarkId::new("get", n), &n, |b, _| {
            b.iter(|| {
                for p in paths {
                    black_box(gjson::get(black_box(JSON), black_box(p)));
                }
            })
        });
        group.bench_with_input(BenchmarkId::new("get_many", n), &n, |b, _| {
            b.iter(|| {
                black_box(gjson::get_many(black_box(JSON), black_box(paths)));
            })
        });
    }
    group.finish();
}

fn bench_single(c: &mut Criterion) {
    let mut group = c.benchmark_group("single_path");

    let path = "statuses.0.user.name";
    group.bench_function("get", |b| {
        b.iter(|| black_box(gjson::get(black_box(JSON), black_box(path))))
    });
    group.bench_function("get_many/1", |b| {
        b.iter(|| black_box(gjson::get_many(black_box(JSON), black_box(&[path]))))
    });
    group.finish();
}

criterion_group!(benches, bench_single, bench_get_sequential);
criterion_main!(benches);
