# DiskGoblin — Architecture

## 1. Architectural Philosophy & Design Principles

DiskGoblin's architecture is guided by eight engineering rules established in `PLANNING_CHARTER.md`:

1. **Correctness before optimization:** Establish a deterministic, single-threaded reference scanner (`M1`) before introducing multi-threaded directory traversal (`M2`).
2. **Safety by default:** Strictly read-only filesystem operations (`symlink_metadata` / `read_dir`). No file deletions, mutations, or symlink traversal loops.
3. **Deterministic verification:** Inject filesystem metadata or test against synthetic temporary fixtures (`tempfile`), ensuring identical outputs across runs.
4. **Small, bounded changes:** Decouple metadata extraction, traversal, tree aggregation, ranking, and presentation into narrow modules with explicit Rust types so autonomous coding agents can implement them in isolated PRs.
5. **Explicit interfaces:** `diskgoblin-core` exposes pure data structures and trait/callback boundaries with zero CLI or GUI dependencies.
6. **Observable execution:** Emit structured progress events and structured scan error records rather than printing ad-hoc warnings from inside the engine.
7. **Portable design:** Encapsulate Unix-specific inode/block semantics behind a small `platform` module with clean fallbacks for non-Unix targets.
8. **Minimal complexity:** Start with a 2-crate Cargo workspace (`diskgoblin-core` and `diskgoblin-cli`). Defer `diskgoblin-desktop` until Milestone `M3` so `M0`–`M2` agents are never slowed down by Node/Tauri/WebKit build dependencies.

---

## 2. Workspace & Repository Layout

```text
diskgoblin/
├── Cargo.toml                      # Workspace root (resolver = "2", shared lints & dependencies)
├── AGENTS.md                       # Shared execution contract for OpenCode & Codex agents
├── PLANNING_CHARTER.md             # Project charter
├── crates/
│   ├── diskgoblin-core/            # Pure library crate: domain types, scanner, aggregator, formatting
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   │   ├── lib.rs              # Public API surface & re-exports
│   │   │   ├── config.rs           # ScanOptions, SizeMetric, MountPolicy
│   │   │   ├── model.rs            # DirNode, FileEntry, ScanReport, ScanStats, EntryKind
│   │   │   ├── error.rs            # ScanError, ScanErrorKind, FatalScanError
│   │   │   ├── platform.rs         # OS metadata extraction (blocks, dev, ino, nlink)
│   │   │   ├── mounts.rs           # DG-019: Injectable MountProvider, MountInfo, virtual mount classification
│   │   │   ├── cancel.rs           # CancelToken & ProgressSink trait
│   │   │   ├── scanner/
│   │   │   │   ├── mod.rs          # Scanner facade & TraversalEvent (including ExcludedMount)
│   │   │   │   ├── sequential.rs   # M1 deterministic single-threaded scanner (std::fs)
│   │   │   │   └── parallel.rs     # M2 parallel scanner (rayon) verified against sequential
│   │   │   ├── aggregator.rs       # Bottom-up directory rollups, top-K heaps, hardlink dedup, InsightCollector hook
│   │   │   ├── insights/           # DG-021..DG-024: Deterministic read-only storage intelligence engine
│   │   │   │   ├── mod.rs          # RuleRegistry, InsightCollector, precedence & non-overlapping resolution
│   │   │   │   ├── model.rs        # StorageFinding, FindingCategory, FindingConfidence, ReclaimabilityKind
│   │   │   │   ├── context.rs      # ClassificationContext, anchored path matching, bounded file reads, AppPresenceProvider
│   │   │   │   ├── app_presence.rs # DG-022: Read-only standard application location probe
│   │   │   │   ├── plist.rs        # DG-023: Zero-dependency bounded XML plist metadata reader
│   │   │   │   └── rules/
│   │   │   │       ├── mod.rs      # StorageRule trait & central rule registry
│   │   │   │       ├── caches.rs       # DG-021: Raspberry Pi Imager, GoogleUpdater, Sparkle
│   │   │   │       ├── orphaned_apps.rs# DG-022: Claude Desktop/Cowork VM bundles
│   │   │   │       ├── developer.rs    # DG-023: CoreSimulator, runtimes, DerivedData
│   │   │   │       └── ai_models.rs    # DG-024: Superwhisper, Ollama, LM Studio, Hugging Face
│   │   │   ├── format.rs           # Human-readable size formatting (IEC/SI) & JSON schema wrapper
│   │   │   └── factory_metrics.rs  # Software-factory run-log schema & summary metrics
│   │   ├── tests/                  # Integration & property tests using synthetic fixtures
│   │   └── benches/                # Criterion benchmarks (added in M2)
│   └── diskgoblin-cli/             # Binary crate (`diskgoblin` binary)
│       ├── Cargo.toml
│       ├── src/
│       │   ├── main.rs             # CLI entrypoint, SIGINT setup, exit code mapping
│       │   ├── args.rs             # Clap derive CLI definition & validation
│       │   ├── progress.rs         # Throttled stderr TTY progress renderer
│       │   ├── render.rs           # Human terminal table renderer, exclusions/insights & JSON stdout writer
│       │   └── ui_server.rs        # Dependency-free localhost HTTP bridge for visual UI (`--ui`)
│       └── tests/
│           └── cli_integration.rs  # End-to-end binary execution tests
├── apps/
│   └── diskgoblin-desktop/         # Tauri 2 + native macOS WKWebView bundle + React + TypeScript + Vite
├── docs/
│   ├── product-spec.md
│   ├── architecture.md
│   ├── implementation-plan.md
│   ├── testing-strategy.md
│   ├── factory-design.md
│   ├── decisions/                  # Architecture Decision Records (ADR-001 .. ADR-008)
│   ├── design/                     # UI design specifications (e.g., dark-redesign-plan.md)
│   ├── experiments/
│   │   └── experiment-plan.md
│   └── backlog/                    # Agent-ready GitHub issue specs (DG-001 .. DG-025)
└── .github/
    └── workflows/
        └── ci.yml                  # fmt, clippy, test on macOS & Ubuntu
```

