//! Deterministic synthetic fixtures for local AI model store insights (`DG-024`).
//!
//! Every fixture lives in a temporary directory; no host model store, app
//! installation, network call, or weight file is ever touched.
use diskgoblin_core::{test_fixtures::FixtureBuilder, *};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

const SUPERWHISPER: &str = "Library/Application Support/superwhisper/models";
const OLLAMA: &str = ".ollama/models";
const LM_STUDIO: &str = ".lmstudio/models";
const LM_STUDIO_CACHE: &str = ".cache/lm-studio/models";
const HUGGING_FACE: &str = ".cache/huggingface/hub";

const SHARED_BLOB_PHRASE: &str = "shared by several model references";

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

fn plain(root: &Path) -> ScanReport {
    scan(root, 1, SizeMetric::Apparent, &Provider(vec![]))
}

fn apparent(finding: &StorageFinding) -> u64 {
    finding
        .measured_size
        .as_ref()
        .expect("model findings always carry a measurement")
        .apparent_size
}

/// Snapshot content, lengths and mtimes so scans can be proven read-only.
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

fn assert_no_nested_findings(findings: &[StorageFinding]) {
    for (index, finding) in findings.iter().enumerate() {
        for (other_index, other) in findings.iter().enumerate() {
            if index != other_index {
                assert!(
                    !finding.path.starts_with(&other.path),
                    "{} is nested inside {}",
                    finding.path.display(),
                    other.path.display()
                );
            }
        }
    }
}

#[test]
fn superwhisper_bundles_group_weights_and_ignore_recordings() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file(
            format!("{SUPERWHISPER}/whisper-large-v3/encoder.safetensors"),
            1000,
        )
        .add_file(
            format!("{SUPERWHISPER}/whisper-large-v3/decoder.safetensors"),
            2000,
        )
        .add_file(format!("{SUPERWHISPER}/whisper-large-v3/config.json"), 10)
        .add_file(
            format!("{SUPERWHISPER}/Parakeet/parakeet-tdt-0.6b/encoder.onnx"),
            300,
        )
        .add_file(
            format!("{SUPERWHISPER}/Parakeet/parakeet-tdt-0.6b/decoder.onnx"),
            400,
        )
        .add_file(
            "Library/Application Support/superwhisper/recordings/2026-12-25.wav",
            5000,
        )
        .add_file(
            "Library/Application Support/superwhisper/prompts/custom.txt",
            20,
        )
        .add_file(
            "Library/Application Support/superwhisper/transcripts/meeting.txt",
            30,
        )
        .build()?;

    let report = plain(fixture.path());
    assert!(report.top_files.is_empty());
    assert_eq!(report.insights.len(), 2);

    // Descending measured size: the flat bundle first, the vendor bundle second.
    let flat = &report.insights[0];
    assert_eq!(
        flat.path,
        fixture
            .path()
            .join(format!("{SUPERWHISPER}/whisper-large-v3"))
    );
    assert_eq!(flat.category, FindingCategory::DownloadedAiModel);
    assert_eq!(flat.granularity, MatchGranularity::Bundle);
    assert_eq!(flat.confidence, FindingConfidence::High);
    assert_eq!(
        flat.reclaimability,
        ReclaimabilityKind::ConditionalManualReview
    );
    assert_eq!(flat.rule_id, "ai-model.superwhisper");
    assert_eq!(flat.owner.as_deref(), Some("whisper-large-v3"));
    assert_eq!(apparent(flat), 3010);
    assert_eq!(flat.measured_size.as_ref().unwrap().file_count, 3);
    assert_eq!(flat.size_note, MEASURED_BYTES_CAVEAT);
    assert!(flat.explanation.contains("components of one model"));
    assert!(flat.guidance.consequences.contains("offline transcription"));
    assert!(flat.guidance.recommendation.contains("Superwhisper"));

    let vendor = &report.insights[1];
    assert_eq!(
        vendor.path,
        fixture
            .path()
            .join(format!("{SUPERWHISPER}/Parakeet/parakeet-tdt-0.6b"))
    );
    assert_eq!(vendor.owner.as_deref(), Some("parakeet-tdt-0.6b"));
    assert_eq!(apparent(vendor), 700);
    assert!(vendor
        .evidence
        .iter()
        .any(|e| e.detail.contains("Parakeet vendor namespace")));

    // Recordings, prompts and transcripts are siblings of the model store.
    for finding in &report.insights {
        let path = finding.path.to_string_lossy();
        assert!(!path.contains("recordings"));
        assert!(!path.contains("prompts"));
        assert!(!path.contains("transcripts"));
    }
    assert_no_nested_findings(&report.insights);
    assert_eq!(report.insights.iter().map(apparent).sum::<u64>(), 3710);
    Ok(())
}

