//! Read-only, non-recursive application bundle probes.
use super::{AppPresence, AppPresenceProvider};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone)]
pub struct SystemAppPresenceProvider {
    search_dirs: Vec<PathBuf>,
    unavailable: Option<String>,
}
impl Default for SystemAppPresenceProvider {
    fn default() -> Self {
        if !cfg!(target_os = "macos") {
            return Self {
                search_dirs: vec![],
                unavailable: Some(
                    "Standard macOS application locations are unsupported on this platform".into(),
                ),
            };
        }
        let mut search_dirs = vec![PathBuf::from("/Applications")];
        let unavailable = match std::env::var_os("HOME") {
            Some(home) => {
                search_dirs.push(PathBuf::from(home).join("Applications"));
                None
            }
            None => Some("User application directory is unavailable: HOME is unset".into()),
        };
        Self {
            search_dirs,
            unavailable,
        }
    }
}
impl SystemAppPresenceProvider {
    /// Explicit directories enable deterministic probing on every platform.
    pub fn with_search_dirs(search_dirs: Vec<PathBuf>) -> Self {
        Self {
            search_dirs,
            unavailable: None,
        }
    }
}
impl AppPresenceProvider for SystemAppPresenceProvider {
    fn check_app_presence(&self, names: &[&str]) -> AppPresence {
        let mut searched_locations = vec![];
        let mut locations = vec![];
        let mut problems = self.unavailable.clone().into_iter().collect::<Vec<_>>();
        if names.is_empty() || self.search_dirs.is_empty() {
            problems.push("No application names or search directories supplied".into());
        }
        for name in names {
            if Path::new(name).components().count() != 1
                || !matches!(
                    Path::new(name).components().next(),
                    Some(Component::Normal(_))
                )
                || !name.ends_with(".app")
            {
                problems.push("Invalid application bundle name".into());
                continue;
            }
            for directory in &self.search_dirs {
                let candidate = directory.join(name);
                searched_locations.push(candidate.clone());
                // Validate every directory component without following symlinks.
                let mut prefix = PathBuf::new();
                let accessible = directory.components().try_for_each(|component| {
                    if matches!(component, Component::ParentDir) {
                        return Err("Parent directory components are unsupported".to_string());
                    }
                    prefix.push(component);
                    // OS aliases above explicit search directories (e.g. /var) are
                    // rejected conservatively rather than following them.
                    match std::fs::symlink_metadata(&prefix) {
                        Ok(m) if m.is_dir() => Ok(()),
                        Ok(_) => Err(format!("{} is not a real directory", prefix.display())),
                        Err(e) => Err(format!("{}: {e}", prefix.display())),
                    }
                });
                if let Err(reason) = accessible {
                    problems.push(reason);
                    continue;
                }
                match std::fs::symlink_metadata(&candidate) {
                    Ok(m) if m.is_dir() => locations.push(candidate),
                    Ok(m) if m.file_type().is_symlink() => problems.push(format!(
                        "{} is a symlink; target not inspected",
                        candidate.display()
                    )),
                    Ok(_) => problems.push(format!(
                        "{} is not an application directory",
                        candidate.display()
                    )),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => problems.push(format!("{}: {e}", candidate.display())),
                }
            }
        }
        searched_locations.sort();
        searched_locations.dedup();
        locations.sort();
        locations.dedup();
        if !locations.is_empty() {
            AppPresence::Detected {
                locations,
                searched_locations,
            }
        } else if !problems.is_empty() {
            problems.sort();
            problems.dedup();
            AppPresence::Unknown {
                reason: problems.join("; "),
                searched_locations,
            }
        } else {
            AppPresence::NotFoundInSearchedLocations { searched_locations }
        }
    }
}
