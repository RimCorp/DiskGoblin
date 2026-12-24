# DG-022: Identify potentially orphaned application support data

- **GitHub Issue:** `#47`
- **Milestone:** M5 — Storage Accuracy & Intelligence
- **Execution Wave:** M5 Wave 3 (parallel with `DG-023` and `DG-024`)
- **Suggested Branch / Worktree:** `feat/DG-022-orphaned-app-support` (`.worktrees/DG-022`)
- **Type:** feature
- **Priority:** P2
- **Complexity Estimate:** M (60–90 minutes)
- **Risk:** Medium

## Objective
Extend the `DG-021` storage classification engine to identify potentially orphaned application support data—starting with **Claude Desktop / Cowork VM bundles**—backed by an injectable, read-only application-presence evidence provider that clearly distinguishes detected installation, not found in searched locations, and unknown/inaccessible evidence.

## Context
- macOS application uninstalls (dragging `.app` to Trash) often leave multi-gigabyte VM bundles under `~/Library/Application Support/Claude/vm_bundles/...` intact.
- However, absence from `/Applications` is **evidence, not proof** that data is unused—users may install apps in custom paths or external volumes.
- Follow [`ADR-008`](../decisions/008-deterministic-storage-intelligence-and-reclaimability.md) and [`docs/insights-rule-authoring.md`](../insights-rule-authoring.md).
- Designed for **parallel execution** alongside `DG-023` and `DG-024` using strictly disjoint module files.

## Scope
- `crates/diskgoblin-core/src/insights/app_presence.rs` (new):
  - Implement `SystemAppPresenceProvider` (implementing `AppPresenceProvider` from `insights/context.rs`) checking documented standard locations using strictly read-only `symlink_metadata` (e.g., `/Applications/<Name>.app`, `~/Applications/<Name>.app`, or injected search directories in tests).
  - Return `AppPresence::Detected { locations, searched_locations }`, `AppPresence::NotFoundInSearchedLocations { searched_locations }`, or `AppPresence::Unknown { reason, searched_locations }` when search locations are inaccessible or unsupported.
  - Wire `SystemAppPresenceProvider` as the default provider in `insights/context.rs` / `insights/mod.rs` (with injectable override for deterministic tests).
- `crates/diskgoblin-core/src/insights/rules/orphaned_apps.rs` (new):
  - Implement anchored rule(s) matching Claude Cowork VM bundle directories under `Library/Application Support/Claude/vm_bundles/<bundle>` (or `Library/Application Support/Claude/vm_bundles` when bundles sit directly inside), setting `owns_subtree = true` and `granularity = MatchGranularity::Bundle`.
  - Aggregate at the **VM bundle level** (noting system disk and session-data disk presence in `evidence` if detected inside the bundle without separately recommending deletion of individual disk files).
  - Conditional classification based on `AppPresence`:
    - `Detected`: `FindingCategory::OptionalAppData`, `FindingConfidence::High`, `ReclaimabilityKind::ConditionalManualReview` — labeled as optional Claude Desktop/Cowork feature data, **not** orphaned.
    - `NotFoundInSearchedLocations`: `FindingCategory::PotentialOrphanedAppData`, `FindingConfidence::Medium`, `ReclaimabilityKind::ConditionalManualReview` — labeled as **potential orphan requiring manual review**, explicitly disclosing which application paths were searched.
    - `Unknown`: `FindingCategory::OptionalAppData` (or unknown status), `FindingConfidence::Unknown`, `ReclaimabilityKind::DoNotAssumeReclaimable` — **never** marked as a confirmed orphan!
  - Guidance must explain: why VM disks survive uninstallation, potential loss of local Cowork session data, need to quit the app before making manual changes, possible re-download/recreation on future use, and that measured allocated bytes are not guaranteed reclaimable space.
  - **Explicit negative protection:** Never match Claude Code CLI configuration/data (`~/.claude`, `~/.claude.json`), unrelated user folders, or arbitrary directories named `vm_bundles`.
- `crates/diskgoblin-core/src/insights/rules/mod.rs`:
  - Register `orphaned_apps` rule(s) in `default_rules()` (minimal 1–2 line touchpoint).
- Tests (`crates/diskgoblin-core/tests/insights_orphaned_apps_test.rs`, new):
  - Synthetic fixtures covering: present app, missing app in searched locations, inaccessible/unknown app-presence status, nested VM system/session disks (no double counting), Claude CLI negative fixture (`~/.claude`), arbitrary similarly named files negative fixture, exclusion compatibility, and sequential == parallel equivalence.
- Documentation updates in `docs/insights-rule-authoring.md` (if needed) or rule catalog notes.

## Out of scope
- Actual uninstallation, file deletion, process termination, or app launching.
- Classifying or touching Claude Code CLI data (`~/.claude`).
- Global inventory of every installed application or scanning arbitrary user files for content.
- Modifying `insights/model.rs` schema or building custom UI layouts (`DG-021`'s generic inspector/CLI/JSON already render `FindingCategory::PotentialOrphanedAppData` and `OptionalAppData`).
- Modifying `insights/rules/developer.rs` (`DG-023`) or `insights/rules/ai_models.rs` (`DG-024`).

## Dependencies
- `DG-021` (`#46`) merged to `main`.

## Acceptance criteria
- [ ] Synthetic fixtures cleanly distinguish a detected app (`OptionalAppData`), an app absent from searched locations (`PotentialOrphanedAppData` with searched-location disclosure), and unknown/inaccessible presence (`Confidence::Unknown`, never marked as confirmed orphan).
- [ ] Claude Cowork VM bundle is grouped at bundle granularity (`owns_subtree = true`) with evidence, measured size, recommendation, caveats (stop app first, possible re-download), and local session-data loss warning; individual disk files inside the bundle are not recommended separately.
- [ ] Claude CLI configuration (`~/.claude`) and ordinary similarly named directories/files do not match; no executable cleanup command is invoked.
- [ ] CLI, JSON, and Desktop inspector automatically present consistent category, confidence, evidence, measured size, and conditional recommendation with zero guarantee of reclaimable bytes.
- [ ] Tests prove deterministic matching, non-overlapping nested grouping, compatibility with mount exclusions, and sequential == parallel equivalence without touching the host's `/Applications`.

## Verification
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo test --manifest-path apps/diskgoblin-desktop/src-tauri/Cargo.toml
```

## Definition of done
- All tests and lint checks pass with zero warnings and strictly disjoint Wave 3 scope.
- PR opened linking `#47` (`DG-022`) with the standard Agent Implementation Report.
