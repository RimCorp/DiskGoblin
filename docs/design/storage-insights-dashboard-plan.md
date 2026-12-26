# Storage Insights Dashboard — Approved Bounded UI Design Plan (`DG-025`)

- **GitHub Issue:** `#50` (`DG-025`)
- **Status:** Approved (HITL Design Gate cleared by Product Owner on 2026-12-25)
- **Related:** [ADR-006](../decisions/006-desktop-and-visualization.md), [ADR-007](../decisions/007-mount-aware-traversal-and-virtual-mounts.md), [ADR-008](../decisions/008-deterministic-storage-intelligence-and-reclaimability.md), [ADR-009](../decisions/009-apfs-reclaimable-accounting-recommendation.md), [dark-redesign-plan.md](dark-redesign-plan.md)

---

## 1. Design Constraints & Non-Goals

- **Bounded integration into the existing dark workspace (`#181C1B` / `#232927` / `#C4E878`):** Preserve the working treemap, breadcrumb drill-down, ranked Folders/Files panel, bottom selected-item inspector, `Reveal in Finder`, `MountStatus`, `VirtualRootBanner`, and `ErrorDrawer`. Do **not** redesign the overall application.
- **Strictly read-only & zero client-side rule logic:** Consume `report.insights` (`StorageFinding[]`) directly from `diskgoblin-core`. Never add delete, clean, uninstall, or shell-execution actions, and never duplicate path classification rules in TypeScript.
- **Strict `ADR-009` measurement terminology:**
  - Always label sizes as **`Allocated (measured)`** or **`Logical size`** (matching the active toolbar metric toggle) and finding bytes as **`Measured allocated bytes`** / **`X GiB measured`**.
  - **Prohibited copy:** never display a "Guaranteed Reclaimable Total", "free up", "will free", "reclaimable", or "guaranteed" claim.
  - Unknown/unmatched paths remain unclassified and are never presumed safe to remove.
- **Zero new dependencies:** Implement using existing React 18, TypeScript, CSS, and Vitest tooling. Works identically across Tauri IPC, `--ui` HTTP bridge, and packaged `DiskGoblin.app`.

---

## 2. Placement & Navigation Model

1. **Right-Hand Panel (`TopItemsPanel` → `Folders` | `Files` | `Insights (N)`):**
   - Extend `TopItemsTab` from `"directories" | "files"` to `"directories" | "files" | "insights"`.
   - Keep `Folders` as the default active tab on scan completion so the immediate-child treemap workflow is undisturbed.
   - Show a live finding count badge on the `Insights` tab (`Insights (N)` when `report` exists and `N > 0`, or `Insights` when `0`).
   - Display an explicit scope header inside the panel so **whole-scan** vs. **viewed-folder** scope is never ambiguous:
     - On `Folders` / `Files`: scoped to `viewedFolder`.
     - On `Insights`: explicit header strip `Whole scan · N classified items · Metric: Allocated (measured)` (or `Logical size`), plus a compact caveat line: `Measured allocated bytes are not guaranteed reclaimable space.`
2. **Grouping, Filtering & Sorting (`InsightsPanel` component):**
   - **Category Grouping:** Group findings generically by `FindingCategory` into collapsible sections (`aria-expanded`) with human-readable labels:
     - `regenerable_cache` → `Regenerable caches`
     - `staged_update` → `Staged updates`
     - `potential_orphaned_app_data` → `Potential orphaned app data`
     - `optional_app_data` → `Optional app data`
     - `developer_environment` → `Developer environments`
     - `downloaded_ai_model` → `Downloaded AI models`
     - `protected_or_app_dependency` → `Protected / app dependencies`
   - Newly registered backend classifiers render automatically with zero per-app UI code.
   - Each category header sums only its non-overlapping findings' active metric (`Allocated` or `Apparent`), labeled **`<size> measured`** (never "reclaimable"), and marks `[!] Lower bound` if any finding in the group has `measured_size.has_scan_errors === true`.
   - **Controls (compact wrapping toolbar inside the Insights view):**
     - Category filter dropdown (`All categories` + only categories present in `report.insights`).
     - Confidence / review filter (`All`, `High confidence`, `Likely regenerable`, `Needs review / Uncertain`).
     - Sort selector (`Largest measured` default, `Category`, `Confidence`, `Path`).
   - Toggling the main toolbar's `Allocated` / `Apparent` metric switch immediately recomputes group totals, row sizes, and sort order in memory without rescanning.