---

## 3. System Component & Dataflow Architecture

```mermaid
flowchart LR
    subgraph Clients["Presentation Layer"]
        CLI["diskgoblin-cli\n(Clap, Terminal Table, JSON, --ui HTTP Bridge)"]
        Desktop["diskgoblin-desktop\n(Tauri 2 / macOS WKWebView + React Treemap)"]
    end

    subgraph Core["diskgoblin-core (Pure Rust Engine)"]
        API["scan_directory / scan_directory_with_mounts"]
        Mounts["MountProvider\n(macOS /sbin/mount, Linux mountinfo, Mock)"]
        Scanner["Scanner Engine\nSequential (M1) / Parallel (M2)"]
        Platform["Platform Metadata Adapter\n(st_blocks, st_dev, st_ino, st_nlink)"]
        Dedup["Hard-Link Tracker\nHashSet<(u64, u64)>"]
        Agg["Tree Aggregator & Top-K Selector\nBottom-up Sizes + BinaryHeap<FileEntry>"]
        Insights["InsightCollector & RuleRegistry\n(Deterministic, Offline, Read-Only)"]
        Format["Formatters & Serde Schema\nformat_bytes() / ScanReportJson"]
    end

    CLI -->|"ScanOptions + CancelToken"| API
    Desktop -->|"ScanOptions + CancelToken"| API
    API --> Mounts
    Mounts -->|"MountTable + MountPolicy"| Scanner
    API --> Scanner
    Scanner --> Platform
    Scanner --> Dedup
    Scanner -->|"Stream of Entries / Errors / ExcludedMounts"| Agg
    Agg -->|"Streaming Matched Candidates"| Insights
    Scanner -.->|"Throttled ScanProgress"| CLI
    Scanner -.->|"Throttled ScanProgress"| Desktop
    Agg -->|"ScanReport (with excluded_mounts + insights)"| Format
    Format --> CLI
    Format --> Desktop
```

