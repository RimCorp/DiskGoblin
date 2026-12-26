//! Deterministic streaming storage intelligence; retains only matched candidates.
pub mod app_presence;
pub mod context;
pub mod model;
pub mod plist;
pub mod rules;
use crate::{DirSummary, FileEntry, SizeMetric};
pub use context::*;
pub use model::*;
pub use rules::StorageRule;
use std::cmp::Reverse;

pub struct RuleRegistry {
    pub rules: Vec<Box<dyn StorageRule>>,
}
impl Default for RuleRegistry {
    fn default() -> Self {
        Self::new(rules::default_rules())
    }
}
impl RuleRegistry {
    pub fn new(rules: Vec<Box<dyn StorageRule>>) -> Self {
        Self { rules }
    }
}
struct Candidate {
    finding: StorageFinding,
    priority: u16,
    owns_subtree: bool,
}
pub struct InsightCollector {
    context: ClassificationContext,
    registry: RuleRegistry,
    candidates: Vec<Candidate>,
    enabled: bool,
}
impl InsightCollector {
    pub fn new(context: ClassificationContext, registry: RuleRegistry, enabled: bool) -> Self {
        Self {
            context,
            registry,
            candidates: vec![],
            enabled,
        }
    }
    pub fn evaluate_dir(&mut self, dir: &DirSummary) {
        if !self.enabled {
            return;
        }
        for rule in &self.registry.rules {
            if let Some(finding) = rule.evaluate_dir(&self.context, dir) {
                self.candidates.push(Candidate {
                    finding,
                    priority: rule.priority(),
                    owns_subtree: rule.owns_subtree(),
                });
            }
        }
    }
    pub fn evaluate_file(&mut self, file: &FileEntry) {
        if !self.enabled || file.is_deduplicated_hardlink {
            return;
        }
        for rule in &self.registry.rules {
            if let Some(finding) = rule.evaluate_file(&self.context, file) {
                self.candidates.push(Candidate {
                    finding,
                    priority: rule.priority(),
                    owns_subtree: rule.owns_subtree(),
                });
            }
        }
    }
    pub fn finalize(mut self, metric: SizeMetric) -> Vec<StorageFinding> {
        self.candidates.sort_by(|a, b| {
            a.finding.path.cmp(&b.finding.path).then_with(|| {
                (b.priority, Reverse(&b.finding.rule_id))
                    .cmp(&(a.priority, Reverse(&a.finding.rule_id)))
            })
        });
        self.candidates
            .dedup_by(|a, b| a.finding.path == b.finding.path);
        let mut retained: Vec<Candidate> = vec![];
        for candidate in self.candidates {
            if !retained.iter().any(|p| {
                p.owns_subtree
                    && candidate.finding.path != p.finding.path
                    && candidate.finding.path.starts_with(&p.finding.path)
            }) {
                retained.push(candidate);
            }
        }
        let mut findings: Vec<_> = retained.into_iter().map(|c| c.finding).collect();
        let size = |f: &StorageFinding| {
            f.measured_size
                .as_ref()
                .map(|m| metric.select(m.apparent_size, m.allocated_size))
        };
        findings.sort_by(|a, b| {
            size(b)
                .cmp(&size(a))
                .then_with(|| a.path.cmp(&b.path))
                .then_with(|| a.rule_id.cmp(&b.rule_id))
        });
        findings
    }
}
