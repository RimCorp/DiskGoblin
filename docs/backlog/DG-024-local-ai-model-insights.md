# DG-024: Identify downloaded local AI models and inference assets

- **GitHub Issue:** `#49`
- **Milestone:** M5 — Storage Accuracy & Intelligence
- **Execution Wave:** M5 Wave 3 (parallel with `DG-022` and `DG-023`)
- **Suggested Branch / Worktree:** `feat/DG-024-local-ai-model-insights` (`.worktrees/DG-024`)
- **Type:** feature
- **Priority:** P2
- **Complexity Estimate:** M (60–90 minutes)
- **Risk:** Medium

## Objective
Extend the `DG-021` storage classification engine to recognize downloaded local AI models and inference bundles as **intentional offline capability storage**—starting with **Superwhisper** model stores and extending to well-documented default layouts of **Ollama**, **LM Studio**, and **Hugging Face**—grouping weights at model/store granularity and honestly representing shared blob stores without claiming exact per-reference reclaimable space.

## Context
- Multi-gigabyte local ML weights frequently dominate top-N disk rankings, yet look like mysterious `.bin`, `.gguf`, or `.safetensors` blobs unless attributed to their owning model store.
- Model stores differ critically from regenerable caches: deleting them sacrifices offline capability and requires large re-downloads; furthermore, content-addressed blob stores (Ollama `blobs/`, Hugging Face `blobs/` + `snapshots/`) share layers across models so deleting one model reference may not free its logical weight sum.
- Follow [`ADR-008`](../decisions/008-deterministic-storage-intelligence-and-reclaimability.md) and [`docs/insights-rule-authoring.md`](../insights-rule-authoring.md).
- Designed for **parallel execution** alongside `DG-022` and `DG-023` using strictly disjoint module files.

## Scope
- `crates/diskgoblin-core/src/insights/rules/ai_models.rs` (new):
  - Implement narrowly scoped, anchored rules under `FindingCategory::DownloadedAiModel` with `owns_subtree = true` (zero parsing of large weight files, zero inspection of prompts, recordings, transcripts, or credentials):
    1. **Superwhisper model bundles:** Anchored to `Library/Application Support/superwhisper/models/<model_bundle>` (and vendor/model subdirectory namespaces such as `Canary`/`Parakeet` bundles if structured hierarchically under `superwhisper/models/`). Groups encoder/decoder/weight files at model-bundle granularity (`MatchGranularity::Bundle`), explaining that weight files are model components rather than separate cleanup candidates, and recommending management inside Superwhisper's model settings. Never inspect `recordings/` or transcript/prompt files.
    2. **Ollama default model store:** Anchored to `.ollama/models` (content-addressed `blobs/` + `manifests/`). Explicitly sets `ReclaimabilityKind::SharedOrUncertain` and explains that blobs may be shared across multiple model manifests—removing a single model reference does not guarantee freeing the sum of its logical weights; recommends `ollama list` / `ollama rm <model>` as read-only documentation prose (never executed).
    3. **LM Studio default model store:** Anchored to `.lmstudio/models/<publisher>/<repo>` (or `.cache/lm-studio/models/<publisher>/<repo>`). Derives owner/model identity from stable path components; uses `ReclaimabilityKind::ConditionalManualReview`; recommends management via LM Studio's **My Models** UI.
    4. **Hugging Face Hub cache:** Anchored to `.cache/huggingface/hub/models--<org>--<name>` (standard `huggingface_hub` layout with `blobs/` and `snapshots/`). Sets `ReclaimabilityKind::SharedOrUncertain` (explaining snapshot symlinks / shared blob deduplication) and recommends `huggingface-cli delete-cache` as documentation prose (never executed).
  - Document layout/version assumptions in inline doc comments and `docs/insights-rule-authoring.md` (or a dedicated section).
  - **Custom / ambiguous model protection:** Distinguish known downloaded model caches from unknown/custom local models; ambiguous or partial metadata produces explicit `FindingConfidence::Low` / `Unknown` and `ReclaimabilityKind::DoNotAssumeReclaimable` rather than recommending deletion.
  - **Explicit negative protection:** Never match arbitrary files with `.bin`, `.gguf`, `.safetensors`, `.onnx`, or `.pt` extensions outside these anchored model-store paths.
- `crates/diskgoblin-core/src/insights/rules/mod.rs`:
  - Register `ai_models` rule(s) in `default_rules()` (minimal 1–2 line touchpoint).
- Tests (`crates/diskgoblin-core/tests/insights_ai_models_test.rs`, new):
  - Positive & negative synthetic fixtures for Superwhisper (multi-file encoder/decoder model bundles + untouched `recordings/` sibling), Ollama (shared blobs + manifests), LM Studio, and Hugging Face (`models--org--name` with `blobs/` and `snapshots/`), plus negative fixtures for arbitrary `.bin`/`.gguf`/`.safetensors` files, partial/ambiguous metadata, multiple models without overlapping totals, read-only guarantee, and sequential == parallel equivalence.

## Out of scope
- Model benchmarking, model selection advice, running inference, downloading/uploading/deleting models, or network calls.
- Parsing multi-megabyte/gigabyte weight files or inspecting credentials, prompts, recordings, or transcripts.
- Exact shared-blob deduplication/reclaim estimation across references.
- Modifying `insights/model.rs`, `insights/rules/orphaned_apps.rs` (`DG-022`), or `insights/rules/developer.rs` (`DG-023`).

## Dependencies
- `DG-021` (`#46`) merged to `main`.

## Acceptance criteria
- [ ] Synthetic Superwhisper layouts produce model-bundle findings grouping encoder/decoder weights (`owns_subtree = true`) rather than recommending component-file deletion, and ignore recordings/transcripts.
- [ ] Ollama, LM Studio, and Hugging Face rules include documented layout assumptions and positive/negative fixtures; unrelated `.bin`, `.gguf`, and `.safetensors` files outside known stores are not classified.
- [ ] Shared blob/reference layouts (Ollama, Hugging Face) use `ReclaimabilityKind::SharedOrUncertain` and never imply deleting a single reference guarantees freeing its logical weight sum; incomplete/ambiguous evidence yields explicit unknowns.
- [ ] CLI, JSON, and Desktop inspector render consistent owner, category (`downloaded_ai_model`), confidence, measured bytes, consequences (loss of offline capability / re-download cost), and app/CLI-supported management guidance.
- [ ] Tests cover multiple models, nested rules, partial metadata, ownership ambiguity, mount exclusions, zero mutations/network access, and sequential == parallel equivalence.

## Verification
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo test --manifest-path apps/diskgoblin-desktop/src-tauri/Cargo.toml
```

## Definition of done
- All tests and lint checks pass with zero warnings and strictly disjoint Wave 3 scope.
- PR opened linking `#49` (`DG-024`) with the standard Agent Implementation Report.
