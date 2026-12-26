//! Synthetic, injected application and mount evidence only.
use diskgoblin_core::{
    insights::app_presence::SystemAppPresenceProvider, test_fixtures::FixtureBuilder, *,
};
use std::{path::Path, sync::Arc};
type Result = std::result::Result<(), Box<dyn std::error::Error>>;
const VM: &str = "Library/Application Support/Claude/vm_bundles";
struct Mounts(Vec<MountInfo>);
impl MountProvider for Mounts {
    fn discover_mounts(&self) -> std::result::Result<Vec<MountInfo>, String> {
        Ok(self.0.clone())
    }
}
fn scan(
    root: &Path,
    threads: usize,
    metric: SizeMetric,
    app: Arc<dyn AppPresenceProvider>,
    mounts: Vec<MountInfo>,
) -> ScanReport {
    scan_directory_with_providers(
        &ScanOptions {
            root_path: root.into(),
            threads,
            size_metric: metric,
            max_depth: Some(1),
            top_n: 0,
            ..Default::default()
        },
        &CancelToken::new(),
        &NoopProgressSink,
        &Mounts(mounts),
        app,
    )
    .unwrap()
}
#[test]
fn presence_states_bundle_grouping_guidance_and_equivalence() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file(format!("{VM}/bundle/system.img"), 101)
        .add_file(format!("{VM}/bundle/session-data.img"), 202)
        .add_file(
            format!("{VM}/bundle/nested/Library/Caches/org.sparkle-project.Sparkle/a"),
            3,
        )
        .add_file(format!("{VM}/second/system.img"), 50)
        .build()?;
    let applications = tempfile::TempDir::new()?;
    let apps = applications.path().canonicalize()?;
    for state in 0..3 {
        if state == 1 {
            std::fs::create_dir(apps.join("Claude.app"))?;
        }
        let search = if state == 2 {
            apps.join("unavailable")
        } else {
            apps.clone()
        };
        let provider = Arc::new(SystemAppPresenceProvider::with_search_dirs(vec![
            search.clone()
        ]));
        for metric in [SizeMetric::Apparent, SizeMetric::Allocated] {
            let report = scan(fixture.path(), 1, metric, provider.clone(), vec![]);
            assert_eq!(report.insights.len(), 2);
            let f = &report.insights[0];
            assert_eq!(f.granularity, MatchGranularity::Bundle);
            assert_eq!(f.measured_size.as_ref().unwrap().apparent_size, 306);
            assert_eq!(f.measured_size.as_ref().unwrap().file_count, 3);
            assert_eq!(f.size_note, MEASURED_BYTES_CAVEAT);
            let expected = match state {
                0 => (
                    FindingCategory::PotentialOrphanedAppData,
                    FindingConfidence::Medium,
                    ReclaimabilityKind::ConditionalManualReview,
                ),
                1 => (
                    FindingCategory::OptionalAppData,
                    FindingConfidence::High,
                    ReclaimabilityKind::ConditionalManualReview,
                ),
                _ => (
                    FindingCategory::OptionalAppData,
                    FindingConfidence::Unknown,
                    ReclaimabilityKind::DoNotAssumeReclaimable,
                ),
            };
            assert_eq!((f.category, f.confidence, f.reclaimability), expected);
            assert!(f
                .explanation
                .contains(&search.join("Claude.app").display().to_string()));
            assert!(f.evidence.iter().any(|e| e.detail == "system.img"));
            assert!(f.evidence.iter().any(|e| e.detail == "session-data.img"));
            assert!(f
                .guidance
                .consequences
                .contains("local Cowork session data"));
            assert!(f.guidance.consequences.contains("re-download"));
            assert!(f.guidance.caveats.iter().any(|s| s.contains("Quit Claude")));
            let text = serde_json::to_string(f)?;
            for forbidden in ["free up", "will free", "guaranteed"] {
                assert!(!text.contains(forbidden));
            }
            for threads in [0, 2, 4] {
                assert_eq!(
                    scan(fixture.path(), threads, metric, provider.clone(), vec![]).insights,
                    report.insights
                );
            }
        }
    }
    Ok(())
}
#[test]
fn flat_bundle_negative_paths_and_read_only() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file(format!("{VM}/system.img"), 7)
        .add_file(format!("{VM}/session.img"), 11)
        .add_file(".claude/vm_bundles/system.img", 13)
        .add_file(".claude.json", 17)
        .add_file("vm_bundles/system.img", 19)
        .add_file(
            "Library/Application Support/Other/vm_bundles/system.img",
            23,
        )
        .add_file(
            "elsewhere/Library/Application Support/Claude/vm_bundles/system.img",
            29,
        )
        .add_file(
            "Library/Application Support/Claude/vm_bundles.bak/system.img",
            31,
        )
        .build()?;
    let provider = Arc::new(NoopAppPresenceProvider);
    let path = fixture.path().join(format!("{VM}/session.img"));
    let before = std::fs::symlink_metadata(&path)?;
    let content = std::fs::read(&path)?;
    let report = scan(
        fixture.path(),
        1,
        SizeMetric::Apparent,
        provider.clone(),
        vec![],
    );
    assert_eq!(report.insights.len(), 1);
    assert_eq!(report.insights[0].path, fixture.path().join(VM));
    assert_eq!(
        report.insights[0]
            .measured_size
            .as_ref()
            .unwrap()
            .apparent_size,
        18
    );
    assert_eq!(std::fs::read(&path)?, content);
    assert_eq!(
        std::fs::symlink_metadata(&path)?.modified()?,
        before.modified()?
    );
    assert_eq!(
        scan(fixture.path(), 4, SizeMetric::Apparent, provider, vec![]).insights,
        report.insights
    );
    Ok(())
}
#[test]
fn virtual_mount_exclusion_and_explicit_virtual_root() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file(format!("{VM}/bundle/system.img"), 100)
        .build()?;
    for path in [
        fixture.path().to_path_buf(),
        fixture.path().join(format!("{VM}/bundle")),
    ] {
        let mount = MountInfo {
            mount_point: path.clone(),
            fs_type: "devicefs".into(),
            source: None,
            device_id: None,
            class: MountClass::VirtualDevice,
        };
        for threads in [1, 4] {
            assert!(scan(
                fixture.path(),
                threads,
                SizeMetric::Allocated,
                Arc::new(NoopAppPresenceProvider),
                vec![mount.clone()]
            )
            .insights
            .is_empty());
            assert!(scan(
                &path,
                threads,
                SizeMetric::Allocated,
                Arc::new(NoopAppPresenceProvider),
                vec![mount.clone()]
            )
            .insights
            .is_empty());
        }
    }
    Ok(())
}
#[test]
fn provider_rejects_invalid_names_and_unavailable_directories() -> Result {
    let fixture = tempfile::TempDir::new()?;
    let root = fixture.path().canonicalize()?;
    let provider = SystemAppPresenceProvider::with_search_dirs(vec![root.clone()]);
    assert!(matches!(
        provider.check_app_presence(&["../Claude.app"]),
        AppPresence::Unknown { .. }
    ));
    assert_eq!(
        provider.check_app_presence(&["Claude.app"]),
        AppPresence::NotFoundInSearchedLocations {
            searched_locations: vec![root.join("Claude.app")]
        }
    );
    std::fs::write(root.join("not-directory"), b"x")?;
    assert!(matches!(
        SystemAppPresenceProvider::with_search_dirs(vec![root.join("not-directory")])
            .check_app_presence(&["Claude.app"]),
        AppPresence::Unknown { .. }
    ));
    Ok(())
}
#[cfg(unix)]
#[test]
fn symlinks_and_inaccessible_search_are_unknown() -> Result {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let fixture = tempfile::TempDir::new()?;
    let root = fixture.path().canonicalize()?;
    std::fs::create_dir(root.join("real"))?;
    symlink(root.join("real"), root.join("Claude.app"))?;
    let provider = SystemAppPresenceProvider::with_search_dirs(vec![root.clone()]);
    assert!(matches!(
        provider.check_app_presence(&["Claude.app"]),
        AppPresence::Unknown { .. }
    ));
    if !test_fixtures::is_root_user() {
        let locked = root.join("real");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o0))?;
        let result = SystemAppPresenceProvider::with_search_dirs(vec![locked.clone()])
            .check_app_presence(&["Claude.app"]);
        std::fs::set_permissions(locked, std::fs::Permissions::from_mode(0o700))?;
        assert!(matches!(result, AppPresence::Unknown { .. }));
    }
    let home = FixtureBuilder::new()
        .add_dir("Library/Application Support/Claude")
        .add_symlink(root, VM)
        .build()?;
    assert!(scan(
        home.path(),
        1,
        SizeMetric::Allocated,
        Arc::new(provider),
        vec![]
    )
    .insights
    .is_empty());
    Ok(())
}
