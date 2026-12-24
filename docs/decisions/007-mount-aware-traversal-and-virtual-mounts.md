# ADR-007: Mount-Aware Traversal and Virtual Filesystem Exclusion

- **Status:** Accepted
- **Date:** 2026-12-24
- **Deciders:** Principal Architect, Product Owner
- **Extends:** [ADR-003](003-symlinks-mounts-and-errors.md)

## Context

`ADR-003` introduced `--one-file-system` (`-x`) by comparing `entry.dev == root.dev`. However, real macOS home-directory scans exposed a serious accounting bug when scanning without `-x`:

- Apple's CoreDevice subsystem mounts a virtual filesystem (`devicefs`, backed by FSKit) directly under the user's home directory, e.g. `~/Library/Developer/CoreDevice/DeviceFS`.
- The mount appears with a distinct `st_dev` and filesystem type `devicefs`, exposing device/simulator views whose underlying CoreSimulator storage already lives under `~/Library/Developer/CoreSimulator`.
- Traversing into `DeviceFS` double-counts simulator assets, inflates host allocated/apparent totals, pollutes Top-N rankings and treemap areas, and risks traversing slow or remote device views—even though `DeviceFS` is a mounted view, not additional reclaimable host storage.

At the same time, DiskGoblin enforces strict engineering invariants:
1. Workspace lint `unsafe_code = "forbid"` in root `Cargo.toml`.
2. Zero new crate dependencies without explicit approval (`AGENTS.md` §2.4).
3. Strictly read-only, non-privileged execution (`ADR-003`).
4. Deterministic, portable testing across Linux and macOS CI without requiring a connected physical device.
5. Backward-compatible `ScanReport` JSON schema (`REPORT_SCHEMA_VERSION = 1`).

## Decision

### 1. Safe, Injectable Mount Discovery (`diskgoblin-core::mounts`)

We introduce a dedicated `crates/diskgoblin-core/src/mounts.rs` module exposing an injectable `MountProvider` trait:

```rust
pub trait MountProvider: Send + Sync {
    fn discover_mounts(&self) -> Result<Vec<MountInfo>, String>;
}
```

The default `SystemMountProvider` implements read-only, unprivileged, `unsafe`-free discovery using only the Rust standard library:
- **macOS (`#[cfg(target_os = "macos")]`):** Invokes `/sbin/mount` via `std::process::Command` (unprivileged standard BSD utility) and parses `<source> on <mount_point> (<fstype>, <flags...>)` using rightmost-delimiter parsing so spaces in sources or mount paths are preserved. Best-effort `std::fs::symlink_metadata(&mount_point)` attaches `st_dev` (`device_id: Option<u64>`) without failing if a mount point is unreadable.
- **Linux (`#[cfg(target_os = "linux")]`):** Reads `/proc/self/mountinfo` (falling back to `/proc/mounts`) via `std::fs::read_to_string`, decodes octal escape sequences (such as `\040`), extracts filesystem type and mount point, and attaches `device_id` best-effort.
- **Other Platforms / Discovery Failure:** Returns `Err(reason)`. Scanning continues with transparent fallback (`MountDiscoveryStatus::Unavailable` recorded in `ScanReport::mount_discovery`), never crashing and never asserting that all mounts were verified.

### 2. Conservative Mount Classification

`MountInfo` classifies discovered mounts into `MountClass`:
- `MountClass::VirtualDevice`: Currently **only** `fs_type` matching `"devicefs"` (ASCII case-insensitive). Broad or speculative virtual-filesystem lists are intentionally avoided until evidence justifies each type.
- `MountClass::Local`: Well-known local filesystem types (`apfs`, `hfs`, `ext2`, `ext3`, `ext4`, `xfs`, `btrfs`, `zfs`, `tmpfs`, `ntfs`, `exfat`, `msdos`, `vfat`).
- `MountClass::Unknown`: Any other filesystem type (not silently excluded under default policy; transparently preserved).