#[test]
fn ollama_store_reports_shared_blobs_once() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file(format!("{OLLAMA}/blobs/sha256-aaa"), 5000)
        .add_file(format!("{OLLAMA}/blobs/sha256-bbb"), 6000)
        .add_file(
            format!("{OLLAMA}/manifests/registry.ollama.ai/library/llama3/latest"),
            2,
        )
        .add_file(
            format!("{OLLAMA}/manifests/registry.ollama.ai/library/qwen/latest"),
            2,
        )
        .build()?;

    let report = plain(fixture.path());
    assert_eq!(report.insights.len(), 1);
    let finding = &report.insights[0];
    assert_eq!(finding.path, fixture.path().join(OLLAMA));
    assert_eq!(finding.category, FindingCategory::DownloadedAiModel);
    assert_eq!(finding.granularity, MatchGranularity::Directory);
    assert_eq!(finding.confidence, FindingConfidence::High);
    assert_eq!(
        finding.reclaimability,
        ReclaimabilityKind::SharedOrUncertain
    );
    assert_eq!(finding.owner.as_deref(), Some("Ollama"));
    assert_eq!(apparent(finding), 11004);
    assert_eq!(finding.measured_size.as_ref().unwrap().file_count, 4);
    assert!(finding.size_note.starts_with(MEASURED_BYTES_CAVEAT));
    assert!(finding.size_note.contains(SHARED_BLOB_PHRASE));
    assert!(finding.explanation.contains("blobs/"));
    assert!(finding
        .guidance
        .consequences
        .contains("does not necessarily release"));
    let workflow = finding.guidance.manual_workflow.as_deref().unwrap();
    assert!(workflow.contains("ollama list"));
    assert!(workflow.contains("ollama rm <model>"));
    assert!(workflow.contains("never executes"));
    Ok(())
}

#[test]
fn lm_studio_publisher_repo_and_ambiguous_layouts() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file(
            format!("{LM_STUDIO}/lmstudio-community/Meta-Llama-3-8B-Instruct-GGUF/model.gguf"),
            4000,
        )
        .add_file(
            format!("{LM_STUDIO}/lmstudio-community/Meta-Llama-3-8B-Instruct-GGUF/mmproj.gguf"),
            500,
        )
        .add_file(
            format!("{LM_STUDIO_CACHE}/acme/tiny-model/weights.gguf"),
            300,
        )
        .add_file(format!("{LM_STUDIO_CACHE}/My Custom Model/model.bin"), 200)
        .add_file(format!("{LM_STUDIO}/My Models/local thing/w.bin"), 100)
        .build()?;

    let report = plain(fixture.path());
    assert_eq!(report.insights.len(), 4);

    let documented = &report.insights[0];
    assert_eq!(
        documented.path,
        fixture.path().join(format!(
            "{LM_STUDIO}/lmstudio-community/Meta-Llama-3-8B-Instruct-GGUF"
        ))
    );
    assert_eq!(
        documented.owner.as_deref(),
        Some("lmstudio-community/Meta-Llama-3-8B-Instruct-GGUF")
    );
    assert_eq!(documented.granularity, MatchGranularity::Bundle);
    assert_eq!(documented.confidence, FindingConfidence::High);
    assert_eq!(
        documented.reclaimability,
        ReclaimabilityKind::ConditionalManualReview
    );
    assert_eq!(apparent(documented), 4500);
    assert_eq!(documented.measured_size.as_ref().unwrap().file_count, 2);
    assert_eq!(documented.size_note, MEASURED_BYTES_CAVEAT);
    assert!(documented.guidance.recommendation.contains("My Models"));

    let alternate = &report.insights[1];
    assert_eq!(
        alternate.path,
        fixture
            .path()
            .join(format!("{LM_STUDIO_CACHE}/acme/tiny-model"))
    );
    assert_eq!(alternate.owner.as_deref(), Some("acme/tiny-model"));
    assert_eq!(alternate.confidence, FindingConfidence::High);
    assert_eq!(
        alternate.reclaimability,
        ReclaimabilityKind::ConditionalManualReview
    );

    // Single-segment and non-identifier layouts stay ambiguous and are never
    // presented as removable.
    for ambiguous in &report.insights[2..] {
        assert_eq!(ambiguous.confidence, FindingConfidence::Low);
        assert_eq!(
            ambiguous.reclaimability,
            ReclaimabilityKind::DoNotAssumeReclaimable
        );
        assert_eq!(ambiguous.category, FindingCategory::DownloadedAiModel);
        assert!(ambiguous
            .guidance
            .caveats
            .iter()
            .any(|c| c.contains("custom or locally authored")));
    }
    assert_no_nested_findings(&report.insights);
    Ok(())
}

