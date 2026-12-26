//! Core library for DiskGoblin.

pub mod aggregator;
pub mod cancel;
pub mod config;
pub mod error;
pub mod factory_metrics;
pub mod format;
pub mod model;
pub mod mounts;
pub mod platform;
pub mod scanner;
#[cfg(any(test, feature = "test-utils"))]
pub mod test_fixtures;

pub use cancel::{
    CancelToken, FnProgressSink, NoopProgressSink, ProgressSink, ScanProgress,
    ThrottledProgressSink,
};
pub use config::{MountPolicy, ScanOptions, SizeMetric};
pub use error::{FatalScanError, ScanErrorKind, ScanErrorRecord};
pub use factory_metrics::{
    load_run_records_from_dir, render_experiment_summary_markdown, summarize_by_configuration,
    validate_run_record, AgentRunRecord, ExecutionMetrics, HarnessInfo, HumanInterventions,
    ModelConfigSummary, ModelInfo, QualityReviewMetrics, RunOutcome, TimingMetrics, UsageMetrics,
    AGENT_RUN_SCHEMA_VERSION,
};
pub use format::{
    format_bytes, format_percentage, render_ascii_bar, report_to_json_pretty,
    report_to_json_writer, UnitSystem, REPORT_SCHEMA_VERSION,
};
pub mod insights;
pub use insights::*;
pub use model::{DirNode, DirSummary, FileEntry, ScanReport};
pub use mounts::*;
pub use platform::{extract_metadata, EntryKind, FileId, RawMetadata};

/// Returns the core library's package version.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Scan a directory with deterministic sequential traversal and bounded rankings.
pub fn scan_directory(options: &ScanOptions) -> Result<ScanReport, FatalScanError> {
    scan_directory_with_progress(options, &CancelToken::new(), &NoopProgressSink)
}

/// Scan with cooperative cancellation and progress throttled to 50 ms.
/// A final snapshot is always delivered on success, even within that interval.
pub fn scan_directory_with_progress(
    options: &ScanOptions,
    cancel: &CancelToken,
    progress: &dyn ProgressSink,
) -> Result<ScanReport, FatalScanError> {
    scan_directory_with_mounts(options, cancel, progress, &SystemMountProvider)
}

/// Scan with injectable, read-only mount discovery. Explicit virtual roots are
/// scanned as device views; nested virtual mounts are excluded by default.
pub fn scan_directory_with_mounts(
    options: &ScanOptions,
    cancel: &CancelToken,
    progress: &dyn ProgressSink,
    mount_provider: &dyn MountProvider,
) -> Result<ScanReport, FatalScanError> {
    scan_directory_with_providers(
        options,
        cancel,
        progress,
        mount_provider,
        std::sync::Arc::new(insights::app_presence::SystemAppPresenceProvider::default()),
    )
}

/// Scan with injectable, read-only mount discovery and application presence.
pub fn scan_directory_with_providers(
    options: &ScanOptions,
    cancel: &CancelToken,
    progress: &dyn ProgressSink,
    mount_provider: &dyn MountProvider,
    app_presence: std::sync::Arc<dyn AppPresenceProvider>,
) -> Result<ScanReport, FatalScanError> {
    if cancel.is_cancelled() {
        return Err(FatalScanError::Cancelled);
    }
    let (table, summary) = match mount_provider.discover_mounts() {
        Ok(mounts) => {
            let table = MountTable::new(mounts);
            let root_mount = table.summary(&options.root_path);
            let message = root_mount.as_ref().filter(|m| m.is_virtual_view).map(|_| {
                "Virtual device view — reported bytes are not host-reclaimable storage.".into()
            });
            let summary = MountDiscoverySummary {
                status: MountDiscoveryStatus::Available,
                message,
                root_mount,
            };
            (table, summary)
        }
        Err(message) => (
            MountTable::default(),
            MountDiscoverySummary {
                message: Some(message),
                ..MountDiscoverySummary::default()
            },
        ),
    };
    aggregator::scan(options, cancel, progress, &table, summary, app_presence)
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_matches_package_version() {
        assert_eq!(super::version(), env!("CARGO_PKG_VERSION"));
    }
}
