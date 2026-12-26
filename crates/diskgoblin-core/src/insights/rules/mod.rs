//! Versioned rule registration.
use super::{ClassificationContext, StorageFinding};
use crate::{DirSummary, FileEntry};
pub mod ai_models;
pub mod caches;
pub mod developer;
pub mod orphaned_apps;
pub trait StorageRule: Send + Sync {
    fn rule_id(&self) -> &'static str;
    fn rule_version(&self) -> u32;
    fn priority(&self) -> u16;
    /// If true, child findings strictly nested beneath a match from this rule are suppressed
    /// so container bundles never double-count or separately recommend sub-components.
    fn owns_subtree(&self) -> bool {
        true
    }
    fn evaluate_dir(
        &self,
        _ctx: &ClassificationContext,
        _dir: &DirSummary,
    ) -> Option<StorageFinding> {
        None
    }
    fn evaluate_file(
        &self,
        _ctx: &ClassificationContext,
        _file: &FileEntry,
    ) -> Option<StorageFinding> {
        None
    }
}

pub fn default_rules() -> Vec<Box<dyn StorageRule>> {
    vec![
        Box::new(caches::RaspberryPiImager),
        Box::new(caches::GoogleUpdater),
        Box::new(caches::Sparkle),
        Box::new(orphaned_apps::ClaudeCowork),
        Box::new(developer::DeveloperStorage),
        Box::new(ai_models::SuperwhisperModels),
        Box::new(ai_models::OllamaModels),
        Box::new(ai_models::LmStudioModels),
        Box::new(ai_models::HuggingFaceHubModels),
    ]
}
