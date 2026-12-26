// Mirrors diskgoblin-core's serde JSON. Rust Option values serialize as null.
// u64/usize values are JSON numbers; values above 2^53 - 1 lose JS precision.
export type MountPolicy = "exclude_virtual" | "include_virtual";
export type MountClass = "local" | "virtual_device" | "unknown";

export type SizeMetric = "allocated" | "apparent";

export interface ScanOptionsDto {
  root_path: string;
  size_metric: SizeMetric;
  one_file_system: boolean;
  mount_policy?: MountPolicy;
  max_depth: number | null;
  top_n: number;
  min_size_bytes: number;
  threads: number;
}

export interface DirSummary {
  path: string;
  depth: number;
  apparent_size: number;
  allocated_size: number;
  file_count: number;
  dir_count: number;
  symlink_count: number;
  error_count: number;
}

export interface DirNode {
  summary: DirSummary;
  children: DirNode[];
}

export interface FileEntry {
  path: string;
  apparent_size: number;
  allocated_size: number;
  is_deduplicated_hardlink: boolean;
}

export type ScanErrorKind = "permission_denied" | "not_found" | "io_error";

export interface ScanErrorRecord {
  path: string;
  kind: ScanErrorKind;
  message: string;
}

export interface ScanReport {
  schema_version: number;
  root_path: string;
  size_metric: SizeMetric;
  duration_ms: number;
  root: DirNode;
  top_directories: DirSummary[];
  top_files: FileEntry[];
  errors: ScanErrorRecord[];
  insights?: StorageFinding[];
  excluded_mounts?: ExcludedMountRecord[];
  mount_discovery?: MountDiscoverySummary;
}

export interface ScanProgress {
  files_seen: number;
  dirs_seen: number;
  symlinks_seen: number;
  errors_seen: number;
  bytes_accumulated: number;
  elapsed_ms: number;
}

export interface ExcludedMountRecord {
  path: string;
  fs_type: string | null;
  reason: "virtual_filesystem" | "one_file_system";
  message: string;
}

export interface RootMountInfo {
  mount_point: string | null;
  fs_type: string | null;
  class: MountClass;
  is_virtual_view: boolean;
}

export interface MountDiscoverySummary {
  status: "available" | "unavailable";
  message: string | null;
  root_mount: RootMountInfo | null;
}

export type FindingCategory = "regenerable_cache" | "staged_update" | "potential_orphaned_app_data" | "optional_app_data" | "developer_environment" | "downloaded_ai_model" | "protected_or_app_dependency";
export type FindingConfidence = "high" | "medium" | "low" | "unknown";
export type ReclaimabilityKind = "likely_regenerable" | "conditional_manual_review" | "shared_or_uncertain" | "do_not_assume_reclaimable";
export type MatchGranularity = "file" | "directory" | "bundle";
export interface MeasuredSize { allocated_size: number; apparent_size: number; file_count: number; has_scan_errors: boolean }
export interface FindingEvidence { label: string; detail: string }
export interface ActionGuidance { recommendation: string; consequences: string; caveats: string[]; manual_workflow?: string | null }
export interface StorageFinding {
  id: string; rule_id: string; rule_version: number;
  category: FindingCategory; confidence: FindingConfidence; reclaimability: ReclaimabilityKind; granularity: MatchGranularity;
  path: string; title: string; owner?: string | null; explanation: string;
  measured_size?: MeasuredSize | null; size_note: string; evidence: FindingEvidence[]; guidance: ActionGuidance;
}
