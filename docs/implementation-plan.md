# DiskGoblin — Implementation Plan

## 1. Delivery Strategy & Milestones

Work is decomposed into **25 bounded, independently verifiable tasks** across 6 milestones (`M0`–`M5`). Every task is sized so an autonomous coding agent (OpenCode or Codex) can complete implementation, unit/integration testing, formatting, and linting in **30–120 minutes** within a single focused pull request.

| Milestone | Name | Objective | Issues |
|---|---|---|---|
| **M0** | **Foundation** | Initialize Cargo workspace, CI pipeline, core domain contracts, and synthetic filesystem fixture builder. | `DG-001` – `DG-003` |
| **M1** | **CLI MVP** | Deliver a complete, deterministic sequential disk analyzer CLI with hard-link deduplication, symlink/mount safety, progress/cancellation, human tables, and JSON output. | `DG-004` – `DG-010` |
| **M2** | **Performance** | Build Criterion benchmark suite, evaluate & implement parallel directory traversal (`jwalk`/`rayon`), and enforce sequential-parallel equivalence via property tests. | `DG-011` – `DG-013` |
| **M3** | **Desktop MVP** | Deliver Tauri 2 desktop application sharing `diskgoblin-core`, with interactive `d3-hierarchy` treemap, drill-down breadcrumbs, and top lists. | `DG-014` – `DG-016` |
| **M4** | **Factory Evaluation** | Implement automated telemetry/metrics aggregator and conduct controlled comparative experiments across agents/models. | `DG-017` – `DG-018` |
| **M5** | **Storage Accuracy & Intelligence** | Eliminate virtual mount double-counting (`DeviceFS`), establish APFS allocated-vs-reclaimable semantics, build the deterministic read-only classification engine + classifiers, and deliver a human-approved insights dashboard. | `DG-019` – `DG-025` (`#44`–`#50`) |

---

## 2. Dependency Graph & Critical Path

```mermaid
flowchart TD
    subgraph M0["M0 — Foundation"]
        DG001["DG-001: Workspace Scaffold & CI"]
        DG002["DG-002: Core Domain Types & Platform Metadata"]
        DG003["DG-003: Synthetic Fixture Builder"]
    end

    subgraph M1["M1 — CLI MVP"]
        DG004["DG-004: Byte Formatting & Display Helpers"]
        DG005["DG-005: Sequential Scanner & Error Collection"]
        DG006["DG-006: Tree Aggregator, Top-N & Hardlink Dedup"]
        DG007["DG-007: CancelToken & Throttled ProgressSink"]
        DG008["DG-008: JSON Schema & Deterministic Serializer"]
        DG009["DG-009: CLI Args, Table Renderer & SIGINT"]
        DG010["DG-010: CLI End-to-End Integration Tests"]
    end

    subgraph M2["M2 — Performance"]
        DG011["DG-011: Criterion Benchmark Harness"]
        DG012["DG-012: Parallel Scanner & Thread Scaling Study"]
        DG013["DG-013: Proptest Equivalence & Memory Bounds"]
    end

    subgraph M3["M3 — Desktop MVP"]
        DG014["DG-014: Tauri 2 Backend & IPC Commands"]
        DG015["DG-015: React Treemap & Drill-Down UI"]
        DG016["DG-016: Desktop Error Drawer & E2E Smoke Tests"]
    end

    subgraph M4["M4 — Factory Evaluation"]
        DG017["DG-017: Factory Telemetry Schema & Analyzer CLI"]
        DG018["DG-018: Comparative Agent Benchmark Execution"]
    end

    DG001 --> DG002
    DG001 --> DG003
    DG002 --> DG004
    DG002 --> DG005
    DG003 --> DG005
    DG005 --> DG006
    DG002 --> DG007
    DG006 --> DG007
    DG006 --> DG008
    DG007 --> DG009
    DG004 --> DG009
    DG008 --> DG009
    DG009 --> DG010
    DG010 --> DG011
    DG011 --> DG012
    DG012 --> DG013
    DG010 --> DG014
    DG014 --> DG015
    DG015 --> DG016
    DG001 --> DG017
    DG013 --> DG018
    DG017 --> DG018
```

