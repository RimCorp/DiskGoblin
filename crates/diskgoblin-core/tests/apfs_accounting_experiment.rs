#![cfg(target_os = "macos")]
//! Opt-in diagnostic experiment for `DG-020`: APFS allocated versus reclaimable
//! storage semantics.
//!
//! This target is gated twice so normal CI never depends on APFS:
//!
//! 1. `#![cfg(target_os = "macos")]` — on Linux the file compiles to an empty
//!    crate with no test cases.
//! 2. `#[ignore]` — `cargo test --workspace --all-targets` builds the target but
//!    reports `0 passed; 0 failed; 1 ignored`.
//!
//! Run it manually on a macOS APFS host:
//!
//! ```text
//! cargo test -p diskgoblin-core --test apfs_accounting_experiment -- --ignored --nocapture
//! ```
//!
//! Every fixture lives inside a `tempfile::TempDir` on the host's APFS data
//! volume. The experiment creates, measures and deletes only its own synthetic
//! files. It never reads, mutates, deletes or snapshots user data, and it never
//! touches APFS snapshots. Volume-level readings come from the non-privileged
//! `df -k` and `sync` commands; no privileged tool, raw device access, `unsafe`
//! block or extra crate dependency is used.
//!
//! All cases run inside ONE test function on purpose: libtest executes test
//! functions concurrently by default, and concurrent fixtures on the same APFS
//! volume make every volume-level reading meaningless (each writer's bytes show
//! up in every other case's delta). Serialising the cases is what makes the
//! deltas attributable.
//!
//! Numbers printed here are host- and moment-specific. The published study
//! (`docs/experiments/apfs-reclaimable-storage-study.md`) records one full run
//! together with its exact environment and commands.

