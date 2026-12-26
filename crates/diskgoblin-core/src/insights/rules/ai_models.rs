//! Anchored local AI model store rules (`DG-024`).
//!
//! Every rule here matches a **home-relative, fully anchored** directory path and
//! reports at model-store or model-bundle granularity. Nothing in this module
//! opens a weight file, reads a prompt, recording, transcript or credential, or
//! treats a bare `.bin`, `.gguf`, `.safetensors`, `.onnx` or `.pt` file anywhere
//! on disk as a candidate. Model weights are opaque bytes to DiskGoblin; only the
//! directory measurements produced by traversal are used.
//!
//! All rules keep the [`StorageRule::owns_subtree`] default of `true`, so nested
//! findings (individual encoder/decoder weights, `blobs/`, `snapshots/`, model
//! subdirectories) are suppressed by the collector rather than recommended
//! separately, and no category total double-counts a nested path.
//!
//! # Documented layout assumptions
//!
//! Layouts are the documented defaults as of 2026-12. Custom locations selected
//! through application settings or environment variables (`OLLAMA_MODELS`,
//! `HF_HOME`, `TRANSFORMERS_CACHE`, a relocated LM Studio models folder, …) are
//! **not** recognized, because DiskGoblin does not read environment variables or
//! application preferences for classification. Those paths stay unclassified.
//!
//! | Store | Anchored relative path | Granularity | Reclaimability |
//! | --- | --- | --- | --- |
//! | Superwhisper | `Library/Application Support/superwhisper/models/<bundle>` | `Bundle` | `ConditionalManualReview` |
//! | Superwhisper (vendor namespace) | `Library/Application Support/superwhisper/models/<vendor>/<bundle>` | `Bundle` | `ConditionalManualReview` |
//! | Ollama | `.ollama/models` | `Directory` | `SharedOrUncertain` |
//! | LM Studio | `.lmstudio/models/<publisher>/<repo>` | `Bundle` | `ConditionalManualReview` |
//! | LM Studio (alternate) | `.cache/lm-studio/models/<publisher>/<repo>` | `Bundle` | `ConditionalManualReview` |
//! | Hugging Face Hub | `.cache/huggingface/hub/models--<org>--<name>` | `Bundle` | `SharedOrUncertain` |
//!
//! ## Superwhisper
//!
//! Superwhisper keeps downloaded speech models under
//! `~/Library/Application Support/superwhisper/models/`. Two shapes are observed:
//! a flat bundle directory holding encoder/decoder weights, or a vendor namespace
//! directory (for example `Canary`/`Parakeet`) holding one bundle per model. A
//! depth-1 directory whose name matches a documented vendor namespace is treated
//! as a namespace only when it actually contains subdirectories; otherwise it is
//! reported as a flat bundle. Recordings, transcripts and prompts live in sibling
//! directories and are never matched or inspected.
//!
//! Known limitation: a flat bundle whose directory name equals a documented
//! vendor namespace *and* that contains subdirectories is grouped per
//! subdirectory instead of as one bundle.
//!
//! ## Ollama
//!
//! `~/.ollama/models` holds `manifests/` (model references) and `blobs/`
//! (content-addressed layers). A layer blob can back several manifests, so the
//! measured size of the store is not attributable to one model, and removing one
//! model reference does not necessarily release the logical size of its weights.
//! The store is reported once, at directory granularity, as shared/uncertain.
//!
//! ## LM Studio
//!
//! `~/.lmstudio/models/<publisher>/<repo>` (older builds:
//! `~/.cache/lm-studio/models/<publisher>/<repo>`). Owner and model identity are
//! derived from the two stable path segments. A single-segment layout, or a
//! segment that does not look like a publisher/repository identifier, is reported
//! as an ambiguous custom model with `Low` confidence and
//! `DoNotAssumeReclaimable`.
//!
//! Known limitation: any two-segment path is read as publisher/repository,
//! because a custom model directory that happens to contain exactly one
//! subdirectory is indistinguishable from that layout without opening the files.
//! Only layouts that visibly deviate from the documented shape degrade to
//! `DoNotAssumeReclaimable`.
//!
//! ## Hugging Face Hub
//!
//! `~/.cache/huggingface/hub/models--<org>--<name>` is the standard
//! `huggingface_hub` cache layout, where `blobs/` holds content-addressed files
//! and `snapshots/` holds symlinks into them. Deleting one snapshot does not
//! release a blob that another snapshot still references, so the bundle is
//! reported as shared/uncertain. `datasets--`, `spaces--` and other cache
//! repository kinds are out of scope.
//!
//! # Terminology
//!
//! Every finding uses [`MEASURED_BYTES_CAVEAT`] as its size note and, where a
//! content-addressed store is involved, an additional shared-blob disclosure.
//! No finding predicts a disk-space gain, and no numeric reclaim estimate is
//! produced (`ADR-009`).

