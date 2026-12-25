# DG-019: Prevent virtual filesystem double counting with mount-aware scans

- **GitHub Issue:** `#44`
- **Milestone:** M5 — Storage Accuracy & Intelligence
- **Execution Wave:** M5 Wave 1 (parallel with `DG-020`)
- **Suggested Branch / Worktree:** `fix/DG-019-mount-aware-scans` (`.worktrees/DG-019`)
- **Type:** bug
- **Priority:** P1
- **Complexity Estimate:** L (75–120 minutes)
- **Risk:** High

## Objective
Make default local-storage scans exclude mounted virtual device filesystems (starting with macOS `devicefs` used by Apple CoreDevice) before traversal, without hiding legitimate local files, breaking `--one-file-system` (`-x`), or silently altering explicit cross-volume scans. Report intentional mount exclusions separately from scan errors across core, CLI, JSON, and Desktop transports, and clearly identify explicit virtual roots as device views rather than host-reclaimable bytes.

## Context
- A real macOS home-directory scan traversed `~/Library/Developer/CoreDevice/DeviceFS` (`devicefs`, FSKit mount), duplicating simulator entries already present under `~/Library/Developer/CoreSimulator` and inflating host totals, Top-N rankings, and treemap areas.
- Follow [`ADR-002`](../decisions/002-size-metrics-and-hardlinks.md), [`ADR-003`](../decisions/003-symlinks-mounts-and-errors.md), [`ADR-005`](../decisions/005-traversal-and-concurrency.md), and [`ADR-007`](../decisions/007-mount-aware-traversal-and-virtual-mounts.md).
- Workspace enforces `unsafe_code = "forbid"` in `Cargo.toml`. Zero new crate dependencies are permitted without escalation.
- Reference: Apple CoreDevice / `DeviceFS` documentation (`https://developer.apple.com/documentation/xcode/interacting-with-devices-using-the-command-line`).

## Scope
- `crates/diskgoblin-core/src/mounts.rs` (new):
  - Implement `MountClass`, `MountInfo`, `MountExclusionReason`, `ExcludedMountRecord`, `MountDiscoveryStatus`, `RootMountInfo`, `MountDiscoverySummary`, `MountProvider` trait, and `SystemMountProvider` per [`docs/architecture.md` §4.6](../architecture.md) and [`ADR-007`](../decisions/007-mount-aware-traversal-and-virtual-mounts.md).
  - Pure safe Rust (zero `unsafe`, zero new crates): macOS parses `/sbin/mount` output using rightmost-delimiter parsing + best-effort `symlink_metadata` `st_dev`; Linux parses `/proc/self/mountinfo` (fallback `/proc/mounts`) + best-effort `st_dev`; other platforms return `Err(...)` yielding `MountDiscoveryStatus::Unavailable`.
  - Classify only `devicefs` (case-insensitive) as `MountClass::VirtualDevice`; recognize standard local filesystems as `MountClass::Local`; unknown filesystem types map to `MountClass::Unknown` and are never silently excluded by default.
  - Provide a `MountTable` lookup matching nested mount points by normalized/canonicalized path OR `device_id` (`st_dev`), and resolving the root mount (`RootMountInfo`) so explicit virtual roots set `is_virtual_view: true`.
- `crates/diskgoblin-core/src/config.rs`:
  - Add `MountPolicy::{ExcludeVirtual, IncludeVirtual}` (default `ExcludeVirtual`) and `pub mount_policy: MountPolicy` to `ScanOptions`.
- `crates/diskgoblin-core/src/model.rs`:
  - Add `#[serde(default)] pub excluded_mounts: Vec<ExcludedMountRecord>` and `#[serde(default)] pub mount_discovery: MountDiscoverySummary` to `ScanReport` while keeping `REPORT_SCHEMA_VERSION = 1`.
- `crates/diskgoblin-core/src/lib.rs`:
  - Export `mounts` types, `MountPolicy`, and `scan_directory_with_mounts(options, cancel, progress, mount_provider)` while keeping `scan_directory` and `scan_directory_with_progress` calling `SystemMountProvider`.