use diskgoblin_core::{platform::extract_metadata, scan_directory, ScanOptions, SizeMetric};
use std::{
    fs::{self, File},
    io::{self, Seek, SeekFrom, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
    thread::sleep,
    time::Duration,
};
use tempfile::TempDir;

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;
/// Same threshold expressed in the signed space used by volume deltas.
const MIB_I64: i64 = MIB as i64;
/// Tolerated peak-to-peak wobble while deciding a volume reading has settled.
const SETTLE_TOLERANCE_BYTES: u64 = 256 * KIB;

/// Bytes available on the volume backing `path`, as reported by `df -k`.
fn volume_available_bytes(path: &Path) -> u64 {
    let output = Command::new("df")
        .arg("-k")
        .arg(path)
        .output()
        .expect("df must be runnable");
    assert!(
        output.status.success(),
        "df failed for {}: {}",
        path.display(),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let data_line = stdout
        .lines()
        .nth(1)
        .unwrap_or_else(|| panic!("df produced no data row: {stdout}"));
    let available_kib = data_line
        .split_whitespace()
        .nth(3)
        .unwrap_or_else(|| panic!("df row has no available column: {data_line}"))
        .parse::<u64>()
        .unwrap_or_else(|_| panic!("df available column is not numeric: {data_line}"));
    available_kib * KIB
}

fn flush_filesystem() {
    let status = Command::new("sync")
        .status()
        .expect("sync must be runnable");
    assert!(status.success(), "sync failed");
}

/// Poll `df` until three consecutive readings agree within a small tolerance.
///
/// APFS commits space accounting asynchronously and the live system keeps
/// writing, so a single sample is not a measurement. A tolerance (rather than
/// exact equality) is required because idle drift on a running system is never
/// exactly zero.
fn stable_available_bytes(path: &Path) -> u64 {
    let mut samples: Vec<u64> = Vec::with_capacity(4);
    for _ in 0..60 {
        samples.push(volume_available_bytes(path));
        if samples.len() >= 3 {
            let window = &samples[samples.len() - 3..];
            let min = *window.iter().min().expect("non-empty window");
            let max = *window.iter().max().expect("non-empty window");
            if max - min <= SETTLE_TOLERANCE_BYTES {
                return *window.last().expect("non-empty window");
            }
        }
        sleep(Duration::from_millis(250));
    }
    let last = *samples.last().expect("at least one sample");
    println!("  WARNING: volume reading never settled; using last sample {last}");
    last
}

/// `(apparent_size, allocated_size, hard_link_count)` straight from `lstat`.
fn stat_triple(path: &Path) -> (u64, u64, u64) {
    let meta = fs::symlink_metadata(path).expect("fixture metadata");
    (meta.len(), meta.blocks() * 512, meta.nlink())
}

/// `(apparent_size, allocated_size, hard_link_count)` as `platform.rs` captures it.
fn dg_triple(path: &Path) -> (u64, u64, u64) {
    let raw = extract_metadata(&fs::symlink_metadata(path).expect("fixture metadata"));
    (raw.apparent_size, raw.allocated_size, raw.hard_link_count)
}

/// Prove the production extractor reproduces raw `lstat` fields exactly, so every
/// number below is a statement about what DiskGoblin actually records.
fn assert_capture_matches_lstat(path: &Path) {
    assert_eq!(
        dg_triple(path),
        stat_triple(path),
        "platform::extract_metadata must mirror lstat for {}",
        path.display()
    );
}

/// `(allocated_size, apparent_size, file_count)` as DiskGoblin reports them.
fn scan_totals(root: &Path) -> (u64, u64, u64) {
    let report = scan_directory(&ScanOptions {
        root_path: root.to_path_buf(),
        size_metric: SizeMetric::Allocated,
        ..ScanOptions::default()
    })
    .expect("scan must succeed");
    (
        report.root.summary.allocated_size,
        report.root.summary.apparent_size,
        report.root.summary.file_count,
    )
}

/// Write `len` bytes of incompressible-looking payload from a fixed LCG.
fn write_payload(path: &Path, len: u64) -> io::Result<()> {
    let mut file = File::create(path)?;
    let mut state: u64 = 0x2545_f491_4f6c_dd1d;
    let mut chunk = vec![0u8; MIB as usize];
    let mut remaining = len;
    while remaining > 0 {
        for slot in chunk.iter_mut() {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            *slot = (state >> 33) as u8;
        }
        let take = remaining.min(chunk.len() as u64) as usize;
        file.write_all(&chunk[..take])?;
        remaining -= take as u64;
    }
    file.sync_all()?;
    Ok(())
}

/// Overwrite `len` bytes at the start of an existing file, forcing COW divergence
/// for any blocks it shares with a clone.
fn overwrite_payload(path: &Path, len: u64) -> io::Result<()> {
    let mut file = File::options().write(true).open(path)?;
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut chunk = vec![0u8; MIB as usize];
    let mut remaining = len;
    while remaining > 0 {
        for slot in chunk.iter_mut() {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            *slot = (state >> 33) as u8;
        }
        let take = remaining.min(chunk.len() as u64) as usize;
        file.write_all(&chunk[..take])?;
        remaining -= take as u64;
    }
    file.sync_all()?;
    Ok(())
}

/// Create a file with `apparent_len` logical bytes but only `data_len` bytes of
/// real payload, leaving a hole (sparse region) in the middle.
fn write_sparse(path: &Path, apparent_len: u64, data_len: u64) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.set_len(apparent_len)?;
    let payload = vec![0xABu8; data_len as usize];
    file.seek(SeekFrom::Start(apparent_len / 2))?;
    file.write_all(&payload)?;
    file.sync_all()?;
    Ok(())
}

fn clone_file(source: &Path, target: &Path) {
    let status = Command::new("cp")
        .arg("-c")
        .arg(source)
        .arg(target)
        .status()
        .expect("cp -c must be runnable");
    assert!(status.success(), "cp -c failed");
}

/// A measurement anchor plus its own persistent scratch root.
///
/// `anchor` is never deleted, so `df` always has a live path to interrogate even
/// while a case is deleting its own fixture tree. `tolerance` is derived from an
/// idle drift sample taken before any fixture exists, so the assertions scale
/// with the host's actual background churn instead of assuming a quiet machine.
struct Bench {
    temp: TempDir,
    anchor: PathBuf,
    tolerance: i64,
}

impl Bench {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("tempdir");
        let anchor = temp.path().join("anchor");
        fs::create_dir(&anchor).expect("anchor dir");

        // Idle drift: sample the volume for ~5 s with no fixture present.
        let mut samples = Vec::with_capacity(20);
        for _ in 0..20 {
            samples.push(volume_available_bytes(&anchor));
            sleep(Duration::from_millis(250));
        }
        let min = *samples.iter().min().expect("non-empty samples");
        let max = *samples.iter().max().expect("non-empty samples");
        let idle_noise = max - min;
        println!("idle noise floor over ~5 s: peak-to-peak {idle_noise} B");

        let tolerance = (2 * idle_noise as i64).max(8 * MIB_I64);
        println!("assertion tolerance for near-zero deltas: {tolerance} B");
        Self {
            temp,
            anchor,
            tolerance,
        }
    }

    fn root(&self, name: &str) -> PathBuf {
        let path = self.temp.path().join(name);
        fs::create_dir(&path).expect("fixture root");
        path
    }

    fn available(&self) -> u64 {
        stable_available_bytes(&self.anchor)
    }

    /// Run `action`, then report the signed change in volume free space.
    fn measure(&self, action: impl FnOnce()) -> i64 {
        let before = self.available();
        action();
        flush_filesystem();
        let after = self.available();
        after as i64 - before as i64
    }
}

