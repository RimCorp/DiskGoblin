//! Entirely synthetic developer environments; no installed Xcode or device required.
use diskgoblin_core::{insights::plist::read_device_plist, test_fixtures::FixtureBuilder, *};
use std::{fs, path::Path};
type Result = std::result::Result<(), Box<dyn std::error::Error>>;
const DEVICES: &str = "Library/Developer/CoreSimulator/Devices";
const IPAD: &str = "AAAAAAAA-0000-0000-0000-000000000001";
const IPHONE: &str = "BBBBBBBB-0000-0000-0000-000000000002";
struct Provider(Vec<MountInfo>);
impl MountProvider for Provider {
    fn discover_mounts(&self) -> std::result::Result<Vec<MountInfo>, String> {
        Ok(self.0.clone())
    }
}
fn scan(root: &Path, threads: usize, metric: SizeMetric, mounts: Vec<MountInfo>) -> ScanReport {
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
        &Provider(mounts),
    )
    .unwrap()
}
fn xml(body: &str) -> String {
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>{body}</dict></plist>")
}
fn detail<'a>(finding: &'a StorageFinding, label: &str) -> &'a str {
    &finding
        .evidence
        .iter()
        .find(|e| e.label == label)
        .unwrap()
        .detail
}
#[test]
fn simulator_identity_nested_assets_measurements_and_equivalence() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file(
            format!("{DEVICES}/{IPAD}/data/Library/AssetsV2/com_apple_MobileAsset_Siri/a"),
            101,
        )
        .add_file(
            format!("{DEVICES}/{IPAD}/data/System/Library/AssetsV2/model"),
            102,
        )
        .add_file(format!("{DEVICES}/{IPHONE}/data/app-state"), 103)
        .build()?;
    let ipad = xml(&format!("<key>name</key><string>iPad &amp; &lt;Test&gt; &quot;Pro&quot; &apos;A&apos;</string><key>deviceType</key><string>com.apple.CoreSimulator.SimDeviceType.iPad-Pro</string><key>runtime</key><string>com.apple.CoreSimulator.SimRuntime.iOS-18-2</string><key>lastBootedAt</key><date>2026-12-20T10:00:00Z</date><key>UDID</key><string>{IPAD}</string><key>state</key><integer>3</integer>"));
    let iphone = xml("<key>name</key><string>iPhone 16</string><key>deviceType</key><string>com.apple.CoreSimulator.SimDeviceType.iPhone-16</string><key>runtime</key><string>com.apple.CoreSimulator.SimRuntime.iOS-18-1</string>");
    fs::write(
        fixture
            .path()
            .join(format!("{DEVICES}/{IPAD}/device.plist")),
        &ipad,
    )?;
    fs::write(
        fixture
            .path()
            .join(format!("{DEVICES}/{IPHONE}/device.plist")),
        &iphone,
    )?;
    let before = fs::metadata(
        fixture
            .path()
            .join(format!("{DEVICES}/{IPAD}/device.plist")),
    )?
    .modified()?;
    for metric in [SizeMetric::Allocated, SizeMetric::Apparent] {
        let oracle = scan(fixture.path(), 1, metric, vec![]);
        assert_eq!(oracle.insights.len(), 2);
        for threads in [0, 2, 4] {
            assert_eq!(
                oracle.insights,
                scan(fixture.path(), threads, metric, vec![]).insights
            );
        }
        let a = oracle
            .insights
            .iter()
            .find(|f| f.path.ends_with(IPAD))
            .unwrap();
        let b = oracle
            .insights
            .iter()
            .find(|f| f.path.ends_with(IPHONE))
            .unwrap();
        assert!(a.title.contains("iPad & <Test> \"Pro\" 'A'"));
        assert!(b.title.contains("iPhone 16"));
        assert_eq!(detail(a, "OS / runtime"), "iOS 18.2");
        assert_eq!(detail(b, "OS / runtime"), "iOS 18.1");
        assert!(detail(a, "Device type").ends_with("iPad-Pro"));
        assert_eq!(detail(a, "UDID"), IPAD);
        assert_eq!(
            detail(a, "Last boot (lastBootedAt)"),
            "2026-12-20T10:00:00Z"
        );
        assert!(!b.evidence.iter().any(|e| e.label.contains("Last boot")));
        assert_eq!(
            a.measured_size.as_ref().unwrap().apparent_size,
            203 + ipad.len() as u64
        );
        assert_eq!(a.measured_size.as_ref().unwrap().file_count, 3);
        for f in &oracle.insights {
            assert_eq!(f.category, FindingCategory::DeveloperEnvironment);
            assert_eq!(f.confidence, FindingConfidence::High);
            assert_eq!(f.granularity, MatchGranularity::Bundle);
            assert_eq!(
                f.reclaimability,
                ReclaimabilityKind::ConditionalManualReview
            );
            assert_eq!(f.size_note, MEASURED_BYTES_CAVEAT);
            assert!(f.guidance.consequences.contains("local app/test state"));
            assert!(f
                .guidance
                .manual_workflow
                .as_ref()
                .unwrap()
                .contains("xcrun simctl delete <UDID>"));
        }
        let json = report_to_json_pretty(&oracle)?;
        assert_eq!(
            serde_json::from_str::<ScanReport>(&json)?.insights,
            oracle.insights
        );
    }
    let path = fixture
        .path()
        .join(format!("{DEVICES}/{IPAD}/device.plist"));
    assert_eq!(fs::read_to_string(&path)?, ipad);
    assert_eq!(fs::metadata(path)?.modified()?, before);
    let sub = scan(
        &fixture.path().join(format!("{DEVICES}/{IPAD}")),
        1,
        SizeMetric::Apparent,
        vec![],
    );
    assert_eq!(sub.insights.len(), 1);
    Ok(())
}
#[test]
fn missing_binary_malformed_and_oversized_metadata_have_generic_fallback() -> Result {
    let fixture = tempfile::TempDir::new()?;
    let cases = [
        None,
        Some("bplist00fake".into()),
        Some(xml("<key>name</key><string>Invented</string><broken>")),
        Some("x".repeat(65537)),
    ];
    for (i, content) in cases.iter().enumerate() {
        let id = format!("CCCCCCCC-0000-0000-0000-{i:012}");
        let dir = fixture.path().join(DEVICES).join(&id);
        fs::create_dir_all(&dir)?;
        if let Some(content) = content {
            fs::write(dir.join("device.plist"), content)?;
        }
    }
    for threads in [1, 4] {
        let report = scan(fixture.path(), threads, SizeMetric::Apparent, vec![]);
        assert_eq!(report.insights.len(), cases.len());
        for f in report.insights {
            assert_eq!(f.confidence, FindingConfidence::Medium);
            assert!(f.title.starts_with("CoreSimulator device CCCCCCCC"));
            assert!(detail(&f, "Device name").starts_with("Unknown"));
            assert!(detail(&f, "Device type").starts_with("Unknown"));
            assert!(detail(&f, "OS / runtime").starts_with("Unknown"));
            assert!(!f.evidence.iter().any(|e| e.label.contains("Last boot")));
        }
    }
    Ok(())
}
#[test]
fn runtime_caches_derived_data_and_negative_project_paths() -> Result {
    let paths = [
        "Library/Developer/CoreSimulator/Caches/dyld",
        "Library/Developer/CoreSimulator/Images",
        "Library/Developer/CoreSimulator/RuntimeImages",
        "Library/Developer/Xcode/DerivedData",
    ];
    let mut builder = FixtureBuilder::new();
    for path in paths {
        builder = builder.add_file(format!("{path}/payload"), 17);
    }
    for path in [
        "myproj/DerivedData",
        "target",
        "build",
        "myproj/Library/Developer/Xcode/DerivedData",
        "Library/Developer/Xcode/DerivedData-old",
        "Library/Developer/CoreSimulator/Devices/not-a-uuid",
        "Library/Developer/CoreSimulator/Images-old",
        "Library/Developer/CoreDevice/DeviceFS/DerivedData",
    ] {
        builder = builder.add_file(format!("{path}/payload"), 19);
    }
    let fixture = builder.build()?;
    let oracle = scan(fixture.path(), 1, SizeMetric::Allocated, vec![]);
    assert_eq!(oracle.insights.len(), 4);
    assert_eq!(
        oracle.insights,
        scan(fixture.path(), 4, SizeMetric::Allocated, vec![]).insights
    );
    for f in oracle.insights {
        assert!(paths.iter().any(|p| f.path == fixture.path().join(p)));
        let regenerable = f.path.ends_with("dyld") || f.path.ends_with("DerivedData");
        assert_eq!(
            f.reclaimability,
            if regenerable {
                ReclaimabilityKind::LikelyRegenerable
            } else {
                ReclaimabilityKind::ConditionalManualReview
            }
        );
        if !regenerable {
            assert!(f
                .guidance
                .consequences
                .contains("prevents targeting that OS"));
            assert!(f
                .guidance
                .manual_workflow
                .as_ref()
                .unwrap()
                .contains("xcrun simctl runtime list"));
        }
    }
    Ok(())
}
#[test]
fn xml_subset_is_bounded_top_level_and_rejects_malformed_documents() -> Result {
    let fixture = tempfile::TempDir::new()?;
    let path = fixture.path().join("device.plist");
    let ctx = ClassificationContext::new(fixture.path().into());
    for bad in [
        xml("<key>name</key><string>Bad &unknown;</string>"),
        xml("<key>name</key><string>Bad &</string>"),
        xml("<key>name</key><string>Bad</date>"),
        xml("<key>name</key>"),
        xml("<key>name</key><string>one</string><key>name</key><string>two</string>"),
        format!("{}junk", xml("")),
        "<plist><array/></plist>".into(),
        xml("<key>name</key><string>bad\0</string>"),
        xml("<key>name</key><string>bad]]></string>"),
        xml("<key>name</key><string>x</string><!-- bad -- comment -->"),
        format!("<!DOCTYPE plist [<!ENTITY x 'injected'>]>{}", xml("")),
        xml(&format!(
            "<key>nested</key>{}{}",
            "<array>".repeat(100),
            "</array>".repeat(100)
        )),
        "<plist><dict/>".into(),
    ] {
        fs::write(&path, bad)?;
        assert!(read_device_plist(&ctx, &path).is_none());
    }
    fs::write(&path, xml("<key>nested</key><dict><key>name</key><string>Not a device name</string></dict><key>array</key><array><string>x</string><true/></array><key>name</key><integer>2</integer><key>runtime</key><string/>"))?;
    let m = read_device_plist(&ctx, &path).unwrap();
    assert_eq!(m.name, None);
    assert_eq!(m.runtime, None);
    // Exactly 64 KiB is accepted; the next byte is rejected.
    let document = xml("<key>name</key><string>Bounded</string>");
    fs::write(
        &path,
        format!("{document}{}", " ".repeat(65536 - document.len())),
    )?;
    assert_eq!(
        read_device_plist(&ctx, &path).unwrap().name.as_deref(),
        Some("Bounded")
    );
    fs::write(
        &path,
        format!("{document}{}", " ".repeat(65537 - document.len())),
    )?;
    assert!(read_device_plist(&ctx, &path).is_none());
    Ok(())
}
#[test]
fn injected_devicefs_excludes_nested_views_and_suppresses_explicit_virtual_roots() -> Result {
    let virtual_dir = "Library/Developer/CoreDevice/DeviceFS";
    let fixture = FixtureBuilder::new()
        .add_file(format!("{DEVICES}/{IPAD}/state"), 23)
        .add_file(
            format!("{virtual_dir}/Library/Developer/Xcode/DerivedData/payload"),
            900,
        )
        .build()?;
    let mount = MountInfo {
        mount_point: fixture.path().join(virtual_dir),
        fs_type: "devicefs".into(),
        source: None,
        device_id: None,
        class: MountClass::VirtualDevice,
    };
    for threads in [1, 4] {
        let report = scan(
            fixture.path(),
            threads,
            SizeMetric::Apparent,
            vec![mount.clone()],
        );
        assert_eq!(report.insights.len(), 1);
        assert_eq!(report.root.summary.apparent_size, 23);
        assert_eq!(report.excluded_mounts.len(), 1);
        assert!(scan(
            &mount.mount_point,
            threads,
            SizeMetric::Apparent,
            vec![mount.clone()]
        )
        .insights
        .is_empty());
        // An otherwise valid environment is also suppressed if it is a virtual view.
        let mut device_mount = mount.clone();
        device_mount.mount_point = fixture.path().join(DEVICES).join(IPAD);
        assert!(scan(
            &device_mount.mount_point,
            threads,
            SizeMetric::Apparent,
            vec![device_mount.clone()]
        )
        .insights
        .is_empty());
    }
    Ok(())
}
#[cfg(unix)]
#[test]
fn symlinked_and_unreadable_metadata_remain_unknown() -> Result {
    use std::os::unix::{fs::symlink, fs::PermissionsExt};
    let fixture = FixtureBuilder::new()
        .add_dir(format!("{DEVICES}/{IPAD}"))
        .build()?;
    let dir = fixture.path().join(DEVICES).join(IPAD);
    let outside = fixture.path().join("outside.plist");
    fs::write(
        &outside,
        xml("<key>name</key><string>Never followed</string>"),
    )?;
    symlink(&outside, dir.join("device.plist"))?;
    let report = scan(fixture.path(), 1, SizeMetric::Apparent, vec![]);
    assert_eq!(report.insights[0].confidence, FindingConfidence::Medium);
    let ctx = ClassificationContext::new(fixture.path().into());
    symlink(&dir, fixture.path().join("linked-directory"))?;
    assert!(
        read_device_plist(&ctx, &fixture.path().join("linked-directory/device.plist")).is_none()
    );
    if !test_fixtures::is_root_user() {
        fs::set_permissions(&outside, fs::Permissions::from_mode(0o000))?;
        let result = read_device_plist(&ctx, &outside);
        fs::set_permissions(&outside, fs::Permissions::from_mode(0o700))?;
        assert!(result.is_none());
        let unreadable_dir = fixture.path().join(DEVICES).join(IPHONE);
        fs::create_dir_all(&unreadable_dir)?;
        let unreadable = unreadable_dir.join("device.plist");
        fs::write(
            &unreadable,
            xml("<key>name</key><string>Unreadable</string>"),
        )?;
        fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000))?;
        let report = scan(fixture.path(), 1, SizeMetric::Allocated, vec![]);
        fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o700))?;
        let f = report
            .insights
            .iter()
            .find(|f| f.path.ends_with(IPHONE))
            .unwrap();
        assert_eq!(f.confidence, FindingConfidence::Medium);
        assert!(detail(f, "Device name").starts_with("Unknown"));
    }
    Ok(())
}

