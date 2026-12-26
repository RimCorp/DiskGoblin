//! Deterministic synthetic storage intelligence fixtures (no host app probes).
use diskgoblin_core::{test_fixtures::FixtureBuilder, *};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
type Result = std::result::Result<(), Box<dyn std::error::Error>>;
const PI: &str = "Library/Caches/Raspberry Pi/Imager/lastdownload.cache";
const GOOGLE: &str = "Library/Application Support/Google/GoogleUpdater/crx_cache";
const SPARKLE: &str = "Library/Caches/com.example.app/org.sparkle-project.Sparkle";
struct Provider(Vec<MountInfo>);
impl MountProvider for Provider {
    fn discover_mounts(&self) -> std::result::Result<Vec<MountInfo>, String> {
        Ok(self.0.clone())
    }
}
fn scan(root: &Path, threads: usize, metric: SizeMetric, provider: &Provider) -> ScanReport {
    scan_directory_with_mounts(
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
        provider,
    )
    .unwrap()
}
#[test]
fn all_cache_patterns_deep_matching_equivalence_and_read_only() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file(PI, 101)
        .add_file(".cache/Raspberry Pi/Imager/lastdownload.cache", 102)
        .add_file(format!("{GOOGLE}/one.crx"), 103)
        .add_file(
            "Library/Application Support/Google/GoogleUpdater/123.4.5/crx_cache/two.crx",
            104,
        )
        .add_file(format!("{SPARKLE}/PersistentDownloads/update.zip"), 105)
        .add_file(
            "Library/Caches/org.sparkle-project.Sparkle/PersistentDownloads/update.zip",
            106,
        )
        .build()?;
    // Snapshot content, lengths and mtimes. Reads may change atime, never user data.
    fn snapshot(path: &Path) -> std::io::Result<Vec<(PathBuf, Vec<u8>, std::time::SystemTime)>> {
        let mut entries: Vec<_> = std::fs::read_dir(path)?.collect::<std::io::Result<_>>()?;
        entries.sort_by_key(|e| e.path());
        let mut result = vec![];
        for entry in entries {
            let p = entry.path();
            let m = std::fs::symlink_metadata(&p)?;
            if m.is_dir() {
                result.extend(snapshot(&p)?);
            } else {
                result.push((p.clone(), std::fs::read(p)?, m.modified()?));
            }
        }
        Ok(result)
    }
    let before = snapshot(fixture.path())?;
    for metric in [SizeMetric::Allocated, SizeMetric::Apparent] {
        let oracle = scan(fixture.path(), 1, metric, &Provider(vec![]));
        assert_eq!(oracle.insights.len(), 6);
        assert!(oracle.top_files.is_empty());
        assert!(oracle
            .insights
            .iter()
            .all(|f| f.measured_size.as_ref().unwrap().file_count == 1
                && f.size_note == MEASURED_BYTES_CAVEAT));
        assert_eq!(
            oracle
                .insights
                .iter()
                .map(|f| f.measured_size.as_ref().unwrap().apparent_size)
                .sum::<u64>(),
            621
        );
        for threads in [0, 2, 4] {
            assert_eq!(
                scan(fixture.path(), threads, metric, &Provider(vec![])).insights,
                oracle.insights
            );
        }
        let json = report_to_json_pretty(&oracle)?;
        assert_eq!(
            serde_json::from_str::<ScanReport>(&json)?.insights,
            oracle.insights
        );
    }
    assert_eq!(snapshot(fixture.path())?, before);
    // Sub-scans preserve their explicit home anchor and do not report siblings.
    let sub = scan(
        &fixture.path().join("Library/Caches/Raspberry Pi"),
        1,
        SizeMetric::Apparent,
        &Provider(vec![]),
    );
    assert_eq!(sub.insights.len(), 1);
    let downloads = fixture
        .path()
        .join(format!("{SPARKLE}/PersistentDownloads"));
    let sub = scan(&downloads, 1, SizeMetric::Apparent, &Provider(vec![]));
    assert_eq!(sub.insights.len(), 1);
    assert_eq!(sub.insights[0].path, downloads);
    assert_eq!(
        sub.insights[0]
            .measured_size
            .as_ref()
            .unwrap()
            .apparent_size,
        105
    );
    Ok(())
}
#[test]
fn arbitrary_names_frameworks_and_invalid_versions_are_unclassified() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file("lastdownload.cache", 1)
        .add_file(
            "elsewhere/Library/Caches/Raspberry Pi/Imager/lastdownload.cache",
            1,
        )
        .add_file("Library/Caches/Raspberry Pi/Other/lastdownload.cache", 1)
        .add_file(
            "Library/Caches/Raspberry Pi/Imager/lastdownload.cache.bak",
            1,
        )
        .add_file(
            "Library/Application Support/Google/GoogleUpdater/bogus/crx_cache/a",
            1,
        )
        .add_file("Library/Application Support/Other/crx_cache/a", 1)
        .add_file("Library/Caches/Sparkle/a", 1)
        .add_file(
            "Library/Caches/not-a-bundle/org.sparkle-project.Sparkle/a",
            1,
        )
        .add_file(
            "Applications/Example.app/Contents/Frameworks/Sparkle.framework/Sparkle",
            1,
        )
        .add_file("org.sparkle-project.Sparkle/PersistentDownloads/a", 1)
        .add_file(
            "Library/Caches/com.example.app/Sparkle.framework/Sparkle",
            1,
        )
        .build()?;
    assert!(
        scan(fixture.path(), 1, SizeMetric::Apparent, &Provider(vec![]))
            .insights
            .is_empty()
    );
    Ok(())
}
#[test]
fn virtual_mounts_and_explicit_virtual_roots_suppress_findings() -> Result {
    let fixture = FixtureBuilder::new().add_file(PI, 100).build()?;
    for root in [fixture.path().to_path_buf(), fixture.path().join("Library")] {
        let provider = Provider(vec![MountInfo {
            mount_point: root.clone(),
            fs_type: "devicefs".into(),
            source: None,
            device_id: None,
            class: MountClass::VirtualDevice,
        }]);
        for threads in [1, 4] {
            assert!(
                scan(fixture.path(), threads, SizeMetric::Allocated, &provider)
                    .insights
                    .is_empty()
            );
            assert!(scan(&root, threads, SizeMetric::Allocated, &provider)
                .insights
                .is_empty());
        }
    }
    Ok(())
}
#[test]
fn hardlinks_never_duplicate_finding_bytes() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file("0-first", 100)
        .add_hard_link("0-first", PI)
        .add_file(format!("{GOOGLE}/a"), 201)
        .add_hard_link(format!("{GOOGLE}/a"), format!("{GOOGLE}/b"))
        .build()?;
    let report = scan(fixture.path(), 1, SizeMetric::Apparent, &Provider(vec![]));
    assert_eq!(report.insights.len(), 1);
    let measured = report.insights[0].measured_size.as_ref().unwrap();
    assert_eq!(measured.apparent_size, 201);
    assert_eq!(measured.file_count, 2);
    assert_eq!(
        scan(fixture.path(), 4, SizeMetric::Apparent, &Provider(vec![])).insights,
        report.insights
    );
    Ok(())
}
#[test]
fn explicit_anchors_bounded_reads_and_injected_presence() -> Result {
    let fixture = FixtureBuilder::new().add_file(PI, 3).build()?;
    let home = fixture.path().to_path_buf();
    let path = home.join(PI);
    let mut ctx = ClassificationContext::with_user_home(home.clone(), home.clone());
    assert!(ctx.matches_home_path(&path, PI));
    assert!(!ctx.matches_home_path(&home.join("../escape"), PI));
    assert!(!ctx.matches_home_path(Path::new("/elsewhere"), PI));
    assert_eq!(
        insights::context::read_bounded_metadata_file(&path, 3)?.len(),
        3
    );
    assert_eq!(ctx.read_bounded_metadata_file(&path, 3)?.len(), 3);
    assert!(ctx.read_bounded_metadata_file(&path, 2).is_err());
    assert!(ctx
        .read_bounded_metadata_file(&home.join("../escape"), 100)
        .is_err());
    assert!(ctx
        .read_bounded_metadata_file(Path::new("/elsewhere"), 100)
        .is_err());
    assert!(ctx.read_bounded_metadata_file(&home, 100).is_err());
    assert!(insights::context::read_bounded_metadata_file(&home.join("../escape"), 100).is_err());
    assert!(insights::context::read_bounded_metadata_file(&path, 2).is_err());
    assert!(insights::context::read_bounded_metadata_file(&home, 100).is_err());
    ctx.app_presence = Arc::new(NoopAppPresenceProvider);
    assert!(matches!(
        ctx.app_presence.check_app_presence(&["Example.app"]),
        AppPresence::Unknown { .. }
    ));
    struct Present;
    impl AppPresenceProvider for Present {
        fn check_app_presence(&self, _: &[&str]) -> AppPresence {
            AppPresence::Detected {
                locations: vec![],
                searched_locations: vec![],
            }
        }
    }
    ctx.app_presence = Arc::new(Present);
    assert!(matches!(
        ctx.app_presence.check_app_presence(&[]),
        AppPresence::Detected { .. }
    ));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&path, home.join("link"))?;
        assert!(insights::context::read_bounded_metadata_file(&home.join("link"), 100).is_err());
        assert!(ctx
            .read_bounded_metadata_file(&home.join("link"), 100)
            .is_err());
        std::os::unix::fs::symlink(path.parent().unwrap(), home.join("dirlink"))?;
        assert!(ctx
            .read_bounded_metadata_file(&home.join("dirlink/lastdownload.cache"), 100)
            .is_err());
    }
    Ok(())
}

