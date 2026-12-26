import { useState } from "react";
import type { FindingCategory, ScanReport, SizeMetric, StorageFinding } from "../types/scan";
import { findAncestorChain, formatBytes, parentPath } from "../lib/treemapLayout";

export const categoryLabels: Record<FindingCategory, string> = {
  regenerable_cache: "Regenerable caches", staged_update: "Staged updates",
  potential_orphaned_app_data: "Potential orphaned app data", optional_app_data: "Optional app data",
  developer_environment: "Developer environments", downloaded_ai_model: "Downloaded AI models",
  protected_or_app_dependency: "Protected / app dependencies",
};
export const reviewLabels = { likely_regenerable: "Likely regenerable", conditional_manual_review: "Manual review", shared_or_uncertain: "Shared / uncertain", do_not_assume_reclaimable: "Do not assume" };
export const metricLabel = (metric: SizeMetric) => metric === "allocated" ? "Allocated (measured)" : "Logical size";
export const findingBytes = (finding: StorageFinding, metric: SizeMetric) => finding.measured_size?.[metric === "allocated" ? "allocated_size" : "apparent_size"];
export type ReviewFilter = "all" | "high" | "likely" | "review";
export type FindingSort = "largest" | "category" | "confidence" | "path";
const confidenceRank = { high: 0, medium: 1, low: 2, unknown: 3 };
export function filteredFindings(findings: StorageFinding[], category: string, review: ReviewFilter, sort: FindingSort, metric: SizeMetric) {
  return findings.filter(f => (category === "all" || f.category === category) && (review === "all" || (review === "high" ? f.confidence === "high" : review === "likely" ? f.reclaimability === "likely_regenerable" : f.confidence === "low" || f.confidence === "unknown" || f.reclaimability !== "likely_regenerable"))).sort((a, b) => {
    const primary = sort === "largest" ? (findingBytes(b, metric) ?? -1) - (findingBytes(a, metric) ?? -1) : sort === "category" ? categoryLabels[a.category].localeCompare(categoryLabels[b.category]) : sort === "confidence" ? confidenceRank[a.confidence] - confidenceRank[b.confidence] : 0;
    return primary || a.path.localeCompare(b.path) || a.id.localeCompare(b.id);
  });
}
export function revealDisabledReason(report: ScanReport | null, path?: string, aggregate = false): string | undefined {
  if (!report || !path || aggregate) return "Select a concrete local path.";
  if (report.mount_discovery?.root_mount?.is_virtual_view) return "Reveal is unavailable for virtual device views.";
  if (!path.startsWith("/") || path.split("/").includes("..")) return "A concrete local path is required.";
  if (report.excluded_mounts?.some(m => path === m.path || path.startsWith(`${m.path.replace(/\/$/, "")}/`))) return "Path belongs to an excluded mount.";
  if (report.errors.some(e => e.path === path && e.kind === "not_found")) return "Path was not found during the scan.";
  return undefined;
}
export function findingLocation(report: ScanReport | null, finding: StorageFinding) {
  if (!report || revealDisabledReason(report, finding.path)) return [];
  return findAncestorChain(report.root, finding.granularity === "file" ? parentPath(finding.path) : finding.path);
}
export function FindingBadges({ finding }: { finding: StorageFinding }) {
  return <span className="finding-badges"><span className="badge">{categoryLabels[finding.category]}</span><span className={`badge confidence-${finding.confidence}`}>{finding.confidence[0].toUpperCase() + finding.confidence.slice(1)}</span><span className="badge">{reviewLabels[finding.reclaimability]}</span>{finding.measured_size?.has_scan_errors && <span className="badge lower-bound">[!] Lower bound</span>}</span>;
}
export function FindingDetails({ finding, metric }: { finding: StorageFinding; metric: SizeMetric }) {
  const bytes = findingBytes(finding, metric);
  return <div className="finding-details" aria-label="Storage classification">
    <strong>{finding.title}</strong>{finding.owner && <p>Owner: {finding.owner}</p>}<FindingBadges finding={finding} />
    <p className="finding-path">{finding.path}</p><p>{metricLabel(metric)}: {bytes === undefined ? "Unknown" : formatBytes(bytes)}</p>
    <p>{finding.size_note}</p><p>{finding.explanation}</p><p>Recommendation: {finding.guidance.recommendation}</p><p>Consequences: {finding.guidance.consequences}</p>
    <h3>Caveats</h3>{finding.guidance.caveats.length ? <ul>{finding.guidance.caveats.map((c, i) => <li key={i}>{c}</li>)}</ul> : <p>No additional caveats supplied.</p>}
    <h3>Evidence</h3><ul>{finding.evidence.map((e, i) => <li key={i}><b>{e.label}:</b> {e.detail}</li>)}</ul>
    {finding.guidance.manual_workflow && <><h3>Manual workflow reference (read-only)</h3><pre>{finding.guidance.manual_workflow}</pre></>}
  </div>;
}
export default function InsightsPanel({ report, metric, selectedId, onSelect }: { report: ScanReport | null; metric: SizeMetric; selectedId?: string; onSelect: (finding: StorageFinding | null) => void }) {
  const [category, setCategory] = useState("all");
  const [review, setReview] = useState<ReviewFilter>("all");
  const [sort, setSort] = useState<FindingSort>("largest");
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  if (!report) return <p className="muted">Run a scan to inspect storage findings alongside the treemap.</p>;
  if (report.mount_discovery?.root_mount?.is_virtual_view) return <p className="muted">Host storage findings are suppressed for virtual device views (devicefs).</p>;
  const findings = report.insights ?? [];
  const categories = [...new Set(findings.map(f => f.category))];
  const filtered = filteredFindings(findings, category, review, sort, metric);
  // The backend resolves subtree ownership before reporting: sum its disjoint findings directly.
  const groups = [...new Set(filtered.map(f => f.category))].map(key => ({ key, rows: filtered.filter(f => f.category === key) }));
  return <div className="insights-panel" onKeyDown={event => {
    if (event.key === "Escape") { event.preventDefault(); onSelect(null); }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    const rows = Array.from(event.currentTarget.querySelectorAll<HTMLButtonElement>("[data-finding-row]"));
    const index = rows.indexOf(event.target as HTMLButtonElement);
    if (index < 0) return;
    event.preventDefault(); rows[(index + (event.key === "ArrowDown" ? 1 : rows.length - 1)) % rows.length]?.focus();
  }}>
    <p className="insights-scope">Whole scan · {findings.length} classified items · Metric: {metricLabel(metric)}</p>
    <p className="muted">Measured allocated bytes are not guaranteed reclaimable space.</p>
    {!!report.excluded_mounts?.length && <p className="scope-notice">{report.excluded_mounts.length} excluded mount(s) omitted from host findings.</p>}
    {!findings.length ? <p>No known storage patterns matched in this scan. Unmatched items remain unclassified and are never presumed safe to remove.</p> : <>
      <div className="insights-controls">
        <label>Category<select value={category} onChange={e => setCategory(e.target.value)}><option value="all">All categories</option>{categories.map(c => <option key={c} value={c}>{categoryLabels[c]}</option>)}</select></label>
        <label>Review / Confidence<select value={review} onChange={e => setReview(e.target.value as ReviewFilter)}><option value="all">All</option><option value="high">High confidence</option><option value="likely">Likely regenerable</option><option value="review">Needs review / Uncertain</option></select></label>
        <label>Sort<select value={sort} onChange={e => setSort(e.target.value as FindingSort)}><option value="largest">Largest measured</option><option value="category">Category</option><option value="confidence">Confidence</option><option value="path">Path</option></select></label>
      </div>
      {!filtered.length && <p role="status">No findings match the current filter. <button onClick={() => { setCategory("all"); setReview("all"); }}>Reset filters</button></p>}
      {groups.map(({ key, rows }) => <section key={key} className="finding-group" aria-label={categoryLabels[key]}>
        <h3><button aria-expanded={!collapsed.has(key)} onClick={() => setCollapsed(old => { const next = new Set(old); if (next.has(key)) next.delete(key); else next.add(key); return next; })}>{categoryLabels[key]} · {formatBytes(rows.reduce((sum, f) => sum + (findingBytes(f, metric) ?? 0), 0))} measured{rows.some(f => !f.measured_size) && " · Unknown sizes omitted"}{rows.some(f => f.measured_size?.has_scan_errors) && " · [!] Lower bound"}</button></h3>
        {!collapsed.has(key) && rows.map(f => <button key={f.id} data-finding-row={f.id} className="finding-row" aria-pressed={selectedId === f.id} onClick={() => onSelect(f)} onKeyDown={event => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); onSelect(f); } }}><strong>{f.title}</strong><span>{findingBytes(f, metric) === undefined ? "Unknown size" : `${formatBytes(findingBytes(f, metric)!)} measured`}</span><FindingBadges finding={f} /><span className="finding-path">{f.path}</span></button>)}
      </section>)}
    </>}
  </div>;
}
