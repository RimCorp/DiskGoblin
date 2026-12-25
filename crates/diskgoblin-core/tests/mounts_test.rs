//! Synthetic mount boundaries; no physical mounts or connected devices required.
use diskgoblin_core::{
    scan_directory_with_mounts, test_fixtures::FixtureBuilder, CancelToken, MountClass,
    MountDiscoveryStatus, MountExclusionReason, MountInfo, MountPolicy, MountProvider, MountTable,
    NoopProgressSink, ScanOptions, SizeMetric,
};
use std::path::{Path, PathBuf};

type TestResult = Result<(), Box<dyn std::error::Error>>;
struct Provider(Result<Vec<MountInfo>, String>);
impl MountProvider for Provider {
    fn discover_mounts(&self) -> Result<Vec<MountInfo>, String> {
        self.0.clone()
    }
}
fn mount(path: PathBuf, fs_type: &str) -> MountInfo {
    MountInfo {
        mount_point: path,
        fs_type: fs_type.into(),
        device_id: None,
        source: Some("synthetic".into()),
        class: MountClass::from_fs_type(fs_type),
    }
}

#[test]
fn virtual_exclusions_are_absent_from_counts_rankings_and_tree() -> TestResult {
    let builder = FixtureBuilder::new()
        .add_file("a-virtual/hidden/huge", 5000)
        .add_file("z-virtual/huge", 8000)
        .add_file("ordinary/DeviceFS/keep", 7)
        .add_file("local/keep", 11)
        .add_hard_link("local/keep", "local/link")
        .add_file("unknown/keep", 13);
    #[cfg(unix)]
    let builder = builder
        .add_symlink("..", "local/loop")
        .add_unreadable_dir("a-virtual")
        .add_unreadable_dir("z-virtual");
    let fixture = builder.build()?;
    let provider = Provider(Ok(vec![
        mount(fixture.path().into(), "apfs"),
        mount(fixture.path().join("z-virtual"), "DEVICEFS"),
        mount(fixture.path().join("a-virtual"), "devicefs"),
        mount(fixture.path().join("local"), "ext4"),
        mount(fixture.path().join("unknown"), "new-fs"),
    ]));
    for metric in [SizeMetric::Allocated, SizeMetric::Apparent] {
        for one_file_system in [true, false] {
            let mut oracle = None;
            for threads in [1, 2, 4, 0] {
                let options = ScanOptions {
                    root_path: fixture.path().into(),
                    threads,
                    size_metric: metric,
                    one_file_system,
                    top_n: 100,
                    ..Default::default()
                };
                let mut report = scan_directory_with_mounts(
                    &options,
                    &CancelToken::new(),
                    &NoopProgressSink,
                    &provider,
                )?;
                assert_eq!(report.excluded_mounts.len(), 2);
                assert_eq!(
                    report.excluded_mounts[0].path,
                    fixture.path().join("a-virtual")
                );
                assert!(report
                    .excluded_mounts
                    .iter()
                    .all(|e| e.reason == MountExclusionReason::VirtualFilesystem));
                assert_eq!(report.root.summary.file_count, 4);
                assert_eq!(report.root.summary.dir_count, 4);
                assert_eq!(report.root.children.len(), 3);
                assert_eq!(report.top_directories.len(), 4);
                assert_eq!(report.top_files.len(), 3);
                assert!(report
                    .top_files
                    .iter()
                    .all(|f| !f.path.to_string_lossy().contains("virtual")));
                assert!(report.errors.is_empty());
                assert_eq!(report.root.summary.error_count, 0);
                assert_eq!(
                    report.mount_discovery.status,
                    MountDiscoveryStatus::Available
                );
                #[cfg(unix)]
                {
                    assert_eq!(report.root.summary.symlink_count, 1);
                    assert_eq!(report.root.summary.apparent_size, 33);
                }
                #[cfg(not(unix))]
                assert_eq!(report.root.summary.apparent_size, 31);
                report.duration_ms = 0;
                if let Some(expected) = &oracle {
                    assert_eq!(&report, expected);
                } else {
                    oracle = Some(report);
                }
            }
        }
    }
    Ok(())
}