fn print_row(label: &str, apparent: u64, allocated: u64, volume_delta: i64) {
    println!("  {label:<24} st_size={apparent:>12} st_blocks*512={allocated:>12} df_delta={volume_delta:+}");
}

fn case_normal_file(bench: &Bench) {
    println!("\n[case 1] normal_file: 64 MiB dense payload, one name, no sharing");
    let root = bench.root("normal");
    let path = root.join("normal.bin");

    let delta = bench.measure(|| write_payload(&path, 64 * MIB).expect("write payload"));
    let (apparent, allocated, nlink) = stat_triple(&path);
    assert_capture_matches_lstat(&path);
    print_row("normal.bin", apparent, allocated, delta);
    println!(
        "  st_nlink={nlink}  reclaimed={}  allocated-minus-reclaimed={}",
        -delta,
        allocated as i64 + delta
    );
    println!("  diskgoblin scan: {:?}", scan_totals(&root));

    assert_eq!(apparent, 64 * MIB);
    assert_eq!(
        allocated, apparent,
        "dense 4 KiB-multiple file has no slack"
    );
    // `delta` is negative when space is consumed, so allocated + delta is the residual.
    let drift = (allocated as i64 + delta).abs();
    assert!(
        drift < bench.tolerance,
        "allocated should track the volume delta for one unshared dense file, drift {drift} B exceeds tolerance {} B",
        bench.tolerance
    );
}

fn case_sparse_file(bench: &Bench) {
    println!("\n[case 2] sparse_file: 2 GiB apparent, 8 KiB payload, one hole");
    let root = bench.root("sparse");
    let path = root.join("sparse.bin");

    let delta = bench.measure(|| write_sparse(&path, 2 * 1024 * MIB, 8 * KIB).expect("sparse"));
    let (apparent, allocated, _) = stat_triple(&path);
    assert_capture_matches_lstat(&path);
    print_row("sparse.bin", apparent, allocated, delta);
    let (scan_allocated, scan_apparent, files) = scan_totals(&root);
    println!(
        "  diskgoblin scan: allocated={scan_allocated} apparent={scan_apparent} files={files}"
    );
    println!(
        "  allocated is {:.4}% of apparent; reclaim is bounded by allocated, not st_size",
        allocated as f64 * 100.0 / apparent as f64
    );

    assert_eq!(apparent, 2 * 1024 * MIB);
    assert!(
        allocated < MIB,
        "sparse file allocated {allocated} B, expected < 1 MiB"
    );
    assert_eq!(scan_allocated, allocated);
    assert_eq!(scan_apparent, apparent);
    // The 16 KiB of real allocation sits at or below the host's measurement
    // resolution, so the assertion is about magnitude: writing a 2 GiB apparent
    // file must not consume anything close to 2 GiB even with background churn.
    assert!(
        delta.abs() < 64 * MIB_I64,
        "a 2 GiB apparent sparse file must consume far less than 64 MiB, df_delta was {delta} B"
    );
}