#[test]
fn hugging_face_hub_cache_shared_blobs_and_ambiguity() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file(
            format!("{HUGGING_FACE}/models--meta-llama--Llama-3-8B/blobs/abc123"),
            7000,
        )
        .add_file(
            format!("{HUGGING_FACE}/models--meta-llama--Llama-3-8B/snapshots/main/config.json"),
            40,
        )
        .add_file(format!("{HUGGING_FACE}/models--broken/blobs/x"), 50)
        .add_file(
            format!("{HUGGING_FACE}/datasets--squad--plain_text/train.arrow"),
            80,
        )
        .add_file(format!("{HUGGING_FACE}/version.txt"), 5)
        .build()?;

    let report = plain(fixture.path());
    assert_eq!(report.insights.len(), 2);

    let model = &report.insights[0];
    assert_eq!(
        model.path,
        fixture
            .path()
            .join(format!("{HUGGING_FACE}/models--meta-llama--Llama-3-8B"))
    );
    assert_eq!(model.owner.as_deref(), Some("meta-llama/Llama-3-8B"));
    assert_eq!(model.granularity, MatchGranularity::Bundle);
    assert_eq!(model.confidence, FindingConfidence::High);
    assert_eq!(model.reclaimability, ReclaimabilityKind::SharedOrUncertain);
    assert_eq!(apparent(model), 7040);
    assert!(model.size_note.starts_with(MEASURED_BYTES_CAVEAT));
    assert!(model.size_note.contains(SHARED_BLOB_PHRASE));
    assert!(model.explanation.contains("snapshots/"));
    let workflow = model.guidance.manual_workflow.as_deref().unwrap();
    assert!(workflow.contains("huggingface-cli delete-cache"));
    assert!(workflow.contains("never executes"));

    let ambiguous = &report.insights[1];
    assert_eq!(
        ambiguous.path,
        fixture
            .path()
            .join(format!("{HUGGING_FACE}/models--broken"))
    );
    assert_eq!(ambiguous.confidence, FindingConfidence::Low);
    assert_eq!(
        ambiguous.reclaimability,
        ReclaimabilityKind::DoNotAssumeReclaimable
    );
    Ok(())
}

#[test]
fn arbitrary_weight_files_outside_known_stores_are_unclassified() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file("Downloads/model.gguf", 100)
        .add_file("Documents/weights/model.safetensors", 100)
        .add_file("models/foo.bin", 100)
        .add_file("Library/Application Support/Other/models/x.bin", 100)
        .add_file(
            "Library/Application Support/superwhisper/models.bak/x.bin",
            100,
        )
        .add_file(
            "Library/Application Support/superwhisper/recordings/x.wav",
            100,
        )
        .add_file(".ollama/other/x.bin", 100)
        .add_file(".ollama/models.bak/x.bin", 100)
        .add_file(".lmstudio/models/loose.gguf", 100)
        .add_file(".cache/lm-studio/other/x.gguf", 100)
        .add_file(".cache/huggingface/hub/other--org--name/x.bin", 100)
        .add_file(".cache/huggingface/hub/models--org--name.txt", 100)
        .add_file("checkpoints/epoch-1.pt", 100)
        .add_file("onnx/model.onnx", 100)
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

#[test]
fn multiple_models_do_not_overlap_or_double_count() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file(format!("{SUPERWHISPER}/alpha/encoder.safetensors"), 100)
        .add_file(format!("{SUPERWHISPER}/alpha/decoder.safetensors"), 200)
        .add_file(format!("{SUPERWHISPER}/beta/weights.safetensors"), 300)
        .add_file(format!("{OLLAMA}/blobs/sha256-one"), 400)
        .add_file(format!("{OLLAMA}/manifests/library/one/latest"), 1)
        .add_file(format!("{LM_STUDIO}/acme/one/model.gguf"), 500)
        .add_file(format!("{LM_STUDIO_CACHE}/acme/two/model.gguf"), 600)
        .add_file(format!("{HUGGING_FACE}/models--org--one/blobs/a"), 700)
        .add_file(format!("{HUGGING_FACE}/models--org--two/blobs/b"), 800)
        .build()?;

    let report = plain(fixture.path());
    assert_eq!(report.insights.len(), 7);
    assert_no_nested_findings(&report.insights);

    let mut ids: Vec<_> = report.insights.iter().map(|f| f.id.clone()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 7);

    // Every byte is attributed exactly once.
    assert_eq!(report.insights.iter().map(apparent).sum::<u64>(), 3601);

    // Deterministic descending order by the selected metric.
    let sizes: Vec<_> = report.insights.iter().map(apparent).collect();
    let mut sorted = sizes.clone();
    sorted.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(sizes, sorted);

    assert!(report
        .insights
        .iter()
        .all(|f| f.category == FindingCategory::DownloadedAiModel));
    Ok(())
}