// Custom registry exercises extension behavior without touching traversal.
struct Rule {
    id: &'static str,
    priority: u16,
    path: &'static str,
    owns: bool,
    measured: Option<u64>,
}
impl StorageRule for Rule {
    fn rule_id(&self) -> &'static str {
        self.id
    }
    fn rule_version(&self) -> u32 {
        1
    }
    fn priority(&self) -> u16 {
        self.priority
    }
    fn owns_subtree(&self) -> bool {
        self.owns
    }
    fn evaluate_dir(&self, _: &ClassificationContext, dir: &DirSummary) -> Option<StorageFinding> {
        if dir.path != Path::new(self.path) {
            return None;
        }
        Some(StorageFinding {
            id: self.id.into(),
            rule_id: self.id.into(),
            rule_version: 1,
            category: FindingCategory::OptionalAppData,
            confidence: FindingConfidence::Unknown,
            reclaimability: ReclaimabilityKind::ConditionalManualReview,
            granularity: MatchGranularity::Directory,
            path: dir.path.clone(),
            title: self.id.into(),
            owner: None,
            explanation: "Test".into(),
            measured_size: self.measured.map(|n| MeasuredSize {
                allocated_size: 100 - n,
                apparent_size: n,
                file_count: 1,
                has_scan_errors: true,
            }),
            size_note: MEASURED_BYTES_CAVEAT.into(),
            evidence: vec![],
            guidance: ActionGuidance {
                recommendation: "Review".into(),
                consequences: "Test".into(),
                caveats: vec![],
                manual_workflow: None,
            },
        })
    }
}
fn summary(path: &str) -> DirSummary {
    DirSummary {
        path: path.into(),
        depth: 0,
        apparent_size: 0,
        allocated_size: 0,
        file_count: 0,
        dir_count: 0,
        symlink_count: 0,
        error_count: 0,
    }
}
#[test]
fn precedence_nonoverlap_unknown_sort_and_registration_order() {
    for reverse in [false, true] {
        for metric in [SizeMetric::Allocated, SizeMetric::Apparent] {
            let mut rules: Vec<Box<dyn StorageRule>> = vec![
                Box::new(Rule {
                    id: "z",
                    priority: 5,
                    path: "/a",
                    owns: true,
                    measured: Some(10),
                }),
                Box::new(Rule {
                    id: "a",
                    priority: 5,
                    path: "/a",
                    owns: true,
                    measured: Some(10),
                }),
                Box::new(Rule {
                    id: "low",
                    priority: 4,
                    path: "/a",
                    owns: false,
                    measured: Some(10),
                }),
                Box::new(Rule {
                    id: "child",
                    priority: 999,
                    path: "/a/child",
                    owns: true,
                    measured: Some(90),
                }),
                Box::new(Rule {
                    id: "b",
                    priority: 0,
                    path: "/b",
                    owns: false,
                    measured: Some(20),
                }),
                Box::new(Rule {
                    id: "nested",
                    priority: 0,
                    path: "/b/child",
                    owns: true,
                    measured: Some(20),
                }),
                Box::new(Rule {
                    id: "unknown",
                    priority: 0,
                    path: "/0-unknown",
                    owns: true,
                    measured: None,
                }),
            ];
            if reverse {
                rules.reverse();
            }
            let mut collector = InsightCollector::new(
                ClassificationContext::new("/".into()),
                RuleRegistry::new(rules),
                true,
            );
            for path in ["/a/child", "/a", "/b/child", "/b", "/0-unknown"] {
                collector.evaluate_dir(&summary(path));
            }
            let findings = collector.finalize(metric);
            let ids: Vec<_> = findings.iter().map(|f| f.rule_id.as_str()).collect();
            assert_eq!(
                ids,
                if metric == SizeMetric::Allocated {
                    vec!["a", "b", "nested", "unknown"]
                } else {
                    vec!["b", "nested", "a", "unknown"]
                }
            );
            assert!(findings
                .iter()
                .filter_map(|f| f.measured_size.as_ref())
                .all(|m| m.has_scan_errors));
        }
    }
}