Mount matching during traversal checks **both** canonicalized/normalized mount point paths and `device_id` (`st_dev`) when available, so macOS firmlinks/symlinks (e.g., `/var` vs `/private/var`) and injected synthetic mount tables work reliably.

### 3. `MountPolicy` and Interaction with `--one-file-system` (`-x`)

`ScanOptions` gains `mount_policy: MountPolicy` (defaulting to `MountPolicy::ExcludeVirtual`):
- `MountPolicy::ExcludeVirtual` (default): Excludes nested `MountClass::VirtualDevice` mounts before calling `read_dir`.
- `MountPolicy::IncludeVirtual` (CLI `--include-virtual-mounts`): Opts in to traversing nested virtual mounts.
- **Precedence with `-x` (`one_file_system: true`):**
  - If a child directory is a `VirtualDevice` mount and `mount_policy == ExcludeVirtual`, it is excluded with `MountExclusionReason::VirtualFilesystem` (even if `-x` is also set).
  - If `one_file_system == true` and a child directory has `child.dev != root.dev` (including a virtual mount when `IncludeVirtual` is set), `-x` blocks recursion with `MountExclusionReason::OneFileSystem`. Existing `-x` `DirectoryFinished { fully_read: false }` semantics are preserved for backward compatibility.
- **Explicit Virtual Root:** If the user explicitly passes a `VirtualDevice` mount point (or a path inside one) as `options.root_path`, traversal proceeds as requested, `ScanReport::mount_discovery.root_mount` sets `is_virtual_view: true`, and CLI, JSON, and Desktop clearly label the report as a **virtual device view** whose reported bytes are **not host-reclaimable storage**. Downstream storage classifiers (`ADR-008`) suppress host cleanup findings when `is_virtual_view == true`.

### 4. Scope Exclusions Are Distinct From Scan Errors

We add `TraversalEvent::ExcludedMount(ExcludedMountRecord)` to `scanner::TraversalEvent`:
- When a nested directory is excluded as `MountExclusionReason::VirtualFilesystem`:
  - `read_dir` is **never** invoked on it.
  - No `TraversalEvent::Entry` or `DirNode` is emitted for it, so excluded virtual mounts contribute **zero** bytes, **zero** file/dir/symlink counts, **zero** top-N candidates, **zero** treemap tiles, and **zero** scan errors.
  - An `ExcludedMountRecord { path, fs_type, reason, message }` is emitted and collected into `ScanReport::excluded_mounts` (deterministically sorted by `path` ascending across both sequential and parallel engines).

### 5. Backward-Compatible Additive JSON Schema (`schema_version = 1`)

`REPORT_SCHEMA_VERSION` remains `1`. `ScanReport` adds two additive fields annotated with `#[serde(default)]`:
- `excluded_mounts: Vec<ExcludedMountRecord>`
- `mount_discovery: MountDiscoverySummary`

`ScanOptionsDto` across `ui_server.rs`, `src-tauri/src/commands.rs`, and `apps/diskgoblin-desktop/src/types/scan.ts` adds optional `mount_policy: MountPolicy` with `#[serde(default)]` so existing API callers remain compatible.

## Consequences

### Positive
- Eliminates `DeviceFS` double-counting and slow virtual device traversal in default macOS home scans without requiring `-x` or hardcoding home-directory paths.
- Keeps workspace `unsafe_code = "forbid"` intact and adds zero crate dependencies.
- Portable, deterministic unit and sequential/parallel equivalence tests via injected `MountProvider` without requiring a physical iOS/iPadOS device.
- Preserves existing v1 JSON consumers and desktop transports cleanly.

### Negative
- On macOS, spawning `/sbin/mount` once per scan adds ~2–5 ms of startup latency (negligible relative to directory scans, and bypassed entirely when tests inject a mock `MountProvider`).
- Future virtual filesystem types (e.g., cloud virtual mounts or FUSE variants) require deliberate, evidence-backed classification additions rather than automatic heuristics.