#[test]
fn virtual_mounts_and_explicit_virtual_roots_suppress_model_findings() -> Result {
    for (anchor, file) in [
        (OLLAMA, format!("{OLLAMA}/blobs/sha256-aaa")),
        (
            SUPERWHISPER,
            format!("{SUPERWHISPER}/alpha/weights.safetensors"),
        ),
    ] {
        let fixture = FixtureBuilder::new().add_file(file, 100).build()?;
        for root in [fixture.path().to_path_buf(), fixture.path().join(anchor)] {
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
    }
    Ok(())
}

#[test]
fn sequential_and_parallel_scans_agree_and_never_mutate() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file(format!("{SUPERWHISPER}/alpha/encoder.safetensors"), 120)
        .add_file(format!("{SUPERWHISPER}/alpha/decoder.safetensors"), 240)
        .add_file(
            format!("{SUPERWHISPER}/Parakeet/parakeet-tdt-0.6b/encoder.onnx"),
            60,
        )
        .add_file(format!("{OLLAMA}/blobs/sha256-aaa"), 480)
        .add_file(format!("{OLLAMA}/manifests/library/one/latest"), 2)
        .add_file(format!("{LM_STUDIO}/acme/one/model.gguf"), 960)
        .add_file(format!("{HUGGING_FACE}/models--org--name/blobs/a"), 1920)
        .add_file(
            format!("{HUGGING_FACE}/models--org--name/snapshots/main/b.json"),
            8,
        )
        .build()?;

    let before = snapshot(fixture.path())?;
    for metric in [SizeMetric::Allocated, SizeMetric::Apparent] {
        let oracle = scan(fixture.path(), 1, metric, &Provider(vec![]));
        assert_eq!(oracle.insights.len(), 5);
        for threads in [0, 2, 4] {
            assert_eq!(
                scan(fixture.path(), threads, metric, &Provider(vec![])).insights,
                oracle.insights
            );
        }
        let json = report_to_json_pretty(&oracle)?;
        assert!(json.contains("\"downloaded_ai_model\""));
        assert_eq!(
            serde_json::from_str::<ScanReport>(&json)?.insights,
            oracle.insights
        );
    }
    assert_eq!(snapshot(fixture.path())?, before);
    Ok(())
}

#[test]
fn model_rules_own_their_subtrees_and_stay_versioned() {
    let rules = insights::rules::default_rules();
    let model_rules: Vec<_> = rules
        .iter()
        .filter(|rule| rule.rule_id().starts_with("ai-model."))
        .collect();
    let mut ids: Vec<_> = model_rules.iter().map(|rule| rule.rule_id()).collect();
    ids.sort_unstable();
    assert_eq!(
        ids,
        vec![
            "ai-model.hugging-face-hub",
            "ai-model.lm-studio",
            "ai-model.ollama",
            "ai-model.superwhisper",
        ]
    );
    for rule in model_rules {
        assert!(
            rule.owns_subtree(),
            "{} must own its subtree",
            rule.rule_id()
        );
        assert!(rule.rule_version() >= 1);
        assert!(rule.priority() > 0);
    }
}