use super::StorageRule;
use crate::insights::*;
use crate::DirSummary;
use std::path::Path;

/// Superwhisper model store, relative to the user home.
const SUPERWHISPER_MODELS: &str = "Library/Application Support/superwhisper/models";

/// Documented vendor namespaces that may group Superwhisper bundles one level
/// deeper than the flat `models/<bundle>` layout.
const SUPERWHISPER_VENDOR_NAMESPACES: &[&str] = &["canary", "parakeet", "whisper", "whisperkit"];

/// Ollama's default model store, relative to the user home.
const OLLAMA_MODELS: &str = ".ollama/models";

/// LM Studio model stores, relative to the user home.
const LM_STUDIO_MODEL_STORES: &[&str] = &[".lmstudio/models", ".cache/lm-studio/models"];

/// Hugging Face Hub cache, relative to the user home.
const HUGGING_FACE_HUB: &str = ".cache/huggingface/hub";

/// Prefix `huggingface_hub` uses for model repository cache directories.
const HUGGING_FACE_MODEL_PREFIX: &str = "models--";

/// Shared-blob disclosure appended to the size note of content-addressed stores.
const SHARED_BLOB_SIZE_NOTE: &str = "Content-addressed blobs can be shared by several model references, so this measured size is not the amount one model reference accounts for on its own.";

pub struct SuperwhisperModels;
pub struct OllamaModels;
pub struct LmStudioModels;
pub struct HuggingFaceHubModels;

/// Split a home-relative path into UTF-8 segments below `anchor`.
///
/// Returns `None` when the path is not below the anchor or any segment is not
/// valid UTF-8, so non-UTF-8 names stay unclassified rather than guessed at.
fn segments_below<'a>(relative: &'a Path, anchor: &str) -> Option<Vec<&'a str>> {
    relative
        .strip_prefix(anchor)
        .ok()?
        .iter()
        .map(|segment| segment.to_str())
        .collect()
}

/// Whether a directory name is a documented Superwhisper vendor namespace.
fn is_vendor_namespace(name: &str) -> bool {
    SUPERWHISPER_VENDOR_NAMESPACES
        .iter()
        .any(|vendor| name.eq_ignore_ascii_case(vendor))
}

/// Whether a path segment looks like a publisher or repository identifier.
///
/// Publisher/repository names are limited to ASCII alphanumerics, `-`, `.` and
/// `_`, and may not start with `.`. Anything else is treated as a custom or
/// ambiguous layout instead of being assumed to be a model reference.
fn is_model_identifier(segment: &str) -> bool {
    !segment.is_empty()
        && !segment.starts_with('.')
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
}

fn dir_size(dir: &DirSummary) -> MeasuredSize {
    MeasuredSize {
        allocated_size: dir.allocated_size,
        apparent_size: dir.apparent_size,
        file_count: dir.file_count,
        has_scan_errors: dir.error_count > 0,
    }
}

/// Build a finding with the fields every model-store rule shares.
fn base_finding(
    rule: &dyn StorageRule,
    dir: &DirSummary,
    granularity: MatchGranularity,
    confidence: FindingConfidence,
    reclaimability: ReclaimabilityKind,
) -> StorageFinding {
    StorageFinding {
        id: format!(
            "{}:{}:{}",
            rule.rule_id(),
            rule.rule_version(),
            dir.path.display()
        ),
        rule_id: rule.rule_id().into(),
        rule_version: rule.rule_version(),
        category: FindingCategory::DownloadedAiModel,
        confidence,
        reclaimability,
        granularity,
        path: dir.path.clone(),
        title: String::new(),
        owner: None,
        explanation: String::new(),
        measured_size: Some(dir_size(dir)),
        size_note: MEASURED_BYTES_CAVEAT.into(),
        evidence: vec![FindingEvidence {
            label: "Anchored model store path".into(),
            detail: dir.path.display().to_string(),
        }],
        guidance: ActionGuidance {
            recommendation: String::new(),
            consequences: String::new(),
            caveats: vec!["Scan errors make measured sizes a lower bound.".into()],
            manual_workflow: None,
        },
    }
}

/// Disclose that a store is content-addressed and may share blobs.
fn with_shared_blobs(mut finding: StorageFinding) -> StorageFinding {
    finding.size_note = format!("{MEASURED_BYTES_CAVEAT} {SHARED_BLOB_SIZE_NOTE}");
    finding
}

