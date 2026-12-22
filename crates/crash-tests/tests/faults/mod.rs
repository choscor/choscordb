use crate::seeds::{SEED_VARIABLE, seeds};
use choscordb_crash_tests::random::Random;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const WORKER_LIMIT_SECONDS: &str = "60";
const TIMED_OUT: i32 = 124;
const MAX_POINTS_FOR_EACH_CALL: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Stop,
    Fail,
}

#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub seed: u64,
    pub fault: Fault,
    pub call: &'static str,
    pub number: usize,
}

pub struct Run {
    pub root: PathBuf,
    pub answers: PathBuf,
    pub output: Output,
    _folder: tempfile::TempDir,
}

fn worker(
    scenario: &str,
    seed: u64,
    strace: &[String],
    prepare: impl FnOnce(&Path),
) -> (Run, String) {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("data");
    let answers = folder.path().join("answers");
    let log = folder.path().join("calls");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&answers).unwrap();
    prepare(&root);
    let output = Command::new("timeout")
        .args(["--kill-after=5", WORKER_LIMIT_SECONDS, "strace"])
        .args(["-f", "-qq", "-o"])
        .arg(&log)
        .args(strace)
        .arg(env!("CARGO_BIN_EXE_crash_worker"))
        .arg(scenario)
        .args([&root, &answers])
        .arg(seed.to_string())
        .output()
        .unwrap();
    assert_ne!(
        output.status.code(),
        Some(TIMED_OUT),
        "{scenario} with seed {seed} did not end: {strace:?}"
    );
    let calls = std::fs::read_to_string(log).unwrap();
    let run = Run {
        root,
        answers,
        output,
        _folder: folder,
    };
    (run, calls)
}

pub fn points(
    scenario: &str,
    fault: Fault,
    calls: &[&'static str],
    prepare: impl Fn(&Path, u64),
) -> Vec<Point> {
    let mut points = Vec::new();
    let trace = ["-e".to_owned(), format!("trace={}", calls.join(","))];
    for seed in seeds() {
        let (run, log) = worker(scenario, seed, &trace, |root| prepare(root, seed));
        assert!(run.output.status.success(), "{:?}", run.output);
        for call in calls {
            let mut counts = HashMap::new();
            for line in log.lines() {
                if let Some((thread, rest)) = line.split_once(' ')
                    && rest.trim_start().starts_with(&format!("{call}("))
                {
                    *counts.entry(thread).or_insert(0) += 1;
                }
            }
            let mut numbers: Vec<usize> = (1..=counts.into_values().max().unwrap_or(0)).collect();
            let mut random = Random::new(seed);
            while numbers.len() > MAX_POINTS_FOR_EACH_CALL {
                numbers.swap_remove(random.below(numbers.len()));
            }
            points.extend(numbers.into_iter().map(|number| Point {
                seed,
                fault,
                call,
                number,
            }));
        }
    }
    points
}

pub fn run(scenario: &str, point: Point, prepare: impl Fn(&Path, u64)) -> Run {
    let action = match point.fault {
        Fault::Stop => format!("signal=SIGKILL:when={}", point.number),
        Fault::Fail => format!("error=ENOSPC:when={}", point.number),
    };
    let inject = [
        "-e".to_owned(),
        format!("trace={}", point.call),
        "-e".to_owned(),
        format!("inject={}:{action}", point.call),
    ];
    worker(scenario, point.seed, &inject, |root| {
        prepare(root, point.seed)
    })
    .0
}

pub fn check(points: &[Point], check: impl Fn(Point) -> Result<(), String> + Sync) {
    assert!(!points.is_empty(), "no write was found");
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(2, usize::from);
    let failures: Vec<String> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut failures = Vec::new();
                    while let Some(point) = points.get(next.fetch_add(1, Ordering::Relaxed)) {
                        if let Err(error) = check(*point) {
                            failures.push(format!("{point:?}: {error}"));
                        }
                    }
                    failures
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap())
            .collect()
    });
    println!("{} points, {} failures", points.len(), failures.len());
    assert!(
        failures.is_empty(),
        "{} of {} points failed. Set {SEED_VARIABLE} to repeat one seed.\n{}",
        failures.len(),
        points.len(),
        failures.join("\n")
    );
}