#[test]
fn simulator_ownership_suppresses_even_higher_priority_nested_asset_candidates() {
    use insights::rules::developer::DeveloperStorage;
    struct NestedAsset;
    impl StorageRule for NestedAsset {
        fn rule_id(&self) -> &'static str {
            "test.nested-system-asset"
        }
        fn rule_version(&self) -> u32 {
            1
        }
        fn priority(&self) -> u16 {
            999
        }
        fn evaluate_dir(
            &self,
            ctx: &ClassificationContext,
            dir: &DirSummary,
        ) -> Option<StorageFinding> {
            if !dir.path.ends_with("MobileAsset") {
                return None;
            }
            let mut owner = dir.clone();
            owner.path = ctx.scan_root.join(DEVICES).join(IPAD);
            let mut f = DeveloperStorage.evaluate_dir(ctx, &owner)?;
            f.path = dir.path.clone();
            f.rule_id = self.rule_id().into();
            Some(f)
        }
    }
    let fixture = FixtureBuilder::new()
        .add_dir(format!("{DEVICES}/{IPAD}/data/MobileAsset"))
        .build()
        .unwrap();
    let mut collector = InsightCollector::new(
        ClassificationContext::new(fixture.path().into()),
        RuleRegistry::new(vec![Box::new(NestedAsset), Box::new(DeveloperStorage)]),
        true,
    );
    for suffix in [
        format!("{DEVICES}/{IPAD}/data/MobileAsset"),
        format!("{DEVICES}/{IPAD}"),
    ] {
        collector.evaluate_dir(&DirSummary {
            path: fixture.path().join(suffix),
            depth: 0,
            apparent_size: 55,
            allocated_size: 4096,
            file_count: 1,
            dir_count: 0,
            symlink_count: 0,
            error_count: 1,
        });
    }
    let findings = collector.finalize(SizeMetric::Allocated);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, DeveloperStorage.rule_id());
    assert!(findings[0].measured_size.as_ref().unwrap().has_scan_errors);
    assert!(DeveloperStorage.owns_subtree());
    assert!(DeveloperStorage.priority() >= 110);
}

#[test]
fn exact_system_runtime_anchors_respect_scan_boundary() {
    use insights::rules::developer::DeveloperStorage;
    let ctx = ClassificationContext {
        scan_root: "/Library/Developer".into(),
        user_home: Some("/Users/synthetic".into()),
        app_presence: std::sync::Arc::new(NoopAppPresenceProvider),
    };
    for (path, matches) in [
        ("/Library/Developer/CoreSimulator/Images", true),
        ("/Library/Developer/CoreSimulator/RuntimeImages", true),
        ("/Library/Developer/CoreSimulator/Caches/dyld", true),
        ("/elsewhere/Library/Developer/CoreSimulator/Images", false),
        ("/Library/Developer/CoreSimulator/Images/subdir", false),
    ] {
        let dir = DirSummary {
            path: path.into(),
            depth: 0,
            apparent_size: 0,
            allocated_size: 0,
            file_count: 0,
            dir_count: 0,
            symlink_count: 0,
            error_count: 0,
        };
        assert_eq!(DeveloperStorage.evaluate_dir(&ctx, &dir).is_some(), matches);
    }
}
