//! Anchored developer environments own their measured subtrees, including system assets.
use super::StorageRule;
use crate::insights::{plist::read_device_plist, *};
use crate::DirSummary;
use std::path::Path;

pub struct DeveloperStorage;

fn uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
fn runtime_label(value: &str) -> String {
    let Some(version) = value.strip_prefix("com.apple.CoreSimulator.SimRuntime.") else {
        return value.into();
    };
    let Some((os, numbers)) = version.split_once('-') else {
        return value.into();
    };
    if !["iOS", "tvOS", "watchOS", "visionOS", "xrOS"].contains(&os)
        || !numbers
            .split('-')
            .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    {
        return value.into();
    }
    format!("{os} {}", numbers.replace('-', "."))
}
fn evidence(f: &mut StorageFinding, label: &str, value: Option<&str>) {
    f.evidence.push(FindingEvidence {
        label: label.into(),
        detail: value
            .unwrap_or("Unknown (not available in device.plist)")
            .into(),
    });
}
impl StorageRule for DeveloperStorage {
    fn rule_id(&self) -> &'static str {
        "developer.xcode-environment"
    }
    fn rule_version(&self) -> u32 {
        1
    }
    fn priority(&self) -> u16 {
        110
    }
    fn owns_subtree(&self) -> bool {
        true
    }
    fn evaluate_dir(
        &self,
        ctx: &ClassificationContext,
        dir: &DirSummary,
    ) -> Option<StorageFinding> {
        // User-home anchors and the exact system /Library root only. No suffix matching.
        if !dir.path.starts_with(&ctx.scan_root) {
            return None;
        }
        let relative = ctx.relative_to_home(&dir.path).or_else(|| {
            dir.path
                .strip_prefix(Path::new("/"))
                .ok()
                .filter(|p| p.starts_with("Library/Developer/CoreSimulator"))
        })?;
        let device = relative
            .strip_prefix("Library/Developer/CoreSimulator/Devices")
            .ok()
            .and_then(|p| p.to_str())
            .filter(|v| uuid(v));
        let (title, explanation, consequences, workflow, regenerable) = if let Some(id) = device {
            (format!("CoreSimulator device {id}"),
             "Local simulator environment, including installed apps, test data, Siri, MobileAsset and system assets. Nested assets belong to this simulator and require review as part of the whole environment.",
             "Deleting a simulator loses its local app/test state. Keep any state needed for development or testing.",
             "Review Xcode Window -> Devices and Simulators. After checking the device UDID and preserving needed state, the manual command is xcrun simctl delete <UDID>.", false)
        } else {
            match relative.to_str()? {
                "Library/Developer/CoreSimulator/Caches/dyld" => (
                    "CoreSimulator dyld caches".into(),
                    "Regenerable dynamic linker caches used by simulator environments.",
                    "Caches may be rebuilt on subsequent simulator use, adding startup time.",
                    "Review simulator components in Xcode Settings -> Components before considering manual cache maintenance while simulators are idle.", true),
                "Library/Developer/CoreSimulator/Images" | "Library/Developer/CoreSimulator/RuntimeImages" => (
                    "CoreSimulator runtime images".into(),
                    "Installed operating system runtime images used to target simulator OS versions.",
                    "Removing a runtime prevents targeting that OS until it is re-downloaded.",
                    "Review Xcode Settings -> Components. The read-only manual command xcrun simctl runtime list lists installed runtimes.", false),
                "Library/Developer/Xcode/DerivedData" => (
                    "Xcode DerivedData".into(),
                    "Regenerable Xcode build products, indexes and intermediate artifacts.",
                    "Subsequent builds and indexing must regenerate artifacts, increasing rebuild time.",
                    "Review Xcode Settings -> Locations for DerivedData. Use Xcode Product -> Clean Build Folder for the selected project as appropriate.", true),
                _ => return None,
            }
        };
        let mut f = StorageFinding {
            id: format!("{}:{}:{}", self.rule_id(), self.rule_version(), dir.path.display()),
            rule_id: self.rule_id().into(),
            rule_version: self.rule_version(),
            category: FindingCategory::DeveloperEnvironment,
            confidence: FindingConfidence::High,
            reclaimability: if regenerable { ReclaimabilityKind::LikelyRegenerable } else { ReclaimabilityKind::ConditionalManualReview },
            granularity: if device.is_some() { MatchGranularity::Bundle } else { MatchGranularity::Directory },
            path: dir.path.clone(),
            title,
            owner: Some("Xcode / CoreSimulator".into()),
            explanation: explanation.into(),
            measured_size: Some(MeasuredSize {
                allocated_size: dir.allocated_size,
                apparent_size: dir.apparent_size,
                file_count: dir.file_count,
                has_scan_errors: dir.error_count > 0,
            }),
            size_note: MEASURED_BYTES_CAVEAT.into(),
            evidence: vec![FindingEvidence { label: "Anchored developer path".into(), detail: dir.path.display().to_string() }],
            guidance: ActionGuidance {
                recommendation: "Review this environment and preserve needed development state before any manual maintenance.".into(),
                consequences: consequences.into(),
                caveats: vec!["Scan errors make measured sizes a lower bound. Xcode and simulator activity are not checked.".into()],
                manual_workflow: Some(workflow.into()),
            },
        };
        if let Some(id) = device {
            evidence(&mut f, "Device directory UUID", Some(id));
            let metadata = read_device_plist(ctx, &dir.path.join("device.plist"));
            let m = metadata.unwrap_or_default();
            if let Some(name) = &m.name {
                f.title = format!("CoreSimulator: {name} ({id})");
            } else {
                f.confidence = FindingConfidence::Medium;
            }
            evidence(&mut f, "Device name", m.name.as_deref());
            evidence(&mut f, "Device type", m.device_type.as_deref());
            let runtime = m.runtime.as_deref().map(runtime_label);
            evidence(&mut f, "OS / runtime", runtime.as_deref());
            evidence(&mut f, "UDID", m.udid.as_deref());
            // Absence is not a timestamp: never infer last use from file metadata.
            if let Some(last_booted) = m.last_booted_at.as_deref() {
                evidence(&mut f, "Last boot (lastBootedAt)", Some(last_booted));
            }
        }
        Some(f)
    }
}
