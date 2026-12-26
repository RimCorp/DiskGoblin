import type { DirNode, ScanReport, SizeMetric, StorageFinding } from "../types/scan";
import { findAncestorChain, formatBytes, getImmediateFiles, getImmediateFolders } from "../lib/treemapLayout";
import type { ImmediateChildItem } from "../lib/treemapLayout";
import { ItemIcon } from "./ScanToolbar";
import InsightsPanel from "./InsightsPanel";
export { relativePercent } from "../lib/treemapLayout";
export type TopItemsTab = "directories" | "files" | "insights";
export function formatPercent(percentage: number): string { return `${percentage.toFixed(1)}%`; }
export function resolveDirectoryNode(root: DirNode, path: string): DirNode | null {
  const chain = findAncestorChain(root, path);
  return chain[chain.length - 1] ?? null;
}
export interface TopItemsPanelProps {
  report: ScanReport | null;
  viewedFolder?: DirNode | null;
  metric: SizeMetric;
  tab: TopItemsTab;
  onTabChange: (tab: TopItemsTab) => void;
  selectedFinding?: StorageFinding | null;
  onSelectFinding?: (finding: StorageFinding | null) => void;
  selectedId?: string | null;
  onSelectItem?: (item: ImmediateChildItem) => void;
  onOpenDirectory?: (node: DirNode) => void;
}
export default function TopItemsPanel({ report, viewedFolder = report?.root, metric, tab, onTabChange, selectedId, onSelectItem, onOpenDirectory, selectedFinding, onSelectFinding }: TopItemsPanelProps) {
  const items = viewedFolder ? tab === "directories" ? getImmediateFolders(viewedFolder, metric) : getImmediateFiles(viewedFolder, report, metric) : [];
  return <section className="panel top-items" aria-label="Largest items">
    <div className="panel-heading"><h2>Largest items</h2><div role="tablist" aria-label="Largest items filter" className="segmented">
      {(["directories", "files", "insights"] as const).map(value => <button key={value} role="tab" aria-selected={tab === value} id={`largest-tab-${value}`} aria-controls={`largest-items-${value}`} tabIndex={tab === value ? 0 : -1} data-testid={`tab-${value}`} onClick={() => onTabChange(value)} onKeyDown={event => {
        const tabs: TopItemsTab[] = ["directories", "files", "insights"];
        const next = event.key === "ArrowRight" ? (tabs.indexOf(value) + 1) % tabs.length : event.key === "ArrowLeft" ? (tabs.indexOf(value) + tabs.length - 1) % tabs.length : event.key === "Home" ? 0 : event.key === "End" ? tabs.length - 1 : -1;
        if (next < 0) return;
        event.preventDefault(); onTabChange(tabs[next]);
        event.currentTarget.parentElement?.querySelectorAll<HTMLButtonElement>('[role="tab"]')[next]?.focus();
      }}>{value === "directories" ? "Folders" : value === "files" ? "Files" : `Insights${report?.insights?.length ? ` (${report.insights.length})` : ""}`}</button>)}
    </div></div>
    <div className="items-scroll" role="tabpanel" id={`largest-items-${tab}`} aria-labelledby={`largest-tab-${tab}`}>
      {tab === "insights" ? <InsightsPanel report={report} metric={metric} selectedId={selectedFinding?.id} onSelect={onSelectFinding ?? (() => {})} /> : <>
      {report && <p className="muted">Viewed folder · {viewedFolder?.summary.path}</p>}
      {!report ? <p className="muted">Run a scan to rank the largest directories and files.</p> : items.length === 0 ? <p className="muted">No immediate {tab === "directories" ? "folders" : "files"} in this folder.</p> : items.map((item, index) => <button
        className="item-row" key={item.id} data-testid={tab === "directories" ? "top-directory-row" : "top-file-row"}
        data-path={item.path} data-selected={selectedId === item.id ? "true" : "false"} aria-pressed={selectedId === item.id}
        title={item.isAggregate ? `${item.name} — unranked direct files` : item.path}
        onClick={() => onSelectItem?.(item)} onDoubleClick={() => { if (item.node) onOpenDirectory?.(item.node); }}
        onKeyDown={event => { if (event.key === "Enter" && item.node) { event.preventDefault(); onOpenDirectory?.(item.node); } }}>
        <span className="rank">{index + 1}.</span><ItemIcon file={item.kind === "file"} />
        <span className="item-details"><strong>{item.name}</strong><span className="bar-track"><span data-testid="size-bar" data-percent={item.percentage.toFixed(1)} style={{ width: `${item.percentage}%` }} /></span></span>
        <span className="item-size">{formatBytes(item.bytes)}<small>{formatPercent(item.percentage)}</small></span>
      </button>)}
    </>}
    </div>
  </section>;
}
