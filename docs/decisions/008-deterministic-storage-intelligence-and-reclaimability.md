# ADR-008: Deterministic Read-Only Storage Intelligence and Reclaimability Semantics

- **Status:** Accepted
- **Date:** 2026-12-24
- **Deciders:** Principal Architect, Product Owner
- **Related:** [ADR-001](001-workspace-structure.md), [ADR-002](002-size-metrics-and-hardlinks.md), [ADR-003](003-symlinks-mounts-and-errors.md), [ADR-004](004-result-model-and-streaming.md), [ADR-005](005-traversal-and-concurrency.md), [ADR-007](007-mount-aware-traversal-and-virtual-mounts.md)

## Context

DiskGoblin accurately measures directory and file byte usage (`allocated_size` and `apparent_size`), but users still have to manually investigate opaque macOS/Unix application folders (such as `lastdownload.cache`, `crx_cache`, Sparkle update caches, Claude Cowork VM bundles, Xcode CoreSimulator device trees, and local AI model stores) to understand **why** storage is occupied and **what consequences** removing it would carry.

To add storage intelligence without violating DiskGoblin's core product and safety principles, we must resolve five architectural questions before dispatching `DG-021` through `DG-025`:
1. **Deterministic offline rules vs. LLM/heuristics:** How are findings produced?
2. **Measured bytes vs. reclaimable space:** How do we prevent misleading "free X GiB" claims on APFS (`DG-020`) or shared blob stores (`DG-024`)?
3. **Memory & equivalence bounds:** How do we classify deep paths (below `--max-depth`) without retaining `O(F)` files in memory (`ADR-004`) or diverging between sequential and parallel engines (`ADR-005`)?
4. **Shared contracts for parallel rule development:** How do `DG-022`, `DG-023`, and `DG-024` execute in parallel after `DG-021` without schema churn or merge conflicts?
5. **UI governance:** How do we integrate insights into the dark desktop workspace (`DG-025`) without unapproved redesigns?

## Decision

### 1. Strictly Deterministic, Local-First, Read-Only Engine (`diskgoblin-core::insights`)

- All storage classification lives inside `crates/diskgoblin-core/src/insights/` using a versioned, deterministic, offline rule registry (`RuleRegistry`).
- **Hard Prohibitions:**
  - **No LLM or remote inference:** Zero external API calls, zero model downloads, zero cloud telemetry, zero network rule updates.
  - **No automated deletion or mutation:** Findings provide strictly read-only explanations, trade-offs, caveats, and documented manual workflows/commands as prose. DiskGoblin never executes cleanup commands, kills processes, deletes files, or invokes `simctl` / `rm` / uninstallers.
  - **No speculative filename heuristics:** Rules must match well-scoped, anchored path patterns relative to an explicit user/app-data root (never bare filenames like `lastdownload.cache` or bare extensions like `*.gguf` / `*.safetensors` / `*.bin` anywhere on disk).
  - **Unknown stays unknown:** Unmatched paths remain unclassified and are never presumed safe to remove. Missing/unreadable metadata produces explicit unknown fields rather than guessed labels.

### 2. Strict Distinction Between Measured Bytes and Reclaimable Space

Every `StorageFinding` separates what DiskGoblin **measured** from what the user **might reclaim**:
- `measured_size: Option<MeasuredSize>` records scanned `allocated_size`, `apparent_size`, `file_count`, and `has_scan_errors` (indicating the figure is a lower bound).
- `reclaimability: ReclaimabilityKind` explicitly classifies cleanup expectations:
  - `LikelyRegenerable`: Known regenerable cache/update/build artifact; actual freed disk space still depends on filesystem features (APFS clones, snapshots, purgeable space).
  - `ConditionalManualReview`: Optional feature data, VM bundle, simulator, or downloaded model; requires user review of local data/offline capability trade-offs.
  - `SharedOrUncertain`: Content-addressed/shared blob stores (e.g., Ollama, Hugging Face) or incomplete metadata where removing one reference may not free its logical weight sum.
  - `DoNotAssumeReclaimable`: Installed app dependencies, protected system assets, or ambiguous ownership; not recommended for manual deletion.
- `size_note: String` discloses the concrete caveat (e.g., APFS clone/snapshot caveats informed by `DG-020`, or shared blob deduplication caveats).
- DiskGoblin **never** sums findings into a single "Guaranteed Reclaimable Space" headline metric.

### 3. Streaming Collection (`O(D + K + M)`) & Sequential/Parallel Equivalence