- `crates/diskgoblin-core/src/scanner/{mod.rs,sequential.rs,parallel.rs}` and `crates/diskgoblin-core/src/aggregator.rs`:
  - Add `TraversalEvent::ExcludedMount(ExcludedMountRecord)`.
  - Exclude nested `VirtualDevice` mounts before calling `read_dir` when `mount_policy == ExcludeVirtual`: do NOT emit `TraversalEvent::Entry` or `DirNode` for them (zero bytes, zero file/dir/symlink counts, zero top-N entries, zero treemap tiles, zero errors).
  - Preserve existing `-x` (`one_file_system`) behavior and existing unit test expectations; record `-x` boundary skips in `excluded_mounts` with `MountExclusionReason::OneFileSystem`. When both `-x` and `ExcludeVirtual` apply to a `VirtualDevice` mount, classify the exclusion as `VirtualFilesystem`.
  - Sort `ScanReport::excluded_mounts` deterministically by `path` ascending and guarantee sequential == parallel equivalence.
- `crates/diskgoblin-cli/src/{args.rs,render.rs,ui_server.rs}` and `crates/diskgoblin-cli/tests/cli_integration.rs`:
  - Add `--include-virtual-mounts` flag mapping to `MountPolicy::IncludeVirtual`.
  - Render excluded mounts clearly (distinct from `Errors`) and display an explicit warning banner when `mount_discovery.root_mount.is_virtual_view == true` (never presenting virtual device bytes as host-reclaimable storage).
  - Mirror optional `mount_policy` (`#[serde(default)]`) in `ScanOptionsDto` and `/api/config` in `ui_server.rs`.
- `apps/diskgoblin-desktop/src-tauri/src/commands.rs`:
  - Mirror optional `mount_policy` (`#[serde(default)]`) in `ScanOptionsDto`.
- `apps/diskgoblin-desktop/src/{types/scan.ts,lib/ipc.ts,App.tsx,components/}` and Vitest tests:
  - Mirror additive `excluded_mounts`, `mount_discovery`, and optional `mount_policy` in TypeScript types and mock fixtures.
  - Surface excluded mounts in the desktop footer/status bar (distinct from `ErrorDrawer`) and display an explicit virtual-root banner if `report.mount_discovery?.root_mount?.is_virtual_view` is true.
- Tests (`crates/diskgoblin-core/tests/` including `json_schema_test.rs` backward-compat v1 deserialization test, `mounts` unit/integration tests, sequential/parallel equivalence tests).

## Out of scope
- File deletion, mounting/unmounting, device mutation, or privileged commands.
- APFS shared-extent / clone accounting (`DG-020`).
- Broad frontend redesign (`DG-025`) or storage intelligence classifiers (`DG-021`–`DG-024`).
- Changing hard-link attribution (`ADR-002`).
- Adding new Cargo or npm dependencies without escalation.

## Dependencies
- None — can start immediately in parallel with `DG-020`.

## Acceptance criteria
- [ ] A synthetic mount table containing a `devicefs` mount nested under a scanned root excludes its descendants before traversal by default; a similarly named ordinary local directory (e.g., `DeviceFS` not listed as `devicefs` in the mount table) is scanned normally.
- [ ] Excluded virtual mount descendants contribute zero bytes, zero file/dir/symlink counts, zero top-N candidates, and zero treemap areas to the host scan; results clearly report the exclusion in `excluded_mounts` rather than zero-sized ordinary directories or errors.
- [ ] `--include-virtual-mounts` (`MountPolicy::IncludeVirtual`) and explicit virtual root semantics work and are documented; existing `-x` (`one_file_system`) behavior remains intact and no unexpected crossing of mounts is introduced.
- [ ] Scanning an explicit virtual root sets `mount_discovery.root_mount.is_virtual_view = true` and labels it clearly in CLI, JSON, and Desktop as a device view, never host-reclaimable bytes.
- [ ] CLI human output, JSON, `--ui` HTTP bridge, Tauri backend, and React desktop UI apply the same policy and render skipped mounts consistently; legacy v1 JSON (without new fields) still deserializes cleanly.
- [ ] Mount-discovery failure or unknown filesystem type degrades transparently (`MountDiscoveryStatus::Unavailable` / `MountClass::Unknown`) without panicking or claiming verified physical reclaimability.
- [ ] Tests cover nested mount boundaries, both size metrics (`Allocated` and `Apparent`), symlink/hard-link safety, permission errors, cancellation, and sequential/parallel equivalence using injected `MountProvider` metadata (no physical connected device required).
- [ ] Optional manual macOS regression note: compare a real home scan against `mount`, `df`, and `du -x`, showing `DeviceFS` exclusion and any remaining differences.

## Verification
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo test --manifest-path apps/diskgoblin-desktop/src-tauri/Cargo.toml
cd apps/diskgoblin-desktop && npm test -- --run && npm run build
```

## Definition of done
- All Rust and frontend verification gates pass with zero warnings.
- PR opened linking `#44` (`DG-019`) with the standard Agent Implementation Report.
