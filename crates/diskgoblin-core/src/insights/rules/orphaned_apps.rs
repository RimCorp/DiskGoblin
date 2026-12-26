//! Anchored Claude Desktop / Cowork VM bundle attribution.
use super::StorageRule;
use crate::insights::*;
use crate::DirSummary;
use std::path::Path;

pub struct ClaudeCowork;
const ROOT: &str = "Library/Application Support/Claude/vm_bundles";
impl StorageRule for ClaudeCowork {
    fn rule_id(&self) -> &'static str {
        "app-data.claude-cowork-vm"
    }
    fn rule_version(&self) -> u32 {
        1
    }
    fn priority(&self) -> u16 {
        200
    }
    fn owns_subtree(&self) -> bool {
        true
    }
    fn evaluate_dir(
        &self,
        ctx: &ClassificationContext,
        dir: &DirSummary,
    ) -> Option<StorageFinding> {
        let relative = ctx.relative_to_home(&dir.path)?.strip_prefix(ROOT).ok()?;
        let depth = relative.components().count();
        if depth > 1 {
            return None;
        }
        let mut evidence = vec![FindingEvidence {
            label: "Anchored Claude Cowork VM bundle".into(),
            detail: dir.path.display().to_string(),
        }];
        let mut child_directory = false;
        let mut child_file = false;
        let inspection = (|| -> std::io::Result<()> {
            if !std::fs::symlink_metadata(&dir.path)?.is_dir() {
                return Err(std::io::Error::other("Bundle is not a real directory"));
            }
            for entry in std::fs::read_dir(&dir.path)? {
                let entry = entry?;
                let metadata = std::fs::symlink_metadata(entry.path())?;
                child_directory |= metadata.is_dir();
                child_file |= metadata.is_file();
                if metadata.is_file() {
                    evidence.push(FindingEvidence {
                        label: "Immediate bundle file (metadata only)".into(),
                        detail: entry.file_name().to_string_lossy().into_owned(),
                    });
                }
            }
            Ok(())
        })();
        // Only use the container itself for a flat bundle, never swallow child bundles.
        if depth == 0 && (child_directory || !child_file || inspection.is_err()) {
            return None;
        }
        if let Err(error) = inspection {
            evidence.push(FindingEvidence {
                label: "Bundle inspection incomplete".into(),
                detail: error.to_string(),
            });
        }
        let (category, confidence, reclaimability, title, status, searched) = match ctx.app_presence.check_app_presence(&["Claude.app"]) {
            AppPresence::Detected { locations, searched_locations } => (
                FindingCategory::OptionalAppData, FindingConfidence::High, ReclaimabilityKind::ConditionalManualReview,
                "Optional Claude Desktop / Cowork feature data", format!("Claude detected at {}.", paths(&locations)), searched_locations),
            AppPresence::NotFoundInSearchedLocations { searched_locations } => (
                FindingCategory::PotentialOrphanedAppData, FindingConfidence::Medium, ReclaimabilityKind::ConditionalManualReview,
                "Potential orphan: Claude Cowork VM bundle", "Claude was not found in the searched locations. This is evidence for manual review, not proof that this data is unused; custom or external installations may exist.".into(), searched_locations),
            AppPresence::Unknown { reason, searched_locations } => (
                FindingCategory::OptionalAppData, FindingConfidence::Unknown, ReclaimabilityKind::DoNotAssumeReclaimable,
                "Claude Cowork VM bundle — application presence unknown", format!("Application presence is unknown: {reason}. Do not infer that this data is orphaned."), searched_locations),
        };
        let searched = paths(&searched);
        evidence.push(FindingEvidence {
            label: "Application presence".into(),
            detail: status.clone(),
        });
        evidence.push(FindingEvidence {
            label: "Searched application locations".into(),
            detail: searched.clone(),
        });
        evidence.sort_by(|a, b| a.label.cmp(&b.label).then_with(|| a.detail.cmp(&b.detail)));
        Some(StorageFinding {
            id: format!("{}:{}:{}", self.rule_id(), self.rule_version(), dir.path.display()),
            rule_id: self.rule_id().into(), rule_version: self.rule_version(), category, confidence, reclaimability,
            granularity: MatchGranularity::Bundle, path: dir.path.clone(), title: title.into(), owner: Some("Claude Desktop / Cowork".into()),
            explanation: format!("{status} Searched application locations: {searched}. Cowork VM disks are stored separately in Application Support and can survive dragging Claude.app to Trash."),
            measured_size: Some(MeasuredSize { allocated_size: dir.allocated_size, apparent_size: dir.apparent_size, file_count: dir.file_count, has_scan_errors: dir.error_count > 0 }),
            size_note: MEASURED_BYTES_CAVEAT.into(), evidence,
            guidance: ActionGuidance {
                recommendation: if confidence == FindingConfidence::Unknown { "Resolve application presence and ownership before considering any manual changes." } else { "Review whether Cowork and its local data are still needed before considering manual changes to the whole VM bundle." }.into(),
                consequences: "Removing the bundle may lose local Cowork session data. Future Cowork use may require re-download or recreation of VM disks.".into(),
                caveats: vec!["Quit Claude Desktop / Cowork before making manual changes; application activity is not checked.".into(), "Back up needed local session data first.".into(), "Scan errors make measured sizes a lower bound.".into()],
                manual_workflow: None,
            },
        })
    }
}
fn paths(paths: &[impl AsRef<Path>]) -> String {
    if paths.is_empty() {
        return "none reported".into();
    }
    paths
        .iter()
        .map(|p| p.as_ref().display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}
