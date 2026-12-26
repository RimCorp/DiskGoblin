//! Narrow home-relative cache rules; no basename-only matching.
use super::StorageRule;
use crate::insights::*;
use crate::{DirSummary, FileEntry};
use std::path::Path;

pub struct RaspberryPiImager;
pub struct GoogleUpdater;
pub struct Sparkle;

fn finding(
    rule: &dyn StorageRule,
    path: &Path,
    size: MeasuredSize,
    file: bool,
    owner: &str,
    explanation: &str,
    consequences: &str,
) -> StorageFinding {
    let (recommendation, caveat) = if file {
        ("Review the cached OS image before considering manual cleanup while Raspberry Pi Imager is idle.", "Keep the image if another write is needed without network access.")
    } else if rule.rule_id() == "cache.google-updater" {
        ("Review cached update packages before considering manual cleanup while GoogleUpdater is idle.", "An update check may download packages again; application activity is not checked.")
    } else {
        ("Only consider manual cleanup of staged updates when the app and updater are idle.", "Pending installation may depend on PersistentDownloads; application activity is not checked.")
    };
    StorageFinding {
        id: format!(
            "{}:{}:{}",
            rule.rule_id(),
            rule.rule_version(),
            path.display()
        ),
        rule_id: rule.rule_id().into(),
        rule_version: rule.rule_version(),
        category: if file || rule.rule_id() == "cache.google-updater" {
            FindingCategory::RegenerableCache
        } else {
            FindingCategory::StagedUpdate
        },
        confidence: FindingConfidence::High,
        reclaimability: ReclaimabilityKind::LikelyRegenerable,
        granularity: if file {
            MatchGranularity::File
        } else {
            MatchGranularity::Directory
        },
        path: path.into(),
        title: format!("{owner} cache"),
        owner: Some(owner.into()),
        explanation: explanation.into(),
        measured_size: Some(size),
        size_note: MEASURED_BYTES_CAVEAT.into(),
        evidence: vec![FindingEvidence {
            label: "Anchored cache path".into(),
            detail: path.display().to_string(),
        }],
        guidance: ActionGuidance {
            recommendation: recommendation.into(),
            consequences: consequences.into(),
            caveats: vec![
                caveat.into(),
                "Scan errors make measured sizes a lower bound.".into(),
            ],
            manual_workflow: None,
        },
    }
}
fn dir_size(dir: &DirSummary) -> MeasuredSize {
    MeasuredSize {
        allocated_size: dir.allocated_size,
        apparent_size: dir.apparent_size,
        file_count: dir.file_count,
        has_scan_errors: dir.error_count > 0,
    }
}
impl StorageRule for RaspberryPiImager {
    fn rule_id(&self) -> &'static str {
        "cache.raspberry-pi-imager"
    }
    fn rule_version(&self) -> u32 {
        1
    }
    fn priority(&self) -> u16 {
        100
    }
    fn evaluate_file(
        &self,
        ctx: &ClassificationContext,
        file: &FileEntry,
    ) -> Option<StorageFinding> {
        if file.is_deduplicated_hardlink
            || ![
                "Library/Caches/Raspberry Pi/Imager/lastdownload.cache",
                ".cache/Raspberry Pi/Imager/lastdownload.cache",
            ]
            .iter()
            .any(|p| ctx.matches_home_path(&file.path, p))
        {
            return None;
        }
        Some(finding(
            self,
            &file.path,
            MeasuredSize {
                allocated_size: file.allocated_size,
                apparent_size: file.apparent_size,
                file_count: 1,
                has_scan_errors: false,
            },
            true,
            "Raspberry Pi Imager",
            "Downloaded operating system image retained for writing a Raspberry Pi storage device.",
            "The OS image must be downloaded again on the next write.",
        ))
    }
}
impl StorageRule for GoogleUpdater {
    fn rule_id(&self) -> &'static str {
        "cache.google-updater"
    }
    fn rule_version(&self) -> u32 {
        1
    }
    fn priority(&self) -> u16 {
        100
    }
    fn evaluate_dir(
        &self,
        ctx: &ClassificationContext,
        dir: &DirSummary,
    ) -> Option<StorageFinding> {
        let relative = ctx
            .relative_to_home(&dir.path)?
            .strip_prefix("Library/Application Support/Google/GoogleUpdater")
            .ok()?;
        let parts: Vec<_> = relative.iter().map(|p| p.to_str()).collect();
        let matches = parts == [Some("crx_cache")]
            || (parts.len() == 2
                && parts[1] == Some("crx_cache")
                && parts[0].is_some_and(|v| {
                    v.split('.')
                        .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                }));
        matches.then(|| finding(self, &dir.path, dir_size(dir), false, "GoogleUpdater", "Cached CRX update packages used by GoogleUpdater.", "Cached update packages regenerate on the next update check and may require downloading again."))
    }
}
impl StorageRule for Sparkle {
    fn rule_id(&self) -> &'static str {
        "cache.sparkle-staged-update"
    }
    fn rule_version(&self) -> u32 {
        1
    }
    fn priority(&self) -> u16 {
        100
    }
    fn evaluate_dir(
        &self,
        ctx: &ClassificationContext,
        dir: &DirSummary,
    ) -> Option<StorageFinding> {
        let relative = ctx
            .relative_to_home(&dir.path)?
            .strip_prefix("Library/Caches")
            .ok()?;
        let mut parts: Vec<_> = relative.iter().map(|p| p.to_str()).collect();
        // A direct sub-scan of PersistentDownloads keeps its anchored attribution.
        // A full scan also matches the owner; collector suppression prevents overlap.
        if parts.last() == Some(&Some("PersistentDownloads")) {
            parts.pop();
        }
        let matches = parts == [Some("org.sparkle-project.Sparkle")]
            || (parts.len() == 2
                && parts[1] == Some("org.sparkle-project.Sparkle")
                && parts[0].is_some_and(|v| {
                    v.contains('.')
                        && v.split('.').all(|p| {
                            !p.is_empty()
                                && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                        })
                }));
        matches.then(|| finding(self, &dir.path, dir_size(dir), false, "Sparkle staged update", "Staged application updates, including PersistentDownloads, managed by the Sparkle updater.", "Removing staged updates interrupts pending installation; the app may download the update again. Only consider cleanup when the app and updater are idle."))
    }
}
