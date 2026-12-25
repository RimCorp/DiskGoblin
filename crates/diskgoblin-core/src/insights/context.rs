//! Explicit anchors and bounded read-only metadata access.
use std::{
    io::{self, Read},
    path::{Component, Path, PathBuf},
    sync::Arc,
};
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppPresence {
    Detected {
        locations: Vec<PathBuf>,
        searched_locations: Vec<PathBuf>,
    },
    NotFoundInSearchedLocations {
        searched_locations: Vec<PathBuf>,
    },
    Unknown {
        reason: String,
        searched_locations: Vec<PathBuf>,
    },
}

pub trait AppPresenceProvider: Send + Sync {
    fn check_app_presence(&self, app_bundle_names: &[&str]) -> AppPresence;
}

#[derive(Default)]
pub struct NoopAppPresenceProvider;
impl AppPresenceProvider for NoopAppPresenceProvider {
    fn check_app_presence(&self, _: &[&str]) -> AppPresence {
        AppPresence::Unknown {
            reason: "Application presence unavailable".into(),
            searched_locations: vec![],
        }
    }
}

pub struct ClassificationContext {
    pub scan_root: PathBuf,
    pub user_home: Option<PathBuf>,
    pub app_presence: Arc<dyn AppPresenceProvider>,
}
impl ClassificationContext {
    /// Recognize OS home layouts, or an explicit scan/ancestor root containing
    /// a real Library or .cache directory (including synthetic fixture homes).
    /// Call with_user_home when a custom home has no standard app-data directory.
    pub fn new(scan_root: PathBuf) -> Self {
        let user_home = scan_root
            .ancestors()
            .find(|p| {
                p.parent().is_some_and(|parent| {
                    parent == Path::new("/Users") || parent == Path::new("/home")
                }) || *p == Path::new("/root")
            })
            .map(Path::to_path_buf)
            .or_else(|| {
                scan_root
                    .ancestors()
                    .find(|p| {
                        ["Library", ".cache"].iter().any(|name| {
                            std::fs::symlink_metadata(p.join(name)).is_ok_and(|m| m.is_dir())
                        })
                    })
                    .map(Path::to_path_buf)
            });
        Self {
            scan_root,
            user_home,
            app_presence: Arc::new(NoopAppPresenceProvider),
        }
    }
    pub fn with_user_home(scan_root: PathBuf, user_home: PathBuf) -> Self {
        Self {
            user_home: Some(user_home),
            ..Self::new(scan_root)
        }
    }
    pub fn relative_to_home<'a>(&self, path: &'a Path) -> Option<&'a Path> {
        if !path.starts_with(&self.scan_root)
            || path.components().any(|c| matches!(c, Component::ParentDir))
        {
            return None;
        }
        path.strip_prefix(self.user_home.as_ref()?).ok()
    }
    pub fn matches_home_path(&self, path: &Path, relative: &str) -> bool {
        self.relative_to_home(path) == Some(Path::new(relative))
    }
}
/// Reject symlinks in every component and refuse oversized/non-regular metadata.
/// Like traversal, this is best effort against concurrent filesystem changes.
pub fn read_bounded_metadata_file(path: &Path, max_bytes: usize) -> io::Result<Vec<u8>> {
    let absolute;
    let path = if path.is_absolute() {
        path
    } else {
        absolute = std::env::current_dir()?.join(path);
        &absolute
    };
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "parent path rejected",
        ));
    }
    for ancestor in path.ancestors() {
        if std::fs::symlink_metadata(ancestor)?
            .file_type()
            .is_symlink()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "symlink metadata rejected",
            ));
        }
    }
    let metadata = std::fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() > max_bytes as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "metadata exceeds bound or is not a file",
        ));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "metadata exceeds bound",
        ));
    }
    Ok(bytes)
}