---

## 3. Selection, Inspector Synchronization & Path Navigation

- Maintain `selectedFinding: StorageFinding | null` alongside `selectedItem` in `App.tsx` (selecting a finding focuses it in the bottom Inspector; selecting a treemap tile or folder/file row checks whether `report.insights` matches that path).
- **Selected Finding Inspector (bottom inspector bar, expanded cleanly with bounded height & scroll):**
  - Displays: title, owner (if present), category pill, confidence badge (`High`, `Medium`, `Low`, `Unknown`), reclaimability badge (`Likely regenerable`, `Manual review`, `Shared / uncertain`, `Do not assume`), full monospace path, active metric measured size (`Allocated (measured): ...` or `Logical size: ...`), `[!] Lower bound` badge if `has_scan_errors`, `size_note` (`MEASURED_BYTES_CAVEAT` / shared-blob disclosure), explanation, recommendation, consequences, caveats list, evidence key-value list, and optional read-only monospace `manual_workflow` reference (never executed).
- **Path Navigation Actions:**
  - **`Locate in Treemap`:** If the finding's path (or its parent directory for a file finding) resolves inside `report.root` via `findAncestorChain`, zooms `zoomChain` to that directory and selects the corresponding child item when present; if deeper than loaded `max_depth` or not in the tree, disables the button with an explicit explanation (`"Path is outside loaded tree depth"`).
  - **`Reveal in Finder`:** Enabled only for concrete, non-excluded local paths when `is_virtual_view` is false; disabled for virtual views, nonexistent, or aggregate entries.

---

## 4. Edge States (Empty, Partial, Unknown, Excluded Mounts, Virtual Roots)

| State | Required Rendering |
|---|---|
| **No scan yet** | Neutral prompt: `"Run a scan to inspect storage findings alongside the treemap."` |
| **Virtual device root (`is_virtual_view === true`)** | Explicit scope message explaining host storage findings are suppressed for virtual device views (`devicefs`), complementing `VirtualRootBanner`. |
| **Zero matching findings (`insights.length === 0`)** | Preserves treemap workflow with clear message: `"No known storage patterns matched in this scan. Unmatched items remain unclassified and are never presumed safe to remove."` |
| **Excluded mounts (`excluded_mounts.length > 0`)** | Compact non-error scope notice inside Insights header: `"N excluded mount(s) omitted from host findings."` (distinct from `ErrorDrawer`). |
| **Confidence & Unknown badges** | `High` (muted sage), `Medium` (amber `#E1BC79`), `Low` / `Unknown` (neutral slate `#B5BDB7`—never styled as safe/disposable). |
| **Partial scan errors (`has_scan_errors === true`)** | Explicit `[!] Lower bound` indicator on the finding row and inspector. |
| **Zero filtered matches** | Clear `"No findings match the current filter"` message with a `"Reset filters"` button. |

---

## 5. Accessibility & Responsive Verification

- **Keyboard & ARIA:** `role="tablist"` / `role="tab"` (`aria-selected`), collapsible group buttons with `aria-expanded`, `ArrowUp` / `ArrowDown` navigation across visible finding rows, `Enter` / `Space` to select, `Escape` to clear finding selection.
- **Responsive layout:** Verified at `1440×900` and compact `1100×720` (`apps/diskgoblin-desktop/src/style.css`) so filter controls wrap cleanly and the inspector stays scrollable within a bounded max height.
- **Synthetic fixtures (`ipc.ts`):** Enrich `createMockScanReport` with representative non-overlapping findings across multiple categories (cache, potential orphaned app data, developer environment with `has_scan_errors`, AI model with `shared_or_uncertain`) for deterministic Vitest tests and browser preview.
