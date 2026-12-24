# DG-025: Design and implement an actionable storage insights dashboard

- **GitHub Issue:** `#50`
- **Milestone:** M5 — Storage Accuracy & Intelligence
- **Execution Wave:** M5 Wave 4 (**BLOCKED** pending `DG-021` merge + Explicit Human Design Approval)
- **Suggested Branch / Worktree:** `feat/DG-025-storage-insights-dashboard` (`.worktrees/DG-025`) — **DO NOT DISPATCH UNTIL HITL GATE CLEARED**
- **Type:** feature
- **Priority:** P2
- **Complexity Estimate:** L (90–120 minutes)
- **Risk:** Medium
- **Current Gate Status:** `status:blocked`, `agent:escalated` (HITL Design Approval Required)

## Objective
Make DiskGoblin's deterministic storage findings (`ScanReport::insights`) discoverable and actionable in the existing dark desktop workspace without replacing or regressing the immediate-child treemap, ranked-item workflow, or read-only safety guarantees.

## Mandatory Design Gate (HITL — Must Complete Before Implementation)
Before any implementation worktree is dispatched and before removing `status:blocked` / `agent:escalated` on GitHub `#50`:
1. `DG-021` (`#46`) must be merged to `main` so the live `ScanReport::insights` payload and TypeScript types are finalized.
2. The Architect must author a bounded UI proposal document (e.g., `docs/design/storage-insights-dashboard-plan.md`) using **synthetic findings** covering:
   - Exact placement within the existing dark workspace (`#181C1B` / `#232927` / `#C4E878` palette from `docs/design/dark-redesign-plan.md`) without redesigning the entire app.
   - Grouping by `FindingCategory` and sorting/filtering controls.
   - Selection synchronization and path navigation to the existing treemap, breadcrumb, ranked table, and bottom inspector (including clean handling of findings deeper than current view or outside `top_files`).
   - Visual treatment of `FindingConfidence` (`high`, `medium`, `low`, `unknown`), `ReclaimabilityKind`, empty states, partial-error findings (`has_scan_errors`), and excluded virtual mounts (`report.excluded_mounts` / `is_virtual_view`).
   - Exact copy and terminology distinguishing **measured allocated/apparent bytes** from **guaranteed reclaimable space** (aligned with `DG-020` and `ADR-008`, with zero fake reclaimable totals).
   - Keyboard navigation, accessibility landmarks/ARIA roles, and responsive behavior at `1440×900` and `1100×720`.
3. Obtain **explicit human design approval**. Implement strictly the approved design.

## Scope (Post-Approval Only)
- `apps/diskgoblin-desktop/src/components/` (new insights view/panel component + bounded integration into `App.tsx` / `TopItemsPanel.tsx` / inspector per approved design).
- `apps/diskgoblin-desktop/src/lib/ipc.ts` and `apps/diskgoblin-desktop/src/types/scan.ts`:
  - Enrich synthetic mock scan reports with representative multi-category findings (plus empty/unknown/excluded-mount fixtures) for browser preview and deterministic Vitest coverage.
  - Reuse `ScanReport::insights` directly—**zero** client-side rule duplication.
- `apps/diskgoblin-desktop/src/components/__tests__/` and `apps/diskgoblin-desktop/src/style.css`:
  - Fixture-driven Vitest tests covering category grouping, non-overlapping totals, sort/filter controls, active `Allocated`/`Apparent` metric switch, finding selection & path navigation, empty/partial/unknown/excluded-mount/error states, accessibility semantics, and existing transport compatibility.
- Narrowly scoped core or transport adjustments only if explicitly approved during the HITL design gate.
- Documentation updates (`docs/design/storage-insights-dashboard-plan.md` + manual packaged macOS smoke-test notes).

## Out of scope
- Any delete, clean, uninstall, or shell-execution buttons that mutate the filesystem.
- Automatic cleanup, chatbots, cloud/LLM calls, or telemetry.
- Rewriting React/Vite or replacing the native macOS WKWebView / Tauri host.
- Changing core scan byte accounting or requiring `DG-022`/`DG-023`/`DG-024` before initial delivery.
- Adding new npm or Cargo dependencies without explicit approval.

## Dependencies
- **Blocking:** `DG-021` (`#46`) merged to `main`.
- **Blocking:** Explicit Human Design Approval (HITL gate above).
- **Non-blocking enrichments:** `DG-022` (`#47`), `DG-023` (`#48`), `DG-024` (`#49`) enrich the rendered findings automatically via the shared `StorageFinding` contract.

## Acceptance criteria
- [ ] Bounded UI design proposal with synthetic findings is explicitly approved by human before implementation begins; implementation matches the approved scope.
- [ ] `DG-021` cache findings (and any subsequently registered classifiers from `DG-022`–`DG-024`) appear automatically in an accessible, grouped, sortable/filterable view using the active `Allocated`/`Apparent` metric with no bespoke per-app layout code.
- [ ] Selecting a finding displays its evidence, explanation, recommendation, consequences, and caveats, and navigates/selects the relevant path where supported—with no misleading actions for nonexistent, aggregate, or excluded paths.
- [ ] Empty, partial (`has_scan_errors`), unknown-confidence, excluded-virtual-mount, and scan-error states are clearly distinguishable; no fake "guaranteed reclaimable total" is shown.
- [ ] Existing scan progress, cancellation, treemap drill-down, ranked items, bottom inspector, `Reveal in Finder`, and `Allocated`/`Apparent` toggle remain intact; keyboard navigation and compact window widths (`1100×720`) are verified.
- [ ] Fixture-driven Vitest tests verify non-overlapping aggregation, selection, filtering/sorting, metric switching, accessibility semantics, and existing HTTP/Tauri transports; manual packaged macOS smoke test is documented.
- [ ] All UI actions remain strictly read-only with zero new network access.

## Verification
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo test --manifest-path apps/diskgoblin-desktop/src-tauri/Cargo.toml
cd apps/diskgoblin-desktop && npm test -- --run && npm run build
```

## Definition of done
- HITL design approval recorded, all Rust and frontend checks pass, manual packaged macOS smoke test documented.
- PR opened linking `#50` (`DG-025`) with the standard Agent Implementation Report.
