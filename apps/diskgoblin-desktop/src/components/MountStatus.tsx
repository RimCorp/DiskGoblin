import type { ScanReport } from "../types/scan";

export function VirtualRootBanner({ report }: { report: ScanReport | null }) {
  return report?.mount_discovery?.root_mount?.is_virtual_view
    ? <p role="status" className="notice">Virtual device view — reported bytes are not host-reclaimable storage.</p>
    : null;
}

/** Intentional scope exclusions stay separate from inaccessible-path errors. */
export default function MountStatus({ report }: { report: ScanReport | null }) {
  if (!report) return null;
  const mounts = report.excluded_mounts ?? [];
  return <div aria-label="Mount scope">
    {report.mount_discovery?.status !== "available" && <span title={report.mount_discovery?.message ?? undefined}>Mount discovery unavailable; scope unverified. </span>}
    {mounts.length > 0 && <details><summary>Excluded mounts: {mounts.length}</summary><ul>
      {mounts.map(mount => <li key={mount.path}>{mount.path} ({mount.fs_type ?? "unknown"}): {mount.message}</li>)}
    </ul></details>}
  </div>;
}