fn case_hard_links(bench: &Bench) {
    println!("\n[case 3] hard_links: 32 MiB inode referenced by 4 directory entries");
    let root = bench.root("hardlinks");
    let original = root.join("hl.bin");
    let links: Vec<PathBuf> = (1..=3).map(|n| root.join(format!("hl{n}.bin"))).collect();

    let create = bench.measure(|| {
        write_payload(&original, 32 * MIB).expect("write payload");
        for link in &links {
            fs::hard_link(&original, link).expect("hard link");
        }
    });
    let (apparent, allocated, nlink) = stat_triple(&original);
    assert_capture_matches_lstat(&original);
    print_row("hl.bin (4 names)", apparent, allocated, create);
    println!("  st_nlink={nlink}");

    let (scan_allocated, _, files) = scan_totals(&root);
    println!(
        "  naive sum of 4 entries={} diskgoblin deduplicated allocated={scan_allocated} files={files}",
        allocated * 4
    );

    let first_three = bench.measure(|| {
        fs::remove_file(&original).expect("unlink original");
        for link in links.iter().take(2) {
            fs::remove_file(link).expect("unlink");
        }
    });
    let (_, still_allocated, still_nlink) = stat_triple(&links[2]);
    println!("  after unlinking 3 of 4 names: df_delta={first_three:+} (expect ~0)");
    println!("  surviving name: allocated={still_allocated} st_nlink={still_nlink}");

    let last = bench.measure(|| {
        fs::remove_file(&links[2]).expect("unlink last");
    });
    println!("  after unlinking the final name: df_delta={last:+} (expect ~-{allocated})");

    assert_eq!(nlink, 4);
    assert_eq!(still_allocated, allocated);
    assert_eq!(still_nlink, 1);
    assert_eq!(
        scan_allocated, allocated,
        "deduplicated scan must count the inode once, not four times"
    );
    assert!(
        first_three.abs() < bench.tolerance,
        "non-final unlinks must not free the extent, freed {first_three} B with tolerance {} B",
        bench.tolerance
    );
    // A positive df_delta means free space grew, i.e. the extent was released.
    let released = last;
    assert!(
        (released - allocated as i64).abs() < bench.tolerance,
        "final unlink should release ~{allocated} B, released {released} B"
    );
}

fn case_apfs_clone(bench: &Bench) {
    println!("\n[case 4] apfs_clone: 64 MiB source plus `cp -c` clone");
    let root = bench.root("clone");
    let source = root.join("clone-src.bin");
    let clone = root.join("clone-copy.bin");

    let write = bench.measure(|| write_payload(&source, 64 * MIB).expect("write payload"));
    let (src_apparent, src_allocated, _) = stat_triple(&source);
    print_row("clone-src.bin", src_apparent, src_allocated, write);

    let copy = bench.measure(|| clone_file(&source, &clone));
    let (clone_apparent, clone_allocated, _) = stat_triple(&clone);
    assert_capture_matches_lstat(&clone);
    print_row("clone-copy.bin", clone_apparent, clone_allocated, copy);

    let (scan_allocated, _, files) = scan_totals(&root);
    println!(
        "  naive sum of both entries={} diskgoblin allocated={scan_allocated} files={files}",
        src_allocated + clone_allocated
    );

    let drop_source = bench.measure(|| fs::remove_file(&source).expect("remove source"));
    println!("  after removing the source (clone remains): df_delta={drop_source:+} (expect ~0)");
    let drop_clone = bench.measure(|| fs::remove_file(&clone).expect("remove clone"));
    println!("  after removing the clone: df_delta={drop_clone:+} (expect ~-{src_allocated})");

    assert_eq!(clone_apparent, src_apparent);
    assert_eq!(
        clone_allocated, src_allocated,
        "a clone reports the same st_blocks as its source"
    );
    assert_eq!(
        scan_allocated,
        src_allocated * 2,
        "DiskGoblin counts each clone entry at full weight, so a clone pair is double-counted"
    );
    assert!(
        copy.abs() < bench.tolerance,
        "cp -c should clone at near-zero cost, consumed {} B; this volume may not support APFS cloning",
        -copy
    );
    assert!(
        drop_source.abs() < bench.tolerance,
        "removing one of two clone references must free nothing, freed {drop_source} B"
    );
    // A positive df_delta means free space grew, i.e. the last reference went away.
    let released = drop_clone;
    assert!(
        (released - src_allocated as i64).abs() < bench.tolerance,
        "removing the last clone reference should release ~{src_allocated} B, released {released} B"
    );
}