### Critical Path to CLI MVP (`M0` -> `M1`)
`DG-001` → `DG-002` (+ `DG-003` in parallel) → `DG-005` → `DG-006` → `DG-007` (+ `DG-008` in parallel) → `DG-009` → `DG-010` (7 sequential waves).

### Parallel Execution Waves for Multi-Agent Worktrees

Tasks are scheduled strictly by DAG wave (an issue is eligible for dispatch **only** when all of its upstream `Dependencies` are merged to `main`):

- **Wave 1 (Foundation Bootstrap — Single Agent):**
  - `DG-001` (Cargo workspace scaffold & CI — must merge before any code task starts).
- **Wave 2 (First Parallel Experiment — Up to 3 Concurrent Worktrees after `DG-001` merges):**
  - **Worktree A:** `DG-002` (Core domain models & platform metadata in `crates/diskgoblin-core/src/{config,error,model,platform}.rs`)
  - **Worktree B:** `DG-003` (Synthetic fixture builder in `crates/diskgoblin-core/src/test_fixtures.rs` + `tests/fixture_builder_test.rs`)
  - **Worktree C (Optional):** `DG-017` (Factory telemetry schema & analyzer tool)
- **Wave 3 (After `DG-002` and `DG-003` merge — 2 Concurrent Worktrees):**
  - **Worktree A:** `DG-004` (Byte formatting helpers in `crates/diskgoblin-core/src/format.rs` — requires `DG-002`)
  - **Worktree B:** `DG-005` (Sequential scanner in `crates/diskgoblin-core/src/scanner/` — requires `DG-002` + `DG-003`)
- **Wave 4 (After `DG-005` merges):**
  - `DG-006` (Tree aggregator, hard-link dedup, and `scan_directory` entry point — requires `DG-005`)
- **Wave 5 (After `DG-006` merges — 2 Concurrent Worktrees):**
  - **Worktree A:** `DG-007` (`CancelToken`, `ProgressSink`, and `scan_directory_with_progress` wiring — requires `DG-002` + `DG-006`)
  - **Worktree B:** `DG-008` (Versioned JSON serializer in `crates/diskgoblin-core/src/json.rs` — requires `DG-006`)
- **Wave 6–7 (CLI Assembly & E2E Verification):**
  - `DG-009` (CLI args, renderer, SIGINT — requires `DG-004`, `DG-007`, `DG-008`) → `DG-010` (CLI E2E integration tests).
- **Wave 8+ (After `DG-010` merges — Milestone Parallelism):**
  - **Milestone `M2` (`DG-011` → `DG-012` → `DG-013`)** and **Milestone `M3` (`DG-014` → `DG-015` → `DG-016`)** can execute concurrently in separate worktrees.

### Milestone `M5` Execution Waves (`DG-019` – `DG-025`, GitHub `#44`–`#50`)

> **Historical Numbering Note:** Uncatalogued UI polish PRs `#40` (`feat/DG-019-unified-ui-modes`) and `#41` (`feat/DG-020-dark-redesign`) predated Milestone `M5`. GitHub issues `#44`–`#50` are the canonical `DG-019`–`DG-025` specs and use distinct branch slugs to avoid Git branch collisions.

