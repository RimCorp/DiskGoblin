# Authoring storage rules

Add a module under `crates/diskgoblin-core/src/insights/rules/` implementing
`StorageRule`, then register it in `default_rules()`. Traversal and presentation
need no per-rule changes. The public model, context and trait are the shared
contract for downstream classifiers.

Give each rule a stable, unique `rule_id` and increment `rule_version` when
matching, evidence or guidance changes. Higher priority wins exact-path
collisions; equal priorities select the lexicographically smaller rule ID.
`owns_subtree()` defaults to true: a matched owner suppresses strictly nested
findings regardless of priority. Return false only when separately reporting
nested findings is appropriate. Do not manually sum overlapping measurements.

Use `ClassificationContext::relative_to_home` or `matches_home_path` to anchor
paths to a known user home and the scan scope. OS home layouts are recognized;
a scan rooted at a directory containing a real `Library` or `.cache` directory
also establishes a synthetic/custom home anchor. Sub-scans retain the ancestor
anchor. Tests can explicitly use `with_user_home`. Never match a bare filename,
extension, or arbitrary suffix anywhere on disk. Symlinks are not candidates.

Evaluate directories on their completed `DirSummary`, and specific files on
`FileEntry`. Collection occurs before max-depth pruning and top-N selection.
Do not retain unmatched entries, recursively traverse, probe processes, execute
commands, access networks or change files. The collector skips deduplicated file
links and virtual roots; directory measurements already use deduplicated totals.
Use `read_bounded_metadata_file` for small, bounded optional metadata: it rejects
symlink components and nonregular files, and bounds the actual read. Concurrent
filesystem replacement is subject to the same best-effort limitations as traversal.
Missing metadata stays unknown. Inject application checks through
`AppPresenceProvider`; the default `SystemAppPresenceProvider` probes
`/Applications` and `$HOME/Applications` on macOS using read-only metadata.
Unsupported or inaccessible locations produce `Unknown` rather than inferred
absence. Tests must inject a provider or synthetic search directories;
`NoopAppPresenceProvider` always reports `Unknown`.

Populate evidence, confidence, explanation, recommendation, consequences and
qualitative `ReclaimabilityKind` independently of byte measurements. Copy both
measured metrics and scan-error status. Use `MEASURED_BYTES_CAVEAT` as the size
note and describe incomplete measurements as lower bounds. Use “Allocated
(measured)” and “Logical size” labels. Never predict a disk-space gain or add a
numeric reclaim estimate. Findings are explanations for manual review.

Test with `FixtureBuilder` or `TempDir`: positive anchored paths, near-miss
negative paths, symlinks, deep paths below max depth, hard links, scan errors,
virtual mounts, precedence and subtree ownership, both metrics, deterministic
sequential/parallel equivalence, and unchanged fixture contents/metadata after
scanning. Use an injected mount provider, never host application installations.
Run the workspace fmt, Clippy and test gates, plus desktop tests/build when
changing presentation. No dependencies or unsafe code are needed.
