# DG-020: Investigate APFS allocated versus reclaimable storage semantics

- **GitHub Issue:** `#45`
- **Milestone:** M5 — Storage Accuracy & Intelligence
- **Execution Wave:** M5 Wave 1 (parallel with `DG-019`)
- **Suggested Branch / Worktree:** `research/DG-020-apfs-reclaimable-semantics` (`.worktrees/DG-020`)
- **Type:** research
- **Priority:** P1
- **Complexity Estimate:** M (60–90 minutes)
- **Risk:** Medium

## Objective
Publish a reproducible, evidence-based storage accounting study and architectural recommendation explaining the capabilities and hard limits of DiskGoblin's `allocated_size` (`st_blocks * 512`) and `apparent_size` (`st_size`) metrics on APFS, and advising how DiskGoblin should communicate allocated versus reclaimable storage across CLI, JSON, and storage insights (`DG-021`–`DG-025`).

## Context
- `ADR-002` established dual tracking of `allocated_size` and `apparent_size` with hard-link `(dev, ino)` deduplication.
- On APFS, summing file-level `st_blocks * 512` is useful for relative disk-usage attribution, but is **not** a guaranteed estimate of free space reclaimed upon deleting files due to sparse regions, hard links, APFS copy-on-write clones / shared extents, local APFS snapshots (Time Machine / OS updates), purgeable space, and APFS container space sharing across volumes.
- This research workstream is **strictly isolated** from production code so it can run in parallel with `DG-019` with zero merge conflicts, and its terminology recommendations will directly inform `DG-021`–`DG-025`.

## Scope
- `docs/experiments/apfs-reclaimable-storage-study.md` (new, primary deliverable):
  - Precise definitions comparing: (1) apparent/logical bytes, (2) allocated blocks (`st_blocks * 512`), (3) unique physical extents, and (4) actually reclaimable free space after deletion.
  - Analysis of what DiskGoblin's current `platform.rs` / `aggregator.rs` captures vs. omits.
  - Reproducible experiment results on disposable synthetic fixtures (normal files, sparse files, hard links, and APFS copy-on-write clones via non-privileged `cp -c` where supported), comparing per-file metadata (`stat` / `diskgoblin --json`) against volume-level before/after free-space observations (`df -k` / `diskutil info` / `NSURLVolumeAvailableCapacityForImportantUsageKey` semantics), explicitly noting noise, APFS asynchronous space reclamation, caching, and background writes.
  - Evidence-backed analysis of APFS local snapshots, macOS purgeable space, and multi-volume container sharing (without ever creating, deleting, or mutating real user files or system snapshots).
  - Strict separation of **measured local observations** vs. **public Apple documentation claims** vs. **hypotheses**, with citations, exact environment details, reproducible commands, and negative results.
  - Actionable recommendations for:
    - User-facing terminology (`Measured allocated bytes` vs. `Reclaimability` caveats).
    - Unknown / uncertain representation (`ReclaimabilityKind` in `ADR-008`).
    - Feasible non-privileged platform APIs, performance/overhead tradeoffs, and explicit go/no-go assessment on whether exact per-file reclaimable accounting can be responsibly implemented.
- `docs/decisions/009-apfs-reclaimable-accounting-recommendation.md` (new, `Status: Proposed` ADR draft for architect/human review—not a silent rewrite of `ADR-002`; includes explicit no-go option if exact per-file reclaimable accounting is unreliable).
- Optional isolated opt-in diagnostic test: `crates/diskgoblin-core/tests/apfs_accounting_experiment.rs` (new, gated with `#[ignore]` and `#[cfg(target_os = "macos")]`, using only `tempfile::TempDir` and zero new dependencies, zero `unsafe`, so standard `cargo test` on Linux/macOS CI never requires APFS).

## Out of scope
- Modifying any production code in `crates/diskgoblin-core/src/`, `crates/diskgoblin-cli/`, or `apps/diskgoblin-desktop/`.
- Changing production size totals, scanner API, UI, or JSON schema.
- Deleting or modifying real user files or APFS snapshots, invoking privileged or raw-disk tools, or claiming exact per-file reclaimable bytes without a reliable method.
- Adding new dependencies without escalation.

## Dependencies
- None — can start immediately in parallel with `DG-019`.

## Acceptance criteria
- [ ] `docs/experiments/apfs-reclaimable-storage-study.md` clearly defines apparent, allocated, unique physical, and actually reclaimable bytes and explains what DiskGoblin currently captures and omits.
- [ ] Reproducible synthetic experiment compares file metadata and volume-level before/after observations for normal files, sparse files, hard links, and APFS clones (where supported on macOS APFS) using only disposable temp fixtures; explicitly reports measurement noise, caching, background writes, and limitations.
- [ ] Explains why APFS snapshots, purgeable space, and container sharing cause per-file sums to diverge from volume free-space changes, without touching any real user snapshots.
- [ ] Clearly separates measured results from documentation-derived claims and hypotheses, with citations, host environment, exact commands, and negative results.
- [ ] Recommends concrete user-facing terminology, confidence/unknown representation, feasible non-privileged APIs, performance tradeoffs, and an honest go/no-go recommendation.
- [ ] Includes proposed follow-up ADR (`Status: Proposed`) under `docs/decisions/009-apfs-reclaimable-accounting-recommendation.md` for architect review (including a no-go option if reliable reclaimable accounting is unavailable).
- [ ] Normal CI (`cargo test --workspace --all-targets`) remains 100% green on both Ubuntu and macOS without requiring APFS.

## Verification
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
# Optional manual macOS APFS run if apfs_accounting_experiment.rs is included:
# cargo test -p diskgoblin-core --test apfs_accounting_experiment -- --ignored --nocapture
```

## Definition of done
- Research report and proposed ADR draft committed; zero unintended modifications to production modules.
- PR opened linking `#45` (`DG-020`) with the standard Agent Implementation Report (noting that finding exact reclaimable size cannot be reliably computed is a valid, valuable outcome).
