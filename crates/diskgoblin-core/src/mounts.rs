//! Read-only, safe mount discovery and conservative traversal policy.
use crate::{MountPolicy, RawMetadata, ScanOptions};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MountClass {
    Local,
    VirtualDevice,
    #[default]
    Unknown,
}

impl MountClass {
    pub fn from_fs_type(fs_type: &str) -> Self {
        match fs_type.to_ascii_lowercase().as_str() {
            "devicefs" => Self::VirtualDevice,
            "apfs" | "hfs" | "ext2" | "ext3" | "ext4" | "xfs" | "btrfs" | "zfs" | "tmpfs"
            | "ntfs" | "exfat" | "msdos" | "vfat" => Self::Local,
            _ => Self::Unknown,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MountInfo {
    pub mount_point: PathBuf,
    pub fs_type: String,
    pub device_id: Option<u64>,
    pub source: Option<String>,
    pub class: MountClass,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MountExclusionReason {
    VirtualFilesystem,
    OneFileSystem,
}
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExcludedMountRecord {
    pub path: PathBuf,
    pub fs_type: Option<String>,
    pub reason: MountExclusionReason,
    pub message: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MountDiscoveryStatus {
    Available,
    #[default]
    Unavailable,
}
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct RootMountInfo {
    pub mount_point: Option<PathBuf>,
    pub fs_type: Option<String>,
    pub class: MountClass,
    pub is_virtual_view: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct MountDiscoverySummary {
    pub status: MountDiscoveryStatus,
    pub message: Option<String>,
    pub root_mount: Option<RootMountInfo>,
}
pub trait MountProvider: Send + Sync {
    fn discover_mounts(&self) -> Result<Vec<MountInfo>, String>;
}
pub struct SystemMountProvider;
impl MountProvider for SystemMountProvider {
    fn discover_mounts(&self) -> Result<Vec<MountInfo>, String> {
        system_mounts()
    }
}

fn normalized(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    let mut result = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            _ => result.push(component.as_os_str()),
        }
    }
    result
}
fn resolved(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| normalized(path))
}

/// Prepared once per scan; path matching takes precedence over device aliases.
#[derive(Default)]
pub struct MountTable {
    mounts: Vec<(MountInfo, PathBuf, PathBuf)>,
}
impl MountTable {
    pub fn new(mounts: Vec<MountInfo>) -> Self {
        let mut mounts: Vec<_> = mounts
            .into_iter()
            .map(|mut m| {
                m.class = MountClass::from_fs_type(&m.fs_type);
                let normalized = normalized(&m.mount_point);
                let canonical = resolved(&m.mount_point);
                (m, normalized, canonical)
            })
            .collect();
        mounts.sort_by(|a, b| {
            b.1.components()
                .count()
                .cmp(&a.1.components().count())
                .then_with(|| a.1.cmp(&b.1))
        });
        Self { mounts }
    }
    pub fn lookup(&self, path: &Path, device: Option<u64>) -> Option<&MountInfo> {
        if self.mounts.is_empty() {
            return None;
        }
        let canonical = resolved(path);
        let path = normalized(path);
        let by_path = self
            .mounts
            .iter()
            .find(|(_, normal, real)| path.starts_with(normal) || canonical.starts_with(real));
        let by_device = || {
            self.mounts.iter().find(|(m, normal, real)| {
                device.is_some()
                    && m.device_id == device
                    && !normal.starts_with(&path)
                    && !real.starts_with(&canonical)
            })
        };
        // Exact mount paths remain authoritative even for injected metadata.
        // Otherwise a different device can identify an alias below a local root.
        let found = match by_path {
            Some((m, normal, real))
                if normal != &path
                    && real != &canonical
                    && device.is_some()
                    && m.device_id != device =>
            {
                by_device().or(by_path)
            }
            Some(_) => by_path,
            None => by_device(),
        };
        found.map(|(m, _, _)| m)
    }
    pub fn summary(&self, root: &Path) -> Option<RootMountInfo> {
        self.lookup(root, device_id(root)).map(|m| RootMountInfo {
            mount_point: Some(m.mount_point.clone()),
            fs_type: Some(m.fs_type.clone()),
            class: m.class,
            is_virtual_view: m.class == MountClass::VirtualDevice,
        })
    }
    pub(crate) fn exclusion(
        &self,
        options: &ScanOptions,
        path: &Path,
        raw: RawMetadata,
        root_device: Option<u64>,
    ) -> Option<ExcludedMountRecord> {
        let device = raw.file_id.map(|id| id.device_id);
        // A device fallback must never mistake synthetic siblings (or shared
        // device mount aliases) for a nested mount on the root's own device.
        let mount = self.lookup(path, device.filter(|d| Some(*d) != root_device));
        let root_mount = self.lookup(&options.root_path, root_device);
        let same_root_mount = mount
            .zip(root_mount)
            .is_some_and(|(a, b)| a.mount_point == b.mount_point);
        let reason = if options.mount_policy == MountPolicy::ExcludeVirtual
            && mount.is_some_and(|m| m.class == MountClass::VirtualDevice)
            && !same_root_mount
        {
            MountExclusionReason::VirtualFilesystem
        } else if options.one_file_system
            && matches!((root_device, device), (Some(a), Some(b)) if a != b)
        {
            MountExclusionReason::OneFileSystem
        } else {
            return None;
        };
        let message = match reason {
            MountExclusionReason::VirtualFilesystem => {
                "Virtual device filesystem excluded; use --include-virtual-mounts to include it."
            }
            MountExclusionReason::OneFileSystem => {
                "Filesystem boundary excluded by --one-file-system."
            }
        };
        Some(ExcludedMountRecord {
            path: path.to_owned(),
            fs_type: mount.map(|m| m.fs_type.clone()),
            reason,
            message: message.into(),
        })
    }
}
fn device_id(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::symlink_metadata(path).ok().map(|m| m.dev())
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}
#[cfg(any(target_os = "macos", target_os = "linux", test))]
fn mount(point: PathBuf, fs_type: &str, source: &str) -> MountInfo {
    MountInfo {
        device_id: device_id(&point),
        mount_point: point,
        fs_type: fs_type.into(),
        source: Some(source.into()),
        class: MountClass::from_fs_type(fs_type),
    }
}
#[cfg(any(target_os = "macos", test))]
fn parse_macos(text: &str) -> Vec<MountInfo> {
    text.lines()
        .filter_map(|line| {
            let (paths, flags) = line.strip_suffix(')')?.rsplit_once(" (")?;
            let (source, point) = paths.rsplit_once(" on ")?;
            let fs_type = flags.split(',').next()?.trim();
            if point.is_empty() || fs_type.is_empty() {
                return None;
            }
            Some(mount(point.into(), fs_type, source))
        })
        .collect()
}
#[cfg(any(target_os = "linux", test))]
fn unescape(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && bytes[i + 1..i + 4]
                .iter()
                .all(|b| (b'0'..=b'7').contains(b))
        {
            let value = (u16::from(bytes[i + 1] - b'0') * 64)
                + (u16::from(bytes[i + 2] - b'0') * 8)
                + u16::from(bytes[i + 3] - b'0');
            if let Ok(value) = u8::try_from(value) {
                out.push(value);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
#[cfg(any(target_os = "linux", test))]
fn parse_linux(text: &str, mountinfo: bool) -> Vec<MountInfo> {
    text.lines()
        .filter_map(|line| {
            let (point, fs_type, source) = if mountinfo {
                let (left, right) = line.split_once(" - ")?;
                let left: Vec<_> = left.split_whitespace().collect();
                let right: Vec<_> = right.split_whitespace().collect();
                (*left.get(4)?, *right.first()?, *right.get(1)?)
            } else {
                let fields: Vec<_> = line.split_whitespace().collect();
                (*fields.get(1)?, *fields.get(2)?, *fields.first()?)
            };
            Some(mount(unescape(point).into(), fs_type, &unescape(source)))
        })
        .collect()
}
#[cfg(target_os = "macos")]
fn system_mounts() -> Result<Vec<MountInfo>, String> {
    let output = std::process::Command::new("/sbin/mount")
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!("/sbin/mount failed: {}", output.status));
    }
    let text = String::from_utf8(output.stdout).map_err(|e| e.to_string())?;
    let mounts = parse_macos(&text);
    if mounts.is_empty() {
        Err("No mount records could be parsed".into())
    } else {
        Ok(mounts)
    }
}
#[cfg(target_os = "linux")]
fn system_mounts() -> Result<Vec<MountInfo>, String> {
    if let Ok(text) = std::fs::read_to_string("/proc/self/mountinfo") {
        let mounts = parse_linux(&text, true);
        if !mounts.is_empty() {
            return Ok(mounts);
        }
    }
    let text = std::fs::read_to_string("/proc/mounts").map_err(|e| e.to_string())?;
    let mounts = parse_linux(&text, false);
    if mounts.is_empty() {
        Err("No mount records could be parsed".into())
    } else {
        Ok(mounts)
    }
}
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn system_mounts() -> Result<Vec<MountInfo>, String> {
    Err("Mount discovery unavailable on this platform".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parsers_and_classification() {
        let mounts = parse_macos("source with spaces on source on /missing/path with spaces (DeViCeFs, local, read-only)\ninvalid");
        assert_eq!(mounts.len(), 1);
        assert_eq!(
            mounts[0].mount_point,
            Path::new("/missing/path with spaces")
        );
        assert_eq!(
            mounts[0].source.as_deref(),
            Some("source with spaces on source")
        );
        assert_eq!(mounts[0].class, MountClass::VirtualDevice);
        let mounts = parse_linux(
            "36 25 0:32 / /missing/my\\040mount rw - ext4 /dev/a\\040b rw",
            true,
        );
        assert_eq!(mounts[0].mount_point, Path::new("/missing/my mount"));
        assert_eq!(mounts[0].source.as_deref(), Some("/dev/a b"));
        assert_eq!(mounts[0].class, MountClass::Local);
        assert_eq!(
            parse_linux("device /missing/path devicefs rw 0 0", false)[0].class,
            MountClass::VirtualDevice
        );
        assert_eq!(MountClass::from_fs_type("devfs"), MountClass::Unknown);
        assert_eq!(MountClass::from_fs_type("fuse"), MountClass::Unknown);
    }
}