#[test]
fn findings_never_promise_reclaimable_space() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file(format!("{SUPERWHISPER}/alpha/encoder.safetensors"), 100)
        .add_file(format!("{OLLAMA}/blobs/sha256-aaa"), 200)
        .add_file(format!("{LM_STUDIO}/acme/one/model.gguf"), 300)
        .add_file(format!("{LM_STUDIO_CACHE}/My Custom Model/model.bin"), 50)
        .add_file(format!("{HUGGING_FACE}/models--org--name/blobs/a"), 400)
        .add_file(format!("{HUGGING_FACE}/models--broken/blobs/x"), 25)
        .build()?;

    let report = plain(fixture.path());
    assert_eq!(report.insights.len(), 6);
    for finding in &report.insights {
        assert_eq!(finding.category, FindingCategory::DownloadedAiModel);
        assert!(finding.size_note.starts_with(MEASURED_BYTES_CAVEAT));
        let mut text = vec![
            finding.title.clone(),
            finding.explanation.clone(),
            finding.size_note.clone(),
            finding.guidance.recommendation.clone(),
            finding.guidance.consequences.clone(),
        ];
        text.extend(finding.guidance.caveats.iter().cloned());
        text.extend(finding.guidance.manual_workflow.iter().cloned());
        text.extend(finding.evidence.iter().map(|e| e.detail.clone()));
        for value in text {
            let lowered = value.to_ascii_lowercase();
            for prohibited in ["free up", "will free", "guaranteed", "reclaimable"] {
                assert!(
                    !lowered.contains(prohibited),
                    "{:?} contains prohibited phrase {:?}",
                    value,
                    prohibited
                );
            }
        }
    }
    Ok(())
}

#[test]
fn sub_scans_keep_their_ancestor_anchor() -> Result {
    let fixture = FixtureBuilder::new()
        .add_file(format!("{SUPERWHISPER}/alpha/encoder.safetensors"), 100)
        .add_file(format!("{SUPERWHISPER}/beta/weights.safetensors"), 200)
        .add_file(format!("{OLLAMA}/blobs/sha256-aaa"), 400)
        .build()?;

    let models = fixture.path().join(SUPERWHISPER);
    let sub = plain(&models);
    assert_eq!(sub.insights.len(), 2);
    assert!(sub.insights.iter().all(|f| f.path.starts_with(&models)));

    let ollama = fixture.path().join(OLLAMA);
    let sub = plain(&ollama);
    assert_eq!(sub.insights.len(), 1);
    assert_eq!(sub.insights[0].path, ollama);
    assert_eq!(apparent(&sub.insights[0]), 400);

    // A scan rooted inside a model bundle reports that bundle, not its parent.
    let bundle = fixture.path().join(format!("{SUPERWHISPER}/alpha"));
    let sub = plain(&bundle);
    assert_eq!(sub.insights.len(), 1);
    assert_eq!(sub.insights[0].path, bundle);
    Ok(())
}

#[test]
fn symlinked_model_stores_are_not_classified() -> Result {
    #[cfg(unix)]
    {
        let fixture = FixtureBuilder::new()
            .add_file("outside/encoder.safetensors", 100)
            .add_dir("Library/Application Support/superwhisper/models")
            .add_symlink("../../../../../outside", format!("{SUPERWHISPER}/linked"))
            .add_dir(".ollama")
            .add_symlink("../../outside", OLLAMA)
            .build()?;
        for threads in [1, 4] {
            assert!(scan(
                fixture.path(),
                threads,
                SizeMetric::Apparent,
                &Provider(vec![])
            )
            .insights
            .is_empty());
        }
    }
    Ok(())
}

#[test]
fn scan_errors_mark_model_measurements_as_lower_bounds() -> Result {
    #[cfg(unix)]
    {
        if test_fixtures::is_root_user() {
            return Ok(());
        }
        let fixture = FixtureBuilder::new()
            .add_file(format!("{SUPERWHISPER}/alpha/encoder.safetensors"), 7)
            .add_unreadable_dir(format!("{SUPERWHISPER}/alpha/private"))
            .build()?;
        for threads in [1, 4] {
            let report = scan(
                fixture.path(),
                threads,
                SizeMetric::Apparent,
                &Provider(vec![]),
            );
            assert_eq!(report.insights.len(), 1);
            let measured = report.insights[0].measured_size.as_ref().unwrap();
            assert!(measured.has_scan_errors);
            assert_eq!(measured.apparent_size, 7);
            assert!(report.insights[0]
                .guidance
                .caveats
                .iter()
                .any(|c| c.contains("lower bound")));
        }
    }
    Ok(())
}

#[test]
fn provider_entry_point_preserves_model_findings() -> Result {
    struct Present;
    impl AppPresenceProvider for Present {
        fn check_app_presence(&self, _: &[&str]) -> AppPresence {
            AppPresence::Detected {
                locations: vec![],
                searched_locations: vec![],
            }
        }
    }
    let fixture = FixtureBuilder::new()
        .add_file(format!("{OLLAMA}/blobs/sha256-aaa"), 64)
        .build()?;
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