fn superwhisper_finding(
    rule: &dyn StorageRule,
    dir: &DirSummary,
    bundle: &str,
    vendor: Option<&str>,
) -> StorageFinding {
    let mut finding = base_finding(
        rule,
        dir,
        MatchGranularity::Bundle,
        FindingConfidence::High,
        ReclaimabilityKind::ConditionalManualReview,
    );
    finding.title = format!("Superwhisper model bundle {bundle}");
    finding.owner = Some(bundle.into());
    finding.explanation =
        "Offline speech model bundle for Superwhisper. The encoder, decoder and related weight files inside it are components of one model rather than separate cleanup candidates.".into();
    finding.evidence.push(FindingEvidence {
        label: "Model bundle layout".into(),
        detail: match vendor {
            Some(vendor) => format!("Bundle {bundle} inside the {vendor} vendor namespace."),
            None => format!("Flat bundle directory {bundle} directly under the model store."),
        },
    });
    finding.guidance.recommendation =
        "Review and remove models inside Superwhisper's own model settings, which also updates the app's model index.".into();
    finding.guidance.consequences =
        "Removing the bundle removes offline transcription capability for that model; Superwhisper must download the weights again before it can transcribe without a network connection.".into();
    finding.guidance.caveats.insert(
        0,
        "Recordings, transcripts and prompts are stored outside the model store and are neither matched nor inspected.".into(),
    );
    finding
}

impl StorageRule for SuperwhisperModels {
    fn rule_id(&self) -> &'static str {
        "ai-model.superwhisper"
    }
    fn rule_version(&self) -> u32 {
        1
    }
    fn priority(&self) -> u16 {
        120
    }
    fn evaluate_dir(
        &self,
        ctx: &ClassificationContext,
        dir: &DirSummary,
    ) -> Option<StorageFinding> {
        let relative = ctx.relative_to_home(&dir.path)?;
        let parts = segments_below(relative, SUPERWHISPER_MODELS)?;
        match parts.as_slice() {
            [bundle] => {
                // A documented vendor namespace that really contains
                // subdirectories is grouped per bundle one level deeper.
                if is_vendor_namespace(bundle) && dir.dir_count > 0 {
                    return None;
                }
                Some(superwhisper_finding(self, dir, bundle, None))
            }
            [vendor, bundle] if is_vendor_namespace(vendor) => {
                Some(superwhisper_finding(self, dir, bundle, Some(vendor)))
            }
            _ => None,
        }
    }
}

impl StorageRule for OllamaModels {
    fn rule_id(&self) -> &'static str {
        "ai-model.ollama"
    }
    fn rule_version(&self) -> u32 {
        1
    }
    fn priority(&self) -> u16 {
        120
    }
    fn evaluate_dir(
        &self,
        ctx: &ClassificationContext,
        dir: &DirSummary,
    ) -> Option<StorageFinding> {
        let relative = ctx.relative_to_home(&dir.path)?;
        if !segments_below(relative, OLLAMA_MODELS)?.is_empty() {
            return None;
        }
        let mut finding = with_shared_blobs(base_finding(
            self,
            dir,
            MatchGranularity::Directory,
            FindingConfidence::High,
            ReclaimabilityKind::SharedOrUncertain,
        ));
        finding.title = "Ollama model store".into();
        finding.owner = Some("Ollama".into());
        finding.explanation =
            "Ollama's default model store. Manifests record which model references exist and blobs/ holds content-addressed weight layers that several manifests can reference, so this measurement covers the whole store rather than one model's weights.".into();
        finding.evidence.push(FindingEvidence {
            label: "Content-addressed layout".into(),
            detail:
                "manifests/ holds model references; blobs/ holds shared content-addressed layers."
                    .into(),
        });
        finding.guidance.recommendation =
            "Review installed models with `ollama list` and remove a model with `ollama rm <model>` when its offline capability is no longer needed.".into();
        finding.guidance.consequences =
            "Removing a model removes its offline inference capability and requires downloading the weights again. Because layers are shared between manifests, removing one model reference does not necessarily release the logical size of its weights.".into();
        finding.guidance.manual_workflow = Some(
            "Run `ollama list` to see installed models, then `ollama rm <model>` for a model you no longer need. DiskGoblin only documents these commands and never executes them.".into(),
        );
        Some(finding)
    }
}