#[cfg(unix)]
#[test]
fn symlink_cache_paths_are_not_classified() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file("outside/image", 3)
        .add_dir("Library/Caches/Raspberry Pi/Imager")
        .add_symlink("../../../../outside/image", PI)
        .add_dir("Library/Application Support/Google/GoogleUpdater")
        .add_symlink("../../../../outside", GOOGLE)
        .add_dir("Library/Caches/com.example.app")
        .add_symlink("../../../outside", SPARKLE)
        .build()?;
    for threads in [1, 4] {
        assert!(scan(
            fixture.path(),
            threads,
            SizeMetric::Allocated,
            &Provider(vec![])
        )
        .insights
        .is_empty());
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn directory_scan_errors_mark_measurements_as_lower_bounds() -> Result {
    if test_fixtures::is_root_user() {
        return Ok(());
    }
    let fixture = FixtureBuilder::new()
        .add_file(format!("{SPARKLE}/visible"), 7)
        .add_unreadable_dir(format!("{SPARKLE}/unreadable"))
        .build()?;
    for threads in [1, 4] {
        let report = scan(
            fixture.path(),
            threads,
            SizeMetric::Apparent,
            &Provider(vec![]),
        );
        let measured = report.insights[0].measured_size.as_ref().unwrap();
        assert!(measured.has_scan_errors);
        assert_eq!(measured.apparent_size, 7);
    }
    Ok(())
}

#[test]
fn synthetic_ai_model_homes_are_anchored_without_other_app_data() -> Result {
    for anchor in [".ollama", ".lmstudio"] {
        let fixture = tempfile::TempDir::new()?;
        let model_dir = fixture.path().join(anchor).join("models");
        std::fs::create_dir_all(&model_dir)?;
        for root in [fixture.path(), model_dir.as_path()] {
            let ctx = ClassificationContext::new(root.into());
            assert_eq!(ctx.user_home.as_deref(), Some(fixture.path()));
            assert_eq!(
                ctx.relative_to_home(&model_dir),
                Some(Path::new(anchor).join("models").as_path())
            );
        }
    }
    Ok(())
}

#[test]
fn provider_entry_point_preserves_scan_results() -> Result {
    struct Present;
    impl AppPresenceProvider for Present {
        fn check_app_presence(&self, _: &[&str]) -> AppPresence {
            AppPresence::Detected {
                locations: vec![],
                searched_locations: vec![],
            }
        }
    }
    let fixture = FixtureBuilder::new().add_file(PI, 3).build()?;
    for threads in [1, 4] {
        let report = scan_directory_with_providers(
            &ScanOptions {
                root_path: fixture.path().into(),
                threads,
                size_metric: SizeMetric::Apparent,
                max_depth: Some(1),
                top_n: 0,
                ..Default::default()
            },
            &CancelToken::new(),
            &NoopProgressSink,
            &Provider(vec![]),
            Arc::new(Present),
        )?;
        assert_eq!(
            report.insights,
            scan(
                fixture.path(),
                threads,
                SizeMetric::Apparent,
                &Provider(vec![])
            )
            .insights
        );
    }
    Ok(())
}
