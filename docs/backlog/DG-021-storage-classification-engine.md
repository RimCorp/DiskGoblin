# DG-021: Introduce deterministic storage classification with cache recommendations

- **GitHub Issue:** `#46`
- **Milestone:** M5 — Storage Accuracy & Intelligence
- **Execution Wave:** M5 Wave 2 (Foundation Gate — unlocks parallel Wave 3 classifiers `DG-022`–`DG-024` and `DG-025` HITL design)
- **Suggested Branch / Worktree:** `feat/DG-021-storage-classification-engine` (`.worktrees/DG-021`)
- **Type:** feature
- **Priority:** P1
- **Complexity Estimate:** L (90–120 minutes)
- **Risk:** Medium

## Objective
Build DiskGoblin's deterministic, offline, read-only storage classification engine (`diskgoblin-core::insights`) and deliver the first three end-to-end cache insight families (Raspberry Pi Imager `lastdownload.cache`, GoogleUpdater `crx_cache`, and Sparkle staged update caches) across core, versioned JSON, CLI, and minimal desktop inspector presentation—establishing the frozen shared interfaces for `DG-022`, `DG-023`, `DG-024`, and `DG-025`.

## Context
- DiskGoblin currently reports byte sizes and paths without explaining *why* a directory exists or *what happens* if a user considers removing it.
- Follow [`ADR-001`](../decisions/001-workspace-structure.md), [`ADR-002`](../decisions/002-size-metrics-and-hardlinks.md), [`ADR-003`](../decisions/003-symlinks-mounts-and-errors.md), [`ADR-004`](../decisions/004-result-model-and-streaming.md), [`ADR-005`](../decisions/005-traversal-and-concurrency.md), [`ADR-007`](../decisions/007-mount-aware-traversal-and-virtual-mounts.md), and [`ADR-008`](../decisions/008-deterministic-storage-intelligence-and-reclaimability.md).
- Incorporate finalized allocated-vs-reclaimable terminology caveats from `DG-020` if merged prior to dispatch.
- **Hard Guardrails:** Strictly local-first, offline, deterministic, and read-only. Zero LLMs, zero network calls, zero deletion/execution capabilities, zero `unsafe`, zero new dependencies.

## Scope
- `crates/diskgoblin-core/src/insights/model.rs` (new):
  - Implement exact frozen types from [`docs/architecture.md` §4.7](../architecture.md) and [`ADR-008`](../decisions/008-deterministic-storage-intelligence-and-reclaimability.md): `FindingCategory`, `FindingConfidence`, `ReclaimabilityKind`, `MatchGranularity`, `MeasuredSize`, `FindingEvidence`, `ActionGuidance`, `StorageFinding`.
- `crates/diskgoblin-core/src/insights/context.rs` (new):
  - Implement `ClassificationContext` (scan root, optional user-home anchor detection for both real macOS/Unix home scans and synthetic `TempDir` fixtures, normalized anchored relative path matching helpers, safe `read_bounded_metadata_file(path, max_bytes)` rejecting symlinks via `symlink_metadata`, and the injectable `AppPresence` / `AppPresenceProvider` trait contract with a default no-op/unavailable stub ready for `DG-022`).
- `crates/diskgoblin-core/src/insights/rules/mod.rs` (new):
  - Define `StorageRule` trait (`rule_id`, `rule_version`, `priority`, `owns_subtree`, `evaluate_dir`, `evaluate_file`) and `default_rules()` registration function.
- `crates/diskgoblin-core/src/insights/rules/caches.rs` (new):
  - Implement 3 narrowly scoped, anchored, versioned rules with distinct explanations, evidence, consequences, and caveats:
    1. **Raspberry Pi Imager download cache:** Anchored to `Library/Caches/Raspberry Pi/Imager/lastdownload.cache` (macOS) and `.cache/Raspberry Pi/Imager/lastdownload.cache` (Linux/XDG). Explains OS image will need to be re-downloaded on next flash.
    2. **GoogleUpdater CRX package cache:** Anchored to `Library/Application Support/Google/GoogleUpdater/crx_cache` (and versioned subdir under `GoogleUpdater/<ver>/crx_cache` if documented). Explains cached update packages regenerate on next update check.
    3. **Sparkle staged update cache:** Anchored to `Library/Caches/org.sparkle-project.Sparkle` and `Library/Caches/<bundle_id>/org.sparkle-project.Sparkle` (plus `PersistentDownloads` inside Sparkle cache). Explicitly advises only considering cleanup when the app/updater is idle; **never** matches installed `Sparkle.framework` binaries or arbitrary directories named `Sparkle`.