```mermaid
flowchart TD
    subgraph M5W1["M5 Wave 1 — Independent Parallel Workstreams"]
        DG019["DG-019 (#44): Mount-Aware Scans"]
        DG020["DG-020 (#45): APFS Allocated vs Reclaimable Study"]
    end
    subgraph M5W2["M5 Wave 2 — Storage Intelligence Foundation"]
        DG021["DG-021 (#46): Classification Engine + 3 Cache Rules"]
    end
    subgraph M5W3["M5 Wave 3 — Parallel Classifiers + Dashboard HITL Gate"]
        DG022["DG-022 (#47): Orphaned App Support (Claude VM)"]
        DG023["DG-023 (#48): Xcode Simulators & Dev Storage"]
        DG024["DG-024 (#49): Local AI Models"]
        HITL["HITL Gate: DG-025 Bounded UI Proposal"]
    end
    subgraph M5W4["M5 Wave 4 — Post-Approval UI"]
        DG025["DG-025 (#50): Storage Insights Dashboard"]
    end

    DG019 --> DG021
    DG020 -. "terminology & caveats" .-> DG021
    DG021 --> DG022
    DG021 --> DG023
    DG021 --> DG024
    DG021 --> HITL
    HITL --> DG025
    DG022 -. "enriches" .-> DG025
    DG023 -. "enriches" .-> DG025
    DG024 -. "enriches" .-> DG025
```

- **M5 Wave 1 (Parallel — Zero File Overlap — Ready Immediately):**
  - **Worktree A:** `DG-019` (`#44`, `fix/DG-019-mount-aware-scans`) — Mount discovery, virtual mount exclusion, CLI/JSON/desktop exclusion reporting.
  - **Worktree B:** `DG-020` (`#45`, `research/DG-020-apfs-reclaimable-semantics`) — APFS accounting study under `docs/experiments/`, proposed ADR draft, optional `#[ignore]` synthetic APFS diagnostic test.
- **M5 Wave 2 (Foundation Gate — After `DG-019` merges; incorporates `DG-020` terminology if merged):**
  - `DG-021` (`#46`, `feat/DG-021-storage-classification-engine`) — Frozen `diskgoblin-core::insights` contracts (`ADR-008`), streaming `InsightCollector`, 3 initial cache rules, generic CLI/JSON/desktop inspector integration.
- **M5 Wave 3 (3-Way Parallel Classifiers + HITL Design Gate — After `DG-021` merges):**
  - **Worktree A:** `DG-022` (`#47`, `feat/DG-022-orphaned-app-support`) — `insights/rules/orphaned_apps.rs` + `insights/app_presence.rs`.
  - **Worktree B:** `DG-023` (`#48`, `feat/DG-023-xcode-simulator-insights`) — `insights/rules/developer.rs` + `insights/plist.rs`.
  - **Worktree C:** `DG-024` (`#49`, `feat/DG-024-local-ai-model-insights`) — `insights/rules/ai_models.rs`.
  - **Architect / HITL:** Deliver bounded UI design proposal with synthetic findings for `DG-025` (`#50`) and obtain explicit human approval before removing `status:blocked` / `agent:escalated`.
- **M5 Wave 4 (After `DG-021` merge + Explicit Human Design Approval):**
  - `DG-025` (`#50`, `feat/DG-025-storage-insights-dashboard`) — Implement approved dashboard in `apps/diskgoblin-desktop`.

---

## 3. Master Backlog Table