fn case_clone_divergence(bench: &Bench) {
    println!("\n[case 5] clone_divergence: 64 MiB clone, then overwrite 16 MiB inside the clone");
    let root = bench.root("divergence");
    let source = root.join("diverge-src.bin");
    let clone = root.join("diverge-copy.bin");

    write_payload(&source, 64 * MIB).expect("write payload");
    clone_file(&source, &clone);
    flush_filesystem();

    let divergence = bench.measure(|| overwrite_payload(&clone, 16 * MIB).expect("overwrite"));
    let (src_apparent, src_allocated, _) = stat_triple(&source);
    let (clone_apparent, clone_allocated, _) = stat_triple(&clone);
    print_row("diverge-src.bin", src_apparent, src_allocated, 0);
    print_row("diverge-copy.bin", clone_apparent, clone_allocated, 0);
    println!("  df_delta caused by writing 16 MiB inside the clone: {divergence:+}");

    let (scan_allocated, _, _) = scan_totals(&root);
    let real_pair = src_allocated as i64 + (-divergence);
    println!(
        "  st_blocks sum={} diskgoblin allocated={scan_allocated}",
        src_allocated + clone_allocated
    );
    println!("  real pair usage ~= {real_pair} B (source 64 MiB + 16 MiB of private clone blocks)");

    assert_eq!(
        clone_allocated, src_allocated,
        "overwriting inside a clone does not change st_blocks, so metadata cannot reveal divergence"
    );
    assert!(
        divergence < 0,
        "divergence must allocate private blocks, df_delta was {divergence} B"
    );
    assert!(
        divergence > -48 * MIB_I64,
        "only the 16 MiB overwritten region should diverge, not the whole 64 MiB file; df_delta was {divergence} B"
    );
}

fn case_granularity_and_metadata(bench: &Bench) {
    println!("\n[case 6] granularity_and_metadata: 1000 empty files, then 1000 one-byte files");
    let root = bench.root("granularity");
    let empties = root.join("empty");
    let tinies = root.join("tiny");

    let empty_delta = bench.measure(|| {
        fs::create_dir(&empties).expect("create dir");
        for n in 0..1000 {
            File::create(empties.join(format!("e{n}"))).expect("create empty file");
        }
    });
    assert_capture_matches_lstat(&empties.join("e0"));
    let (empty_apparent, empty_allocated, _) = stat_triple(&empties.join("e0"));
    println!("  empty file: st_size={empty_apparent} st_blocks*512={empty_allocated}");
    println!(
        "  1000 empty files: df_delta={empty_delta:+} => {} B per file that st_blocks cannot see",
        (-empty_delta) / 1000
    );

    let tiny_delta = bench.measure(|| {
        fs::create_dir(&tinies).expect("create dir");
        for n in 0..1000 {
            let mut file = File::create(tinies.join(format!("t{n}"))).expect("create tiny file");
            file.write_all(b"x").expect("write one byte");
            file.sync_all().expect("sync tiny file");
        }
    });
    let (tiny_apparent, tiny_allocated, _) = stat_triple(&tinies.join("t0"));
    println!("  one-byte file: st_size={tiny_apparent} st_blocks*512={tiny_allocated}");
    println!(
        "  1000 one-byte files: df_delta={tiny_delta:+} vs st_blocks sum={} => {} B per file beyond st_blocks",
        tiny_allocated * 1000,
        ((-tiny_delta) - (tiny_allocated as i64 * 1000)) / 1000
    );

    let (scan_allocated, scan_apparent, files) = scan_totals(&root);
    println!(
        "  diskgoblin scan: allocated={scan_allocated} apparent={scan_apparent} files={files}"
    );

    assert_eq!(empty_apparent, 0);
    assert_eq!(
        empty_allocated, 0,
        "an empty file has no allocated blocks yet still costs filesystem metadata"
    );
    assert!(
        tiny_allocated >= 4096,
        "a one-byte file still occupies at least one 4 KiB allocation block, got {tiny_allocated}"
    );
    assert_eq!(scan_allocated, tiny_allocated * 1000);
    assert_eq!(scan_apparent, 1000);
    assert!(empty_delta < 0, "1000 empty files must cost real space");
}