- `crates/diskgoblin-core/src/insights/mod.rs` (new):
  - Implement `RuleRegistry` and streaming `InsightCollector` invoked inside `aggregator::scan` (retaining only matched candidates `O(M)`—never retaining all files `O(F)`).
  - Deterministic precedence (`(priority, Reverse(rule_id))`), strict non-overlapping subtree suppression (`owns_subtree`), deterministic final sorting (descending selected metric size, unknown last, then ascending `path`, then ascending `rule_id`), and automatic suppression of host cleanup findings when `mount_discovery.root_mount.is_virtual_view == true`.
- `crates/diskgoblin-core/src/{aggregator.rs,model.rs,lib.rs}`:
  - Wire `InsightCollector` into `aggregator::scan` (works identically for sequential and parallel engines and captures findings even deeper than `options.max_depth`).
  - Add `#[serde(default)] pub insights: Vec<StorageFinding>` to `ScanReport` (preserving `REPORT_SCHEMA_VERSION = 1`).
  - Re-export `insights` public types from `lib.rs`.
- `crates/diskgoblin-cli/src/render.rs` and `crates/diskgoblin-cli/tests/cli_integration.rs`:
  - Render a concise, generic `Storage Insights` section in human CLI output when `!report.insights.is_empty()` showing measured size (in active metric), category, confidence, path, title, recommendation, consequences, and explicit non-guarantee-of-reclamation language.
- `apps/diskgoblin-desktop/src/{types/scan.ts,lib/ipc.ts,App.tsx}` and Vitest tests:
  - Mirror `StorageFinding` and enums in TypeScript types and mock report fixtures.
  - Display relevant finding metadata (category, confidence, explanation, recommendation, consequences, size note) in the existing selected-item inspector when the selected path matches a finding (and show neutral unclassified state when no finding matches). Do **not** build the full dashboard (`DG-025`).
- Documentation: `docs/insights-rule-authoring.md` (new concise guide explaining how to add, anchor, version, and test a new `StorageRule` without modifying scanner traversal or UI code).
- Tests: positive/negative synthetic fixtures for all 3 rules, nested/duplicate precedence & non-overlapping totals tests, virtual-mount exclusion interaction tests, sequential == parallel equivalence tests, read-only / zero-mutation verification, and JSON v1 backward-compatibility tests.

## Out of scope
- Automatic deletion, shell command execution, cloud/LLM inference, collecting file contents or telemetry, network rule updates.
- Full Storage Insights Dashboard (`DG-025` — gated on HITL design approval).
- Application lifecycle/running-process checks.
- Orphaned app support rules (`DG-022`), Xcode/developer rules (`DG-023`), and AI model rules (`DG-024`).

## Dependencies
- `DG-019` (`#44`) merged to `main` (ensures virtual mounts are excluded before classification and explicit virtual roots are flagged).
- Informed by `DG-020` (`#45`) terminology recommendations if available.

## Acceptance criteria
- [ ] Synthetic fixtures produce accurately attributed findings for Raspberry Pi Imager `lastdownload.cache`, GoogleUpdater `crx_cache`, and Sparkle staged updates with distinct explanations, consequences, and caveats; arbitrary similarly named files and installed `Sparkle.framework` binaries do not match.
- [ ] Rule precedence, confidence, and subtree grouping are deterministic; duplicate or nested matches never inflate aggregate sizes or recommend overlapping cleanup twice.
- [ ] Findings respect scan scope, active `SizeMetric`, and hard-link deduplication, explicitly distinguish measured allocated bytes from guaranteed reclaimable space, and never surface excluded virtual mounts or explicit virtual roots as host cleanup candidates.
- [ ] Findings match even when deeper than `options.max_depth`, without retaining all scanned files in memory (`O(D + K + M)`).
- [ ] CLI human output and versioned JSON (`schema_version = 1`, additive) surface findings; desktop selected-item inspector renders matching finding metadata through the live transport and handles unclassified items neutrally.
- [ ] Rules can be added in new modules under `insights/rules/` without modifying scanner traversal or presentation code; `docs/insights-rule-authoring.md` documents how to author and test rules.
- [ ] Sequential and parallel scans produce identical `ScanReport::insights`; existing cancellation, permission handling, top-N, and memory tests remain green.
- [ ] Read-only integration tests prove zero user-file mutations and zero network access.

## Verification
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo test --manifest-path apps/diskgoblin-desktop/src-tauri/Cargo.toml
cd apps/diskgoblin-desktop && npm test -- --run && npm run build
```

## Definition of done
- Frozen `insights` contract verified and green across Rust and Desktop test suites.
- PR opened linking `#46` (`DG-021`) with the standard Agent Implementation Report; merging unlocks Wave 3 (`DG-022`, `DG-023`, `DG-024`, and `DG-025` HITL design proposal).