| ID | Title | Milestone | Type | Priority | Est. Complexity | Risk | Dependencies | Draft Spec File |
|---|---|---|---|---|---|---|---|---|
| **DG-001** | Initialize Cargo workspace, crates, lint rules, and GitHub Actions CI | M0 | chore | P0 | S (30–45m) | Low | None | [DG-001](backlog/DG-001-workspace-and-ci.md) |
| **DG-002** | Implement core domain models, error types, and platform metadata adapter | M0 | feature | P0 | M (45–75m) | Low | `DG-001` | [DG-002](backlog/DG-002-core-domain-and-platform.md) |
| **DG-003** | Build deterministic synthetic filesystem fixture generator for tests | M0 | feature | P0 | M (45–75m) | Low | `DG-001` | [DG-003](backlog/DG-003-synthetic-test-fixtures.md) |
| **DG-004** | Implement human-readable byte formatting (IEC binary & SI decimal) | M1 | feature | P1 | S (30–45m) | Low | `DG-002` | [DG-004](backlog/DG-004-byte-formatting.md) |
| **DG-005** | Implement sequential directory traversal with symlink, mount, and error handling | M1 | feature | P0 | L (60–90m) | Med | `DG-002`, `DG-003` | [DG-005](backlog/DG-005-sequential-scanner.md) |
| **DG-006** | Implement bottom-up directory aggregation, hard-link deduplication, and top-N selection | M1 | feature | P0 | L (60–90m) | Med | `DG-005` | [DG-006](backlog/DG-006-tree-aggregation-and-hardlinks.md) |
| **DG-007** | Implement cooperative cancellation token and throttled progress reporting | M1 | feature | P1 | M (45–60m) | Low | `DG-002`, `DG-006` | [DG-007](backlog/DG-007-cancellation-and-progress.md) |
| **DG-008** | Implement versioned JSON output schema and deterministic serialization | M1 | feature | P1 | S (30–60m) | Low | `DG-006` | [DG-008](backlog/DG-008-json-serialization.md) |
| **DG-009** | Implement `diskgoblin-cli` argument parser, terminal table renderer, and SIGINT handler | M1 | feature | P0 | M (60–90m) | Low | `DG-004`, `DG-007`, `DG-008` | [DG-009](backlog/DG-009-cli-interface-and-renderer.md) |
| **DG-010** | Add end-to-end CLI integration test suite and exit-code verification | M1 | chore | P0 | M (45–75m) | Low | `DG-009` | [DG-010](backlog/DG-010-cli-integration-tests.md) |
| **DG-011** | Create Criterion benchmark suite with synthetic directory topologies | M2 | research | P1 | M (45–75m) | Low | `DG-010` | [DG-011](backlog/DG-011-criterion-benchmarks.md) |
| **DG-012** | Implement parallel traversal engine and evaluate SSD thread scaling | M2 | feature | P1 | L (75–120m) | High | `DG-011` | [DG-012](backlog/DG-012-parallel-scanner.md) |
| **DG-013** | Add property-based equivalence tests (sequential vs. parallel) and memory regression checks | M2 | chore | P1 | M (45–75m) | Med | `DG-012` | [DG-013](backlog/DG-013-proptest-and-equivalence.md) |
| **DG-014** | Scaffold Tauri 2 desktop app (`diskgoblin-desktop`) and Rust IPC commands | M3 | feature | P2 | L (60–100m) | Med | `DG-010` | [DG-014](backlog/DG-014-tauri-desktop-backend.md) |
| **DG-015** | Implement React + `d3-hierarchy` interactive treemap and breadcrumb drill-down | M3 | feature | P2 | L (75–120m) | Med | `DG-014` | [DG-015](backlog/DG-015-desktop-treemap-ui.md) |
| **DG-016** | Add desktop top-items table, error drawer, and Vitest UI component tests | M3 | feature | P2 | M (60–90m) | Low | `DG-015` | [DG-016](backlog/DG-016-desktop-tables-and-tests.md) |
| **DG-017** | Implement software factory run-log schema, validator, and metrics summary tool | M4 | experiment | P1 | M (45–75m) | Low | `DG-001` | [DG-017](backlog/DG-017-factory-telemetry-tooling.md) |
| **DG-018** | Execute paired model/harness comparison study on benchmark tasks and publish findings | M4 | experiment | P2 | L (90–120m) | Med | `DG-013`, `DG-017` | [DG-018](backlog/DG-018-factory-comparative-study.md) |
| **DG-019** | Prevent virtual filesystem double counting with mount-aware scans (`#44`) | M5 | bug | P1 | L (75–120m) | High | None | [DG-019](backlog/DG-019-mount-aware-scans.md) |
| **DG-020** | Investigate APFS allocated versus reclaimable storage semantics (`#45`) | M5 | research | P1 | M (60–90m) | Med | None | [DG-020](backlog/DG-020-apfs-reclaimable-semantics.md) |
| **DG-021** | Introduce deterministic storage classification with cache recommendations (`#46`) | M5 | feature | P1 | L (90–120m) | Med | `DG-019` (`#44`) | [DG-021](backlog/DG-021-storage-classification-engine.md) |
| **DG-022** | Identify potentially orphaned application support data (`#47`) | M5 | feature | P2 | M (60–90m) | Med | `DG-021` (`#46`) | [DG-022](backlog/DG-022-orphaned-app-support-insights.md) |
| **DG-023** | Explain Xcode simulator and developer environment storage (`#48`) | M5 | feature | P2 | L (75–105m) | Med | `DG-021` (`#46`), `DG-019` (`#44`) | [DG-023](backlog/DG-023-xcode-simulator-dev-insights.md) |
| **DG-024** | Identify downloaded local AI models and inference assets (`#49`) | M5 | feature | P2 | M (60–90m) | Med | `DG-021` (`#46`) | [DG-024](backlog/DG-024-local-ai-model-insights.md) |
| **DG-025** | Design and implement an actionable storage insights dashboard (`#50`) | M5 | feature | P2 | L (90–120m) | Med | `DG-021` (`#46`) + HITL Design Approval | [DG-025](backlog/DG-025-storage-insights-dashboard.md) |