#[test]
fn opt_in_and_explicit_virtual_root_including_descendant() -> TestResult {
    let fixture = FixtureBuilder::new()
        .add_file("device/sub/file", 41)
        .build()?;
    let provider = Provider(Ok(vec![mount(fixture.path().join("device"), "devicefs")]));
    for threads in [1, 4] {
        for root in [
            fixture.path().to_owned(),
            fixture.path().join("device"),
            fixture.path().join("device/sub"),
        ] {
            for mount_policy in [MountPolicy::ExcludeVirtual, MountPolicy::IncludeVirtual] {
                let options = ScanOptions {
                    root_path: root.clone(),
                    threads,
                    mount_policy,
                    ..Default::default()
                };
                let report = scan_directory_with_mounts(
                    &options,
                    &CancelToken::new(),
                    &NoopProgressSink,
                    &provider,
                )?;
                let explicit = root != fixture.path();
                assert_eq!(
                    report
                        .mount_discovery
                        .root_mount
                        .as_ref()
                        .is_some_and(|m| m.is_virtual_view),
                    explicit
                );
                let included = explicit || mount_policy == MountPolicy::IncludeVirtual;
                assert_eq!(
                    report.root.summary.apparent_size,
                    if included { 41 } else { 0 }
                );
                assert_eq!(report.excluded_mounts.is_empty(), included);
                let json = serde_json::to_value(&report)?;
                if explicit {
                    assert_eq!(
                        json["mount_discovery"]["root_mount"]["is_virtual_view"],
                        true
                    );
                    assert!(json["mount_discovery"]["message"]
                        .as_str()
                        .unwrap()
                        .contains("not host-reclaimable"));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn discovery_failure_unknown_types_and_cancellation_are_transparent() -> TestResult {
    let fixture = FixtureBuilder::new()
        .add_file("DeviceFS/data", 17)
        .build()?;
    for provider in [
        Provider(Err("synthetic discovery failure".into())),
        Provider(Ok(vec![mount(fixture.path().join("DeviceFS"), "fuse")])),
    ] {
        for threads in [1, 4] {
            let options = ScanOptions {
                root_path: fixture.path().into(),
                threads,
                ..Default::default()
            };
            let report = scan_directory_with_mounts(
                &options,
                &CancelToken::new(),
                &NoopProgressSink,
                &provider,
            )?;
            assert_eq!(report.root.summary.apparent_size, 17);
            assert!(report.errors.is_empty());
            assert!(report.excluded_mounts.is_empty());
            if provider.0.is_err() {
                assert_eq!(
                    report.mount_discovery.status,
                    MountDiscoveryStatus::Unavailable
                );
                assert_eq!(
                    report.mount_discovery.message.as_deref(),
                    Some("synthetic discovery failure")
                );
            }
            let cancel = CancelToken::new();
            cancel.cancel();
            assert!(matches!(
                scan_directory_with_mounts(&options, &cancel, &NoopProgressSink, &provider),
                Err(diskgoblin_core::FatalScanError::Cancelled)
            ));
        }
    }
    Ok(())
}

#[test]
fn lookup_uses_longest_path_normalization_canonical_alias_and_device() -> TestResult {
    let fixture = FixtureBuilder::new()
        .add_dir("nested/device/sub")
        .add_dir("alias-target")
        .build()?;
    let mut local = mount(fixture.path().into(), "apfs");
    local.device_id = Some(1);
    let mut virtual_mount = mount(fixture.path().join("nested/device"), "devicefs");
    virtual_mount.device_id = Some(2);
    let table = MountTable::new(vec![local, virtual_mount]);
    assert_eq!(
        table
            .lookup(&fixture.path().join("nested/device/../device/sub"), None)
            .unwrap()
            .class,
        MountClass::VirtualDevice
    );
    assert_eq!(
        table
            .lookup(&fixture.path().join("alias-target"), Some(2))
            .unwrap()
            .class,
        MountClass::VirtualDevice
    );
    assert_eq!(
        table.lookup(fixture.path(), Some(1)).unwrap().class,
        MountClass::Local
    );
    assert!(table.lookup(Path::new("/unrelated"), None).is_none());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            fixture.path().join("nested/device"),
            fixture.path().join("alias"),
        )?;
        assert_eq!(
            table
                .lookup(&fixture.path().join("alias/sub"), None)
                .unwrap()
                .class,
            MountClass::VirtualDevice
        );
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn permission_errors_remain_separate_from_virtual_exclusions() -> TestResult {
    use diskgoblin_core::test_fixtures::is_root_user;
    let fixture = FixtureBuilder::new()
        .add_file("device/hidden", 100)
        .add_file("denied/hidden", 7)
        .add_unreadable_dir("device")
        .add_unreadable_dir("denied")
        .build()?;
    let provider = Provider(Ok(vec![mount(fixture.path().join("device"), "devicefs")]));
    for threads in [1, 4] {
        let options = ScanOptions {
            root_path: fixture.path().into(),
            threads,
            ..Default::default()
        };
        let report = scan_directory_with_mounts(
            &options,
            &CancelToken::new(),
            &NoopProgressSink,
            &provider,
        )?;
        assert_eq!(report.excluded_mounts.len(), 1);
        assert!(report
            .errors
            .iter()
            .all(|e| e.path != fixture.path().join("device")));
        if !is_root_user() {
            assert_eq!(report.errors.len(), 1);
            assert_eq!(report.errors[0].path, fixture.path().join("denied"));
            assert_eq!(report.root.summary.error_count, 1);
        }
    }
    Ok(())
}

#[test]
fn cancellation_during_mount_aware_traversal() -> TestResult {
    use diskgoblin_core::{FatalScanError, FnProgressSink, ScanProgress};
    let mut builder = FixtureBuilder::new().add_file("a-device/hidden", 5000);
    for index in 0..512 {
        builder = builder.add_file(format!("b-local/file{index:03}"), 1);
    }
    let fixture = builder.build()?;
    let provider = Provider(Ok(vec![mount(fixture.path().join("a-device"), "devicefs")]));
    for threads in [1, 4] {
        let cancel = CancelToken::new();
        let sink = FnProgressSink::new(|p: ScanProgress| {
            if p.files_seen > 0 {
                cancel.cancel();
            }
        });
        let options = ScanOptions {
            root_path: fixture.path().into(),
            threads,
            ..Default::default()
        };
        assert!(matches!(
            scan_directory_with_mounts(&options, &cancel, &sink, &provider),
            Err(FatalScanError::Cancelled)
        ));
    }
    Ok(())
}
