import { isValidElement } from "react";
import type { ReactElement, ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";
import InsightsPanel, { categoryLabels, filteredFindings, findingBytes, FindingDetails, findingLocation, revealDisabledReason } from "../InsightsPanel";
import TopItemsPanel from "../TopItemsPanel";
import App from "../../App";
import { createMockScanReport } from "../../lib/ipc";

// Exercise event handlers and state transitions with the existing Node-only toolchain.
// Rendering markup still uses React's real server renderer outside this harness.
const hooks = vi.hoisted(() => ({ active: false, slots: [] as unknown[], cursor: 0 }));
vi.mock("react", async importOriginal => {
  const actual = await importOriginal<typeof import("react")>();
  return { ...actual,
    useState: (initial: unknown) => {
      if (!hooks.active) return actual.useState(initial);
      const index = hooks.cursor++;
      if (!(index in hooks.slots)) hooks.slots[index] = typeof initial === "function" ? initial() : initial;
      return [hooks.slots[index], (value: unknown) => { hooks.slots[index] = typeof value === "function" ? value(hooks.slots[index]) : value; }];
    },
    useRef: (initial: unknown) => {
      if (!hooks.active) return actual.useRef(initial);
      const index = hooks.cursor++;
      if (!(index in hooks.slots)) hooks.slots[index] = { current: initial };
      return hooks.slots[index];
    },
    useEffect: (...args: Parameters<typeof actual.useEffect>) => { if (!hooks.active) actual.useEffect(...args); },
  };
});
function tree(render: () => ReactElement) {
  hooks.active = true; hooks.cursor = 0;
  try { return render(); } finally { hooks.active = false; }
}
function elements(node: ReactNode, predicate: (element: ReactElement) => boolean): ReactElement[] {
  if (Array.isArray(node)) return node.flatMap(n => elements(n, predicate));
  if (!isValidElement(node)) return [];
  return [...(predicate(node) ? [node] : []), ...elements(node.props.children, predicate)];
}
const byText = (node: ReactNode, label: string) => elements(node, e => e.type === "button" && e.props.children === label)[0];
beforeEach(() => { hooks.slots = []; hooks.cursor = 0; });

describe("whole-scan findings", () => {
  it("groups backend findings once with measured subtotals and partial-error warnings", () => {
    const report = createMockScanReport();
    const cache = report.insights![0];
    report.insights!.push({ ...cache, id: "second-cache", path: `${cache.path}-second` });
    const html = renderToStaticMarkup(<InsightsPanel report={report} metric="allocated" onSelect={() => {}} />);
    expect(html).toContain("Whole scan · 5 classified items · Metric: Allocated (measured)");
    expect(html).toContain("Regenerable caches · 128 MiB measured");
    expect(html.match(/data-finding-row=/g)).toHaveLength(5);
    expect(html.match(/aria-expanded="true"/g)).toHaveLength(4);
    expect(html).toContain("[!] Lower bound");
    for (const category of Object.values(categoryLabels).filter(c => !["Staged updates", "Optional app data", "Protected / app dependencies"].includes(c))) expect(html).toContain(category);
    const paths = createMockScanReport().insights!.map(f => f.path);
    expect(paths.every((p, i) => paths.every((q, j) => i === j || !p.startsWith(`${q}/`)))).toBe(true);
    expect(html).not.toMatch(/Guaranteed Reclaimable Total|free up|will free/);
  });

  it("sorts and filters without mutating report findings; metrics change the order", () => {
    const findings = createMockScanReport().insights!;
    findings[0].measured_size!.apparent_size = 10 ** 10;
    const original = findings.map(f => f.id);
    expect(filteredFindings(findings, "all", "all", "largest", "allocated")[0].category).toBe("developer_environment");
    expect(filteredFindings(findings, "all", "all", "largest", "apparent")[0]).toBe(findings[0]);
    expect(filteredFindings(findings, "all", "high", "confidence", "allocated")).toEqual([findings[0]]);
    expect(filteredFindings(findings, "all", "likely", "path", "allocated")).toEqual([findings[0]]);
    expect(filteredFindings(findings, "all", "review", "confidence", "allocated")).toHaveLength(3);
    expect(filteredFindings(findings, "regenerable_cache", "review", "category", "allocated")).toEqual([]);
    expect(filteredFindings(findings, "all", "all", "category", "allocated")[0].category).toBe("developer_environment");
    const paths = filteredFindings(findings, "all", "all", "path", "allocated").map(f => f.path);
    expect(paths).toEqual([...paths].sort((a, b) => a.localeCompare(b)));
    expect(findings.map(f => f.id)).toEqual(original);
  });

  it("updates filters, resets an empty result and collapses sections", () => {
    const props = { report: createMockScanReport(), metric: "allocated" as const, onSelect: vi.fn() };
    const render = () => tree(() => InsightsPanel(props));
    let view = render();
    const selects = elements(view, e => e.type === "select");
    selects[0].props.onChange({ target: { value: "regenerable_cache" } });
    selects[1].props.onChange({ target: { value: "review" } });
    view = render();
    expect(elements(view, e => !!e.props["data-finding-row"])).toHaveLength(0);
    byText(view, "Reset filters").props.onClick();
    view = render();
    expect(elements(view, e => !!e.props["data-finding-row"])).toHaveLength(4);
    elements(view, e => e.props["aria-expanded"] === true)[0].props.onClick();
    view = render();
    expect(elements(view, e => e.props["aria-expanded"] === false)).toHaveLength(1);
    expect(elements(view, e => !!e.props["data-finding-row"])).toHaveLength(3);
  });

  it("renders metric changes, unknown sizes and neutral low/unknown confidence", () => {
    const report = createMockScanReport();
    report.insights![0].measured_size = null;
    const html = renderToStaticMarkup(<InsightsPanel report={report} metric="apparent" onSelect={() => {}} />);
    expect(html).toContain("Metric: Logical size");
    expect(html).toContain("2 GiB measured");
    expect(html).toContain("Unknown size");
    expect(html).toContain("Unknown sizes omitted");
    expect(html).toContain('class="badge confidence-unknown"');
    expect(html).toContain('class="badge confidence-low"');
    expect(findingBytes(report.insights![0], "allocated")).toBeUndefined();
  });

  it("distinguishes no scan, unmatched, virtual and excluded scope", () => {
    const render = (report: ReturnType<typeof createMockScanReport> | null) => renderToStaticMarkup(<InsightsPanel report={report} metric="allocated" onSelect={() => {}} />);
    expect(render(null)).toContain("Run a scan");
    const report = createMockScanReport(); report.insights = [];
    expect(render(report)).toContain("Unmatched items remain unclassified");
    report.excluded_mounts = [{ path: "/mock/home/device", fs_type: "devicefs", reason: "virtual_filesystem", message: "Excluded" }];
    expect(render(report)).toContain("1 excluded mount(s) omitted from host findings.");
    report.mount_discovery!.root_mount = { mount_point: "/mock/home", fs_type: "devicefs", class: "virtual_device", is_virtual_view: true };
    expect(render(report)).toContain("Host storage findings are suppressed");
    expect(render(report)).not.toContain("data-finding-row");
  });

  it("supports arrow focus across visible rows, activation, Escape and tab semantics", () => {
    const report = createMockScanReport(); const onSelect = vi.fn();
    const view = tree(() => InsightsPanel({ report, metric: "allocated", onSelect }));
    const rows = elements(view, e => !!e.props["data-finding-row"]);
    rows[0].props.onClick(); expect(onSelect).toHaveBeenCalledWith(report.insights![2]);
    for (const key of ["Enter", " "]) rows[1].props.onKeyDown({ key, preventDefault: vi.fn() });
    expect(onSelect).toHaveBeenLastCalledWith(report.insights![1]);
    const focusRows = [ { focus: vi.fn() }, { focus: vi.fn() } ];
    const event = { key: "ArrowDown", target: focusRows[0], currentTarget: { querySelectorAll: () => focusRows }, preventDefault: vi.fn() };
    view.props.onKeyDown(event); expect(focusRows[1].focus).toHaveBeenCalledOnce();
    view.props.onKeyDown({ ...event, key: "ArrowUp" }); expect(focusRows[1].focus).toHaveBeenCalledTimes(2);
    view.props.onKeyDown({ ...event, key: "Escape" }); expect(onSelect).toHaveBeenLastCalledWith(null);
    const tabs = renderToStaticMarkup(<TopItemsPanel report={report} metric="allocated" tab="insights" onTabChange={() => {}} />);
    expect(tabs).toContain('role="tablist"');
    expect(tabs).toMatch(/role="tab" aria-selected="true"[^>]*>Insights \(4\)/);
  });
});

describe("finding inspector and navigation", () => {
  it("renders all read-only guidance, evidence and metric details", () => {
    const finding = createMockScanReport().insights![2];
    const html = renderToStaticMarkup(<FindingDetails finding={finding} metric="allocated" />);
    for (const text of [finding.title, finding.owner!, finding.path, finding.explanation, finding.size_note, finding.guidance.recommendation, finding.guidance.consequences, finding.guidance.manual_workflow!, finding.evidence[0].detail, finding.guidance.caveats[0], "[!] Lower bound", "Allocated (measured): 2 GiB"]) expect(html).toContain(text.replaceAll("'", "&#x27;"));
    expect(html).not.toContain("<button");
  });

  it("resolves directories and file parents even when files are outside top_files", () => {
    const report = createMockScanReport(); const finding = report.insights![0];
    expect(findingLocation(report, finding).at(-1)?.summary.path).toBe(finding.path);
    expect(findingLocation(report, { ...finding, path: `${finding.path}/unranked.dat`, granularity: "file" }).at(-1)?.summary.path).toBe(finding.path);
    for (const path of ["/elsewhere", `${finding.path}/deeper/not-loaded`]) expect(findingLocation(report, { ...finding, path })).toEqual([]);
  });

  it("blocks reveal for excluded, virtual, aggregate, missing and nonlocal paths", () => {
    const report = createMockScanReport(); const path = report.insights![0].path;
    expect(revealDisabledReason(report, path)).toBeUndefined();
    expect(revealDisabledReason(report, path, true)).toContain("concrete");
    expect(revealDisabledReason(report, "https://example.invalid")).toContain("local");
    expect(revealDisabledReason(report, "/mock/../outside")).toContain("local");
    report.errors.push({ path, kind: "not_found", message: "gone" });
    expect(revealDisabledReason(report, path)).toContain("not found"); report.errors.pop();
    report.excluded_mounts = [{ path, fs_type: "devicefs", reason: "virtual_filesystem", message: "scope" }];
    expect(revealDisabledReason(report, `${path}/child`)).toContain("excluded");
    expect(revealDisabledReason(report, `${path}-different`)).toBeUndefined();
    report.mount_discovery!.root_mount = { mount_point: "/mock/home", fs_type: "devicefs", class: "virtual_device", is_virtual_view: true };
    expect(revealDisabledReason(report, path)).toContain("virtual");
  });

  it("synchronizes App finding selection, Locate, ranked selection and Escape clearing", async () => {
    vi.useFakeTimers();
    let view = tree(App);
    const scan = elements(view, e => typeof e.props.onScan === "function")[0];
    await scan.props.onScan();
    await vi.runAllTimersAsync();
    vi.useRealTimers();
    view = tree(App);
    let panel = elements(view, e => e.type === TopItemsPanel)[0];
    expect(panel.props.tab).toBe("directories");
    const finding = panel.props.report.insights[2];
    panel.props.onSelectFinding(finding);
    view = tree(App);
    expect(elements(view, e => e.type === FindingDetails)[0].props.finding).toBe(finding);
    byText(view, "Locate in Treemap").props.onClick();
    view = tree(App);
    panel = elements(view, e => e.type === TopItemsPanel)[0];
    expect(panel.props.viewedFolder.summary.path).toBe(finding.path);
    expect(panel.props.selectedId).toBe(finding.path);
    panel.props.onSelectFinding(null);
    view = tree(App);
    expect(elements(view, e => e.type === FindingDetails)).toHaveLength(0);
    expect(byText(view, "Reveal in Finder").props.disabled).toBe(true);
    const item = { id: finding.path, path: finding.path, isAggregate: false, name: "fixture", allocated_size: 0, apparent_size: 0 };
    elements(view, e => e.type === TopItemsPanel)[0].props.onSelectItem(item);
    view = tree(App);
    expect(elements(view, e => e.type === FindingDetails)[0].props.finding).toBe(finding);
    elements(view, e => typeof e.props.onMetricChange === "function")[0].props.onMetricChange("apparent");
    view = tree(App);
    expect(elements(view, e => e.type === FindingDetails)[0].props.metric).toBe("apparent");
    elements(view, e => e.type === TopItemsPanel)[0].props.onSelectFinding({ ...finding, path: `${finding.path}/not-loaded` });
    view = tree(App);
    expect(byText(view, "Locate in Treemap").props.disabled).toBe(true);
    expect(byText(view, "Locate in Treemap").props.title).toContain("outside loaded tree depth");
  });
});
