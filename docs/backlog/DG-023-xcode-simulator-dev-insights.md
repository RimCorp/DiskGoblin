# DG-023: Explain Xcode simulator and developer environment storage

- **GitHub Issue:** `#48`
- **Milestone:** M5 — Storage Accuracy & Intelligence
- **Execution Wave:** M5 Wave 3 (parallel with `DG-022` and `DG-024`)
- **Suggested Branch / Worktree:** `feat/DG-023-xcode-simulator-insights` (`.worktrees/DG-023`)
- **Type:** feature
- **Priority:** P2
- **Complexity Estimate:** L (75–105 minutes)
- **Risk:** Medium

## Objective
Extend the `DG-021` storage classification engine to explain Xcode CoreSimulator devices, simulator runtimes, and Xcode DerivedData storage at environment/simulator granularity—resolving simulator UUIDs to friendly device names via safe bounded read-only `device.plist` inspection so nested Apple system/Siri/MobileAsset folders are attributed to their owning simulator rather than suggested as independent deletions.

## Context
- Real macOS developer scans show multi-gigabyte Siri / on-device ML / MobileAsset folders nested inside `~/Library/Developer/CoreSimulator/Devices/<UUID>/data/...`. Treating those internal assets as independent cleanup candidates is dangerous and confusing.
- CoreSimulator `device.plist` files are standard XML 1.0 plists; a tiny, zero-dependency, bounded XML plist reader keeps `unsafe_code = "forbid"` and avoids adding external crates (`ADR-008`).
- Follow [`ADR-007`](../decisions/007-mount-aware-traversal-and-virtual-mounts.md), [`ADR-008`](../decisions/008-deterministic-storage-intelligence-and-reclaimability.md), and Apple's Xcode component documentation (`https://developer.apple.com/documentation/xcode/downloading-and-installing-additional-xcode-components`).
- Designed for **parallel execution** alongside `DG-022` and `DG-024` using strictly disjoint module files.

## Scope
- `crates/diskgoblin-core/src/insights/plist.rs` (new):
  - Implement a small, zero-dependency, safe bounded XML plist reader (reading at most `64 KiB` via `read_bounded_metadata_file` from `insights/context.rs`, never following symlinks) extracting top-level `<dict>` string/date keys (`name`, `deviceType`, `runtime`, `lastBootedAt`, `UDID`).
  - Handle XML entity decoding (`&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`) cleanly.
  - Missing, unreadable, oversized, binary (`bplist00`), or malformed plists return structured `None`/unknown fields—never panic, never invent names, and never invoke `plutil` or `simctl`.
- `crates/diskgoblin-core/src/insights/rules/developer.rs` (new):
  - Implement narrowly scoped, anchored rules with `owns_subtree = true`:
    1. **CoreSimulator per-device storage:** Anchored to `Library/Developer/CoreSimulator/Devices/<UUID>`. Parses `<UUID>/device.plist` if present to populate friendly name, device type, OS/runtime, and `lastBootedAt` (only if explicitly present in plist). If metadata is missing/malformed, emits a generic simulator identification with UUID + evidence and `FindingConfidence::Medium`/`Unknown` fields. Explains that deleting a simulator loses its local app/test state; documents supported Xcode **Window → Devices and Simulators** and `xcrun simctl delete` workflow strictly as prose (never executed). Explicitly protects nested MobileAsset/Siri/system assets by subtree ownership.
    2. **CoreSimulator runtimes / caches:** Anchored to documented user/system runtime locations (e.g., `Library/Developer/CoreSimulator/Caches/dyld`, `Library/Developer/CoreSimulator/RuntimeImages` or `Library/Developer/CoreSimulator/Images` where present). Distinguishes runtime images (removing prevents targeting that OS until re-downloaded; recommend Xcode **Settings → Components** / `xcrun simctl runtime`) from regenerable dyld caches.
    3. **Xcode DerivedData:** Anchored to `Library/Developer/Xcode/DerivedData` (and optionally per-project subdirectories if desired—pick a single non-overlapping granularity, e.g., `DerivedData` root or per-project child with clear rule ownership so totals never overlap). Categorizes as regenerable build artifacts (`ReclaimabilityKind::LikelyRegenerable`), explaining rebuild-time cost.
  - **Explicit negative protection:** Never classify arbitrary project source directories, arbitrary `DerivedData`-named folders outside `Library/Developer/Xcode/`, or virtual `DeviceFS` mounts (`ADR-007`).
- `crates/diskgoblin-core/src/insights/rules/mod.rs`:
  - Register `developer` rule(s) in `default_rules()` (minimal 1–2 line touchpoint).
- Tests (`crates/diskgoblin-core/tests/insights_developer_test.rs`, new):
  - Synthetic fixtures with multiple iPad/iPhone simulator UUIDs (valid XML `device.plist` with/without `lastBootedAt`, missing plist, malformed/binary plist), nested Siri/MobileAsset files inside a simulator (asserting single simulator-level finding and zero separate asset cleanup suggestions), runtime and DerivedData fixtures, negative project-folder fixtures, injected `DeviceFS` virtual mount exclusion test, and sequential == parallel equivalence (no Xcode or physical device required).

## Out of scope
- Executing `simctl`, erasing/deleting simulators, clearing DerivedData, changing Xcode preferences, downloading components, or invoking privileged commands.
- Adding a third-party plist crate without escalation.
- Classifying arbitrary user project build directories (e.g., `target/`, `build/`).
- Modifying `insights/model.rs`, `insights/rules/orphaned_apps.rs` (`DG-022`), or `insights/rules/ai_models.rs` (`DG-024`).

## Dependencies
- `DG-021` (`#46`) merged to `main`.
- `DG-019` (`#44`, transitive) merged to `main`.

## Acceptance criteria
- [ ] Synthetic simulator fixtures with different UUIDs resolve to distinct human-readable findings displaying friendly name, device type, OS/runtime, and last-used timestamp only when explicitly present in `device.plist`.
- [ ] Missing, unreadable, binary, or malformed `device.plist` fails safely and produces a generic simulator finding with evidence and explicit unknown metadata rather than an invented device name.
- [ ] Nested Apple system / Siri / MobileAsset files inside a simulator directory are attributed to the owning simulator finding (`owns_subtree = true`), never suggested as standalone deletions; virtual `DeviceFS` entries remain excluded.
- [ ] DerivedData, installed runtimes, and per-device simulator state carry distinct explanations, reclaimability caveats, and supported Xcode / `simctl` documentation prose; unrelated project directories are untouched.
- [ ] CLI, JSON, and Desktop inspector expose consistent insights, measured sizes, and caveats with non-overlapping totals and zero file mutations or external command execution.
- [ ] All automated tests run deterministically on synthetic fixtures without Xcode or a connected device; optional manual macOS validation steps are documented in the PR report.

## Verification
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo test --manifest-path apps/diskgoblin-desktop/src-tauri/Cargo.toml
```

## Definition of done
- All tests and lint checks pass with zero warnings and strictly disjoint Wave 3 scope.
- PR opened linking `#48` (`DG-023`) with the standard Agent Implementation Report.