impl StorageRule for LmStudioModels {
    fn rule_id(&self) -> &'static str {
        "ai-model.lm-studio"
    }
    fn rule_version(&self) -> u32 {
        1
    }
    fn priority(&self) -> u16 {
        120
    }
    fn evaluate_dir(
        &self,
        ctx: &ClassificationContext,
        dir: &DirSummary,
    ) -> Option<StorageFinding> {
        let relative = ctx.relative_to_home(&dir.path)?;
        let parts = LM_STUDIO_MODEL_STORES
            .iter()
            .find_map(|store| segments_below(relative, store))?;
        let (owner, confidence, reclaimability, layout) = match parts.as_slice() {
            [publisher, repo] if is_model_identifier(publisher) && is_model_identifier(repo) => (
                format!("{publisher}/{repo}"),
                FindingConfidence::High,
                ReclaimabilityKind::ConditionalManualReview,
                "Publisher and repository directories below the LM Studio model store.",
            ),
            [_single] if dir.dir_count > 0 => return None,
            [single] => (
                (*single).to_string(),
                FindingConfidence::Low,
                ReclaimabilityKind::DoNotAssumeReclaimable,
                "A single directory below the LM Studio model store, which does not match the documented publisher/repository layout.",
            ),
            [publisher, repo] => (
                format!("{publisher}/{repo}"),
                FindingConfidence::Low,
                ReclaimabilityKind::DoNotAssumeReclaimable,
                "Directory names below the LM Studio model store do not look like publisher/repository identifiers, so this may be a custom or locally authored model.",
            ),
            _ => return None,
        };
        let mut finding = base_finding(
            self,
            dir,
            MatchGranularity::Bundle,
            confidence,
            reclaimability,
        );
        finding.title = format!("LM Studio model {owner}");
        finding.owner = Some(owner);
        finding.explanation = "Downloaded model files managed by LM Studio. The weights inside the bundle are components of one model rather than separate cleanup candidates.".into();
        finding.evidence.push(FindingEvidence {
            label: "Model bundle layout".into(),
            detail: layout.into(),
        });
        finding.guidance.recommendation =
            "Review and remove models through LM Studio's My Models view, which also updates the app's model list.".into();
        finding.guidance.consequences =
            "Removing the model removes its offline inference capability; LM Studio must download the weights again before the model can be used without a network connection.".into();
        if reclaimability == ReclaimabilityKind::DoNotAssumeReclaimable {
            finding.guidance.caveats.insert(
                0,
                "This layout is not the documented publisher/repository shape, so the model may be custom or locally authored and is not treated as removable.".into(),
            );
        }
        Some(finding)
    }
}

impl StorageRule for HuggingFaceHubModels {
    fn rule_id(&self) -> &'static str {
        "ai-model.hugging-face-hub"
    }
    fn rule_version(&self) -> u32 {
        1
    }
    fn priority(&self) -> u16 {
        120
    }
    fn evaluate_dir(
        &self,
        ctx: &ClassificationContext,
        dir: &DirSummary,
    ) -> Option<StorageFinding> {
        let relative = ctx.relative_to_home(&dir.path)?;
        let parts = segments_below(relative, HUGGING_FACE_HUB)?;
        let [entry] = parts.as_slice() else {
            return None;
        };
        let rest = entry.strip_prefix(HUGGING_FACE_MODEL_PREFIX)?;
        let (owner, confidence, reclaimability) = match rest.split_once("--") {
            Some((org, name)) if is_model_identifier(org) && is_model_identifier(name) => (
                format!("{org}/{name}"),
                FindingConfidence::High,
                ReclaimabilityKind::SharedOrUncertain,
            ),
            _ => (
                rest.to_string(),
                FindingConfidence::Low,
                ReclaimabilityKind::DoNotAssumeReclaimable,
            ),
        };
        let mut finding = with_shared_blobs(base_finding(
            self,
            dir,
            MatchGranularity::Bundle,
            confidence,
            reclaimability,
        ));
        finding.title = format!("Hugging Face model cache {owner}");
        finding.owner = Some(owner);
        finding.explanation = "A model repository cached by `huggingface_hub`. blobs/ holds content-addressed files and snapshots/ holds symlinks into them, so the measured size covers every blob the cache retains for this repository.".into();
        finding.evidence.push(FindingEvidence {
            label: "Content-addressed layout".into(),
            detail: "blobs/ holds shared content-addressed files; snapshots/ holds symlinks that reference them.".into(),
        });
        finding.guidance.recommendation =
            "Review cached repositories with `huggingface-cli delete-cache`, which lists cached revisions and removes only the ones you select.".into();
        finding.guidance.consequences =
            "Removing the cache entry requires downloading the model again before it can be used offline. Because blobs are shared between snapshots, removing one snapshot does not necessarily release the logical size of its weights.".into();
        finding.guidance.manual_workflow = Some(
            "Run `huggingface-cli delete-cache` to review cached repositories and delete selected revisions interactively. DiskGoblin only documents this command and never executes it.".into(),
        );
        if reclaimability == ReclaimabilityKind::DoNotAssumeReclaimable {
            finding.guidance.caveats.insert(
                0,
                "The cache directory name does not contain a recognizable organization and model pair, so ownership is ambiguous and the entry is not treated as removable.".into(),
            );
        }
        Some(finding)
    }
}