---

## 4. Core Domain Model & Module Contracts (`diskgoblin-core`)

To enable multiple coding agents to work in parallel or sequence without interface drift, `diskgoblin-core` enforces the following explicit types:

### 4.1 Configuration (`config.rs`)

```rust
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SizeMetric {
    /// Physical disk allocation (blocks * 512 on Unix; fallback to apparent on unsupported OS)
    Allocated,
    /// Logical byte length (`metadata.len()`)
    Apparent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MountPolicy {
    /// Default: exclude known virtual device mounts (e.g., macOS `devicefs`).
    #[default]
    ExcludeVirtual,
    /// Opt in to traversing virtual mounts (subject to `one_file_system` precedence).
    IncludeVirtual,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanOptions {
    pub root_path: PathBuf,
    pub size_metric: SizeMetric,
    pub one_file_system: bool,
    pub mount_policy: MountPolicy, // Added in DG-019 (defaults to ExcludeVirtual)
    pub max_depth: Option<usize>,
    pub top_n: usize,
    pub min_size_bytes: u64,
    pub threads: usize, // 1 = sequential reference scanner; >1 or 0 = parallel scanner (M2)
}
```

### 4.2 Platform Metadata Abstraction (`platform.rs`)

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileId {
    pub device_id: u64,
    pub inode: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Directory,
    Symlink,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawMetadata {
    pub kind: EntryKind,
    pub apparent_size: u64,
    pub allocated_size: u64,
    pub file_id: Option<FileId>,
    pub hard_link_count: u64,
}
```
- **On Unix (`#[cfg(unix)]`):** Uses `std::os::unix::fs::MetadataExt`.
  - `allocated_size = metadata.blocks().saturating_mul(512)`
  - `apparent_size = metadata.len()`
  - `file_id = Some(FileId { device_id: metadata.dev(), inode: metadata.ino() })`
  - `hard_link_count = metadata.nlink()`
- **On Non-Unix (`#[cfg(not(unix))]`):**
  - `allocated_size = metadata.len()`
  - `apparent_size = metadata.len()`
  - `file_id = None`
  - `hard_link_count = 1`

### 4.3 Cancellation & Progress Reporting (`cancel.rs`)

```rust
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self { Self::default() }
    pub fn cancel(&self) { self.0.store(true, Ordering::Relaxed); }
    pub fn is_cancelled(&self) -> bool { self.0.load(Ordering::Relaxed) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct ScanProgress {
    pub files_seen: u64,
    pub dirs_seen: u64,
    pub symlinks_seen: u64,
    pub errors_seen: u64,
    pub bytes_accumulated: u64,
    pub elapsed_ms: u64,
}

pub trait ProgressSink: Send + Sync {
    fn on_progress(&self, progress: ScanProgress);
}
```

### 4.4 Error Representation (`error.rs`)

We strictly distinguish **Fatal Scan Errors** (the scan cannot start at all, e.g., root path does not exist or is unreadable) from **Non-Fatal Entry Errors** (a subdirectory or file inside the scan failed `read_dir` or `symlink_metadata`).

```rust
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum FatalScanError {
    #[error("root path does not exist: {path}")]
    RootNotFound { path: PathBuf },
    #[error("failed to read root metadata for {path}: {source}")]
    RootUnreadable { path: PathBuf, #[source] source: std::io::Error },
    #[error("scan cancelled by user")]
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanErrorKind {
    PermissionDenied,
    NotFound,
    IoError,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScanErrorRecord {
    pub path: PathBuf,
    pub kind: ScanErrorKind,
    pub message: String,
}
```

### 4.5 Scan Result & Tree Model (`model.rs`)

```rust
use std::path::PathBuf;
use crate::{config::SizeMetric, error::ScanErrorRecord};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileEntry {
    pub path: PathBuf,
    pub apparent_size: u64,
    pub allocated_size: u64,
    pub is_deduplicated_hardlink: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DirSummary {
    pub path: PathBuf,
    pub depth: usize,
    pub apparent_size: u64,
    pub allocated_size: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub symlink_count: u64,
    pub error_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DirNode {
    pub summary: DirSummary,
    pub children: Vec<DirNode>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScanReport {
    pub schema_version: u32,
    pub root_path: PathBuf,
    pub size_metric: SizeMetric,
    pub duration_ms: u64,
    pub root: DirNode,
    pub top_directories: Vec<DirSummary>,
    pub top_files: Vec<FileEntry>,
    pub errors: Vec<ScanErrorRecord>,
    /// Additive v1 field (DG-019): mounts intentionally excluded by mount policy or `-x`.
    #[serde(default)]
    pub excluded_mounts: Vec<ExcludedMountRecord>,
    /// Additive v1 field (DG-019): mount-table availability and explicit virtual root indicator.
    #[serde(default)]
    pub mount_discovery: MountDiscoverySummary,
    /// Additive v1 field (DG-021): deterministic, non-overlapping storage intelligence findings.
    #[serde(default)]
    pub insights: Vec<StorageFinding>,
}
```

### 4.6 Mount-Aware Traversal Contract (`mounts.rs`, `DG-019`, `ADR-007`)

To uphold `unsafe_code = "forbid"` and zero unapproved dependencies while remaining portable in tests:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MountClass {
    Local,
    VirtualDevice,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MountInfo {
    pub mount_point: PathBuf,
    pub fs_type: String,
    pub device_id: Option<u64>,
    pub source: Option<String>,
    pub class: MountClass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MountExclusionReason {
    VirtualFilesystem,
    OneFileSystem,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExcludedMountRecord {
    pub path: PathBuf,
    pub fs_type: Option<String>,
    pub reason: MountExclusionReason,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MountDiscoveryStatus {
    Available,
    #[default]
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct RootMountInfo {
    pub mount_point: Option<PathBuf>,
    pub fs_type: Option<String>,
    pub class: MountClass,
    pub is_virtual_view: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct MountDiscoverySummary {
    pub status: MountDiscoveryStatus,
    pub message: Option<String>,
    pub root_mount: Option<RootMountInfo>,
}

pub trait MountProvider: Send + Sync {
    fn discover_mounts(&self) -> Result<Vec<MountInfo>, String>;
}
```

### 4.7 Deterministic Storage Intelligence Contract (`insights/`, `DG-021`–`DG-024`, `ADR-008`)

`DG-021` establishes these shared types and traits so `DG-022`, `DG-023`, and `DG-024` can execute in parallel without schema drift, and `DG-025` can render any registered classifier generically:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingCategory {
    RegenerableCache,
    StagedUpdate,
    PotentialOrphanedAppData,
    OptionalAppData,
    DeveloperEnvironment,
    DownloadedAiModel,
    ProtectedOrAppDependency,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingConfidence {
    High,
    Medium,
    Low,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReclaimabilityKind {
    LikelyRegenerable,
    ConditionalManualReview,
    SharedOrUncertain,
    DoNotAssumeReclaimable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchGranularity {
    File,
    Directory,
    Bundle,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MeasuredSize {
    pub allocated_size: u64,
    pub apparent_size: u64,
    pub file_count: u64,
    pub has_scan_errors: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FindingEvidence {
    pub label: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ActionGuidance {
    pub recommendation: String,
    pub consequences: String,
    #[serde(default)]
    pub caveats: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_workflow: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StorageFinding {
    pub id: String,
    pub rule_id: String,
    pub rule_version: u32,
    pub category: FindingCategory,
    pub confidence: FindingConfidence,
    pub reclaimability: ReclaimabilityKind,
    pub granularity: MatchGranularity,
    pub path: PathBuf,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    pub explanation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured_size: Option<MeasuredSize>,
    pub size_note: String,
    pub evidence: Vec<FindingEvidence>,
    pub guidance: ActionGuidance,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppPresence {
    Detected {
        locations: Vec<PathBuf>,
        searched_locations: Vec<PathBuf>,
    },
    NotFoundInSearchedLocations {
        searched_locations: Vec<PathBuf>,
    },
    Unknown {
        reason: String,
        searched_locations: Vec<PathBuf>,
    },
}

pub trait AppPresenceProvider: Send + Sync {
    fn check_app_presence(&self, app_bundle_names: &[&str]) -> AppPresence;
}

pub trait StorageRule: Send + Sync {
    fn rule_id(&self) -> &'static str;
    fn rule_version(&self) -> u32;
    fn priority(&self) -> u16;
    /// If true, child findings strictly nested beneath a match from this rule are suppressed
    /// so container bundles never double-count or separately recommend sub-components.
    fn owns_subtree(&self) -> bool { true }
    fn evaluate_dir(&self, ctx: &ClassificationContext, dir: &DirSummary) -> Option<StorageFinding> { None }
    fn evaluate_file(&self, ctx: &ClassificationContext, file: &FileEntry) -> Option<StorageFinding> { None }
}
```

---

## 5. Resolutions to Key Architectural Questions

Each of the charter's architectural questions is resolved below and documented in dedicated ADRs under `docs/decisions/`:

| Question | Architectural Resolution | Reference |
|---|---|---|
| **1. Workspace structure: Multi-crate vs single crate?** | Start with a **2-crate workspace** (`diskgoblin-core`, `diskgoblin-cli`). Defer `diskgoblin-desktop` until Milestone `M3`. Enforces strict library/CLI separation from day one without premature GUI dependencies. | [ADR-001](decisions/001-workspace-structure.md) |
| **2. Logical vs allocated disk size?** | Track **both** `allocated_size` and `apparent_size` on every node. Default to `SizeMetric::Allocated` on Unix (`blocks * 512`), with `--apparent-size` flag for logical bytes. Distinguish measured allocated bytes from guaranteed reclaimable space (`DG-020`). | [ADR-002](decisions/002-size-metrics-and-hardlinks.md) |
| **3. Hard link counting?** | Deduplicate hard links (`nlink > 1`) per scan using a `(dev, ino)` `HashSet`. Count byte size on first encounter; subsequent links contribute `0` to directory byte rollups and are flagged `is_deduplicated_hardlink: true`. | [ADR-002](decisions/002-size-metrics-and-hardlinks.md) |
| **4. Symlinks & mount boundaries?** | Always use `symlink_metadata` (`lstat`). Never traverse into symlink targets. Support `--one-file-system` (`-x`) by comparing `entry.dev == root.dev`, and exclude virtual device mounts (`devicefs`) by default via `MountProvider`. | [ADR-003](decisions/003-symlinks-mounts-and-errors.md), [ADR-007](decisions/007-mount-aware-traversal-and-virtual-mounts.md) |
| **5. Partial failure representation?** | Separate `FatalScanError` (root unreadable/cancelled) from `ScanErrorRecord` (child entry unreadable) and `ExcludedMountRecord` (intentional scope exclusion). Roll up `error_count` bottom-up across `DirSummary` nodes. | [ADR-003](decisions/003-symlinks-mounts-and-errors.md), [ADR-007](decisions/007-mount-aware-traversal-and-virtual-mounts.md) |
| **6. Streaming vs complete result tree?** | Hybrid: stream throttled `ScanProgress` updates via `ProgressSink` during traversal while building an arena/post-order aggregated `ScanReport` (containing bounded-depth `DirNode` tree + bounded `BinaryHeap` top-N files/dirs + bounded streaming `InsightCollector`). | [ADR-004](decisions/004-result-model-and-streaming.md), [ADR-008](decisions/008-deterministic-storage-intelligence-and-reclaimability.md) |
| **7. Parallel traversal vs SSD contention?** | Implement a rock-solid sequential scanner in `M1`. In `M2`, benchmark bounded `rayon` pools (`1, 2, 4, 8` threads) and replay canonical depth-first events so sequential and parallel outputs (including `excluded_mounts` and `insights`) are byte-for-byte identical. | [ADR-005](decisions/005-traversal-and-concurrency.md) |
| **8. CLI & Desktop sharing + Visualization?** | `diskgoblin-desktop` links `diskgoblin-core` directly (Tauri 2) and supports `--ui` localhost HTTP bridge + native macOS WKWebView bundle, rendering a React + `d3-hierarchy` treemap. | [ADR-006](decisions/006-desktop-and-visualization.md) |
| **9. Virtual device mounts (`DeviceFS`)?** | Discover mounts via safe, `unsafe`-free injectable `MountProvider` (`/sbin/mount` on macOS, `/proc/self/mountinfo` on Linux); exclude `devicefs` by default before traversal; report scope exclusions separately from errors; banner explicit virtual roots. | [ADR-007](decisions/007-mount-aware-traversal-and-virtual-mounts.md) |
| **10. Actionable storage intelligence?** | Deterministic, offline, read-only rule registry in `diskgoblin-core::insights` with zero LLM/deletion capabilities, strict separation of measured bytes vs. reclaimable expectations, non-overlapping subtree ownership, and HITL design approval gate for `DG-025`. | [ADR-008](decisions/008-deterministic-storage-intelligence-and-reclaimability.md) |

> **Historical Issue Numbering Note:** Pull Requests `#40` (`feat/DG-019-unified-ui-modes`) and `#41` (`feat/DG-020-dark-redesign`) were uncatalogued visual UI polish branches merged prior to creating Milestone `M5` GitHub issues `#44`–`#50`. For all backlog specs (`docs/backlog/DG-019-*.md` through `DG-025-*.md`) and autonomous agent runs, **GitHub issues `#44`–`#50` are the authoritative `DG-019`–`DG-025` specifications**, using distinct branch slugs (e.g., `fix/DG-019-mount-aware-scans`, `research/DG-020-apfs-reclaimable-semantics`).

---

## 6. Performance Targets

| Metric | Target (`M1` Sequential Baseline) | Target (`M2` Optimized / Parallel) |
|---|---|---|
| **Synthetic Fixture (100,000 files, 5,000 dirs, warm cache)** | `< 800 ms` on Apple Silicon macOS | `< 300 ms` on Apple Silicon macOS |
| **Memory Footprint (1,000,000 files, `--max-depth 3`, `--top 20`)** | `< 150 MiB` peak RSS (by not retaining full `FileEntry` structs beyond top-N heap) | `< 150 MiB` peak RSS |
| **Cancellation Latency (`SIGINT` / CancelToken)** | `< 100 ms` to stop traversal | `< 100 ms` to stop all worker threads |
| **Progress Update Overhead** | Throttled to ≤ 20 Hz (`50 ms` minimum interval) | Lock-free atomic counters sampled at ≤ 20 Hz |

### Crucial Memory Optimization: O(D + K) File Retention
A naive scanner stores every `FileEntry` in memory (`O(F)` where `F` can be millions of files), causing multi-gigabyte RAM spikes.
`diskgoblin-core` avoids this:
1. Individual files are **immediately aggregated** into their parent directory's running totals (`allocated_size`, `apparent_size`, `file_count`) and tested against a bounded min-heap of size `K = options.top_n` (`BinaryHeap<Reverse<RankedFile>>`).
2. Only directory nodes (`O(D)`) and the top `K` largest files (`O(K)`) are retained in memory.
3. For deterministic tie-breaking, when two files or directories have equal byte size, they are ordered lexicographically by `path` ascending.