---

## 4. Recommended GitHub Project & Repository Configuration

When human approval is granted to configure GitHub (`RimCorp/DiskGoblin`), apply the following setup:

### 4.1 Project Board Columns (Status Field)
1. **Backlog:** Approved issues waiting for upstream dependencies to merge.
2. **Ready:** All dependencies satisfied (`Done`); specification verified; ready for autonomous agent assignment.
3. **In Progress:** Assigned to an active agent worktree (`agent/<issue-id>-<slug>`).
4. **In Review:** PR opened; CI passing; awaiting automated reviewer agent and/or human approval.
5. **Blocked:** Agent encountered an ambiguity, environment blocker, or failing upstream contract requiring human triage.
6. **Done:** PR merged to `main` and issue closed.

### 4.2 Custom GitHub Project Fields
- **Type** (Single Select): `feature`, `bug`, `chore`, `research`, `experiment`
- **Priority** (Single Select): `P0 - Critical Path`, `P1 - High`, `P2 - Normal`
- **Milestone** (Milestone): `M0 — Foundation`, `M1 — CLI MVP`, `M2 — Performance`, `M3 — Desktop MVP`, `M4 — Factory Evaluation`
- **Complexity** (Single Select): `S (30-45m)`, `M (45-75m)`, `L (75-120m)`
- **Risk** (Single Select): `Low`, `Medium`, `High`
- **Dependencies** (Text): Comma-separated blocking issue IDs (e.g., `DG-002, DG-003`)
- **Agent Harness** (Single Select): `OpenCode`, `Codex CLI`, `Human`
- **Model** (Text): e.g., `gpt-5-codex`, `claude-sonnet-4`, `gemini-2.5-pro`

### 4.3 GitHub Labels
- `type:feature`, `type:bug`, `type:chore`, `type:research`, `type:experiment`
- `priority:P0`, `priority:P1`, `priority:P2`
- `risk:low`, `risk:medium`, `risk:high`
- `status:ready`, `status:blocked`, `agent:escalated`

### 4.4 Recommended Project Views
- **1. Agent Dispatch Queue (Table View):** Filtered by `Status == Ready`, sorted by `Priority` asc then `ID` asc.
- **2. Milestone Kanban (Board View):** Grouped by `Status`, sub-grouped by `Milestone`.
- **3. Factory Experiment Tracker (Table View):** Filtered by `Agent Harness != empty`, displaying `Model`, `Complexity`, `Risk`, and linked PR.
