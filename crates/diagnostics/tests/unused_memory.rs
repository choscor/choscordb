#![cfg(all(target_os = "linux", target_env = "gnu"))]

fn resident_kib() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .and_then(|value| value.split_whitespace().next())
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn freed_blocks_between_used_blocks_go_back_to_the_system() {
    let mut blocks: Vec<Vec<u8>> = (0..4096).map(|_| vec![1; 16 * 1024]).collect();
    let mut kept = 0;
    blocks.retain(|_| {
        kept += 1;
        kept % 64 == 0
    });
    let before = resident_kib();
    choscordb_diagnostics::return_unused_memory();
    let after = resident_kib();
    assert!(
        after + 32 * 1024 < before,
        "resident memory went from {before} KiB to {after} KiB"
    );
    assert!(blocks.iter().flatten().all(|byte| *byte == 1));
}