Classification runs **inside `aggregator::scan`** via an `InsightCollector` fed by canonical depth-first `TraversalEvent`s:
- Directory-level and bundle-level rules evaluate on `TraversalEvent::DirectoryFinished`, where exact bottom-up `DirSummary` totals are available for **every** depth (even deeper than `options.max_depth`) without retaining individual files.
- Specific file-level rules (e.g., `lastdownload.cache`) inspect matching `TraversalEvent::Entry` files as they stream past, respecting hard-link deduplication (`!deduplicated`).
- Only matched candidates (`M`, bounded and small) are retained in memory—preserving `ADR-004`'s `O(D + K)` file-retention invariant.
- Because both `scanner::sequential` and `scanner::parallel` feed the exact same canonical depth-first event stream to `aggregator::scan`, sequential and parallel scans are guaranteed to emit **byte-for-byte identical `ScanReport::insights`**.
- **Virtual Mount Safety (`ADR-007`):** Excluded virtual mounts never emit `Entry` events and never reach `InsightCollector`. If `mount_discovery.root_mount.is_virtual_view == true`, host storage classification is skipped so virtual device views never appear as host cleanup candidates.

### 4. Deterministic Precedence & Non-Overlapping Grouping

At `InsightCollector::finalize()`:
1. Every rule declares a stable `rule_id: &'static str`, `rule_version: u32`, and numeric `priority: u16`.
2. **Exact-path collisions:** Highest `(priority, Reverse(rule_id))` wins deterministically.
3. **Subtree ownership / parent-child nesting:** Container rules (e.g., Simulator Device directory, Claude Cowork VM bundle, Superwhisper model bundle) mark `owns_subtree = true`. Any candidate finding whose path is strictly nested inside an owned ancestor finding is suppressed (optionally summarized in parent evidence) so sub-components (Siri/MobileAsset files, individual VM disks, encoder/decoder weights) are never recommended separately and category totals **never double-count** nested paths.
4. Final findings are sorted deterministically by descending selected metric `measured_size` (unknown last), then ascending `path`, then ascending `rule_id`.

### 5. Frozen Shared Interfaces for Wave 3 Parallel Classifiers (`DG-022`, `DG-023`, `DG-024`)

`DG-021` establishes the complete, frozen module structure and shared types in `crates/diskgoblin-core/src/insights/`:
- `insights/mod.rs`: `RuleRegistry`, `InsightCollector`, public exports.
- `insights/model.rs`: `StorageFinding`, `FindingCategory`, `FindingConfidence`, `ReclaimabilityKind`, `MatchGranularity`, `MeasuredSize`, `FindingEvidence`, `ActionGuidance`.
- `insights/context.rs`: `ClassificationContext` (scan root, optional user-root anchor, normalized relative path helpers, safe `read_bounded_metadata_file(path, max_bytes)` that rejects symlinks via `symlink_metadata`, and injectable `AppPresenceProvider` trait returning `AppPresence::{Detected, NotFoundInSearchedLocations, Unknown}`).
- `insights/rules/mod.rs`: `StorageRule` trait + central `default_rules()` registration vector.
- `insights/rules/caches.rs` (`DG-021`): Initial 3 cache rules (Raspberry Pi Imager, GoogleUpdater `crx_cache`, Sparkle staged updates).
- Subsequent Wave 3 issues add disjoint modules with minimal registration touchpoints:
  - `DG-022`: `insights/rules/orphaned_apps.rs` + `insights/app_presence.rs` (system `AppPresenceProvider` implementation).
  - `DG-023`: `insights/rules/developer.rs` + `insights/plist.rs` (zero-dependency bounded XML plist parser; binary/malformed plists degrade cleanly to `Unknown`).
  - `DG-024`: `insights/rules/ai_models.rs` (Superwhisper, Ollama, LM Studio, Hugging Face).

### 6. Additive JSON Schema & Generic Presentation + HITL Gate for `DG-025`

- `ScanReport` adds `#[serde(default)] pub insights: Vec<StorageFinding>` while keeping `REPORT_SCHEMA_VERSION = 1`.
- `DG-021` wires generic category/confidence/reclaimability presentation into CLI human output, JSON output, HTTP/Tauri transports, TypeScript types (`apps/diskgoblin-desktop/src/types/scan.ts`), and minimal selected-item inspector metadata—so Wave 3 rules (`DG-022`–`DG-024`) surface automatically without bespoke per-app UI code.
- **`DG-025` (Storage Insights Dashboard)** remains gated (`status:blocked`, `agent:escalated`) until:
  1. `DG-021` is merged to `main`, AND
  2. The Architect presents a bounded UI design proposal with synthetic findings and obtains **explicit human approval (HITL)**.

## Consequences

### Positive
- Wave 3 classifiers (`DG-022`, `DG-023`, `DG-024`) can be dispatched in parallel worktrees against a frozen, conflict-free interface.
- Preserves DiskGoblin's read-only, offline, zero-`unsafe`, minimal-dependency, deterministic architecture.
- Guarantees no double-counting across nested rules and no misleading "guaranteed reclaimable bytes" claims.

### Negative
- Because `InsightCollector` operates on anchored relative paths rather than scanning arbitrary file contents, non-standard custom install/cache directories won't match built-in rules (intentional: unknown stays unknown rather than risking false-positive advice).
- XML-only bounded plist parsing in `DG-023` degrades binary plists (`bplist00`) to generic simulator findings with `Unknown` metadata unless a future ADR authorizes a binary plist parser dependency.