fn case_mixed_tree(bench: &Bench) {
    println!(
        "\n[case 7] mixed_tree: 32 MiB dense + 1 GiB sparse + 16 MiB hard-linked 3x + 32 MiB clone + 500 empty files"
    );
    let root = bench.root("mixed");

    let create = bench.measure(|| {
        write_payload(&root.join("normal.bin"), 32 * MIB).expect("normal");
        write_sparse(&root.join("sparse.bin"), 1024 * MIB, 8 * KIB).expect("sparse");
        let hl = root.join("hl.bin");
        write_payload(&hl, 16 * MIB).expect("hl");
        fs::hard_link(&hl, root.join("hl1.bin")).expect("hl1");
        fs::hard_link(&hl, root.join("hl2.bin")).expect("hl2");
        let src = root.join("clone-src.bin");
        write_payload(&src, 32 * MIB).expect("clone src");
        clone_file(&src, &root.join("clone-copy.bin"));
        let empties = root.join("empty");
        fs::create_dir(&empties).expect("empty dir");
        for n in 0..500 {
            File::create(empties.join(format!("e{n}"))).expect("empty file");
        }
    });
    let (scan_allocated, scan_apparent, files) = scan_totals(&root);
    println!(
        "  create: df_delta={create:+} => real consumption {} B",
        -create
    );
    println!(
        "  diskgoblin scan: allocated={scan_allocated} apparent={scan_apparent} files={files}"
    );
    println!(
        "  allocated minus real consumption = {} B ({:+.1}%)",
        scan_allocated as i64 + create,
        (scan_allocated as f64 / (-create) as f64 - 1.0) * 100.0
    );

    let destroy = bench.measure(|| fs::remove_dir_all(&root).expect("remove tree"));
    println!("  delete: df_delta={destroy:+} => reclaimed {destroy} B");
    println!(
        "  reclaimed minus diskgoblin allocated = {} B",
        destroy - scan_allocated as i64
    );

    assert!(create < 0, "creating the tree must consume space");
    assert!(destroy > 0, "deleting the tree must reclaim space");
    assert!(
        scan_allocated as i64 >= destroy,
        "st_blocks sum overstates whole-tree reclaim here (shared clone extents), allocated={scan_allocated} reclaimed={destroy}"
    );
}

#[test]
#[ignore = "opt-in APFS diagnostic: run with --ignored --nocapture on macOS"]
fn apfs_accounting_experiment() {
    println!("=== DG-020 APFS accounting experiment ===");
    let bench = Bench::new();
    println!("fixture base: {}", bench.temp.path().display());
    println!("volume available at start: {} B", bench.available());

    case_normal_file(&bench);
    case_sparse_file(&bench);
    case_hard_links(&bench);
    case_apfs_clone(&bench);
    case_clone_divergence(&bench);
    case_granularity_and_metadata(&bench);
    case_mixed_tree(&bench);

    println!("\nvolume available at end: {} B", bench.available());
    println!("all cases completed");
}
