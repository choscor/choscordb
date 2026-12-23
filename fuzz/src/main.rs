#![no_main]
#![feature(alloc_error_hook)]

mod mutate;

use choscordb_fuzz_targets::server::SERVERS;
use choscordb_fuzz_targets::{TARGETS, Target, check, find};
use libfuzzer_sys::{fuzz_mutator, fuzz_target, fuzzer_mutate};
use std::sync::LazyLock;

static TARGET: LazyLock<&'static Target> = LazyLock::new(|| {
    std::alloc::set_alloc_error_hook(|layout| {
        panic!("an allocation of {} bytes failed", layout.size());
    });
    let name = std::env::var("CHOSCORDB_FUZZ_TARGET").unwrap_or_default();
    find(&name).unwrap_or_else(|| {
        let names: Vec<_> = TARGETS.iter().map(|target| target.name).collect();
        panic!("CHOSCORDB_FUZZ_TARGET must be one of {}", names.join(", "));
    })
});

fuzz_target!(|data: &[u8]| {
    if let Err(panic) = check(&TARGET, data) {
        panic!("{panic}");
    }
});

fuzz_mutator!(|data: &mut [u8], size: usize, max_size: usize, seed: u32| {
    SERVERS
        .iter()
        .find(|server| server.target == TARGET.name)
        .and_then(|server| mutate::conversation(server.protocol, data, size, max_size, seed))
        .unwrap_or_else(|| fuzzer_mutate(data, size, max_size))
});
