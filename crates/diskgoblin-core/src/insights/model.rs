//! Frozen storage finding serialization contract.
use std::path::PathBuf;
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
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

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum FindingConfidence {
    High,
    Medium,
    Low,
    Unknown,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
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

pub const MEASURED_BYTES_CAVEAT: &str = "Measured allocated bytes. macOS may release less than this if the data is shared with a copy-on-write clone or an APFS snapshot, or if part of it is already counted as purgeable.";
