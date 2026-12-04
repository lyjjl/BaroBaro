//! Layout detection for Barotrauma client data directories and dedicated
//! server installations.
//!
//! A Barotrauma dedicated server does not keep all of its data in one place:
//! the working directory usually holds `config_player.xml` and `LocalMods`,
//! while saves, `WorkshopMods/Installed` and other user data live under the
//! XDG data directory (Linux) or `%APPDATA%` (Windows). Detection therefore
//! resolves each path independently and reports where every path came from
//! instead of assuming that everything sits next to the executable.

use serde::Serialize;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

pub const FILELIST_FILE: &str = "filelist.xml";
pub const PLAYER_CONFIG_FILE: &str = "config_player.xml";
pub const LOCAL_MODS_DIR: &str = "LocalMods";
pub const MOD_LISTS_DIR: &str = "ModLists";
pub const WORKSHOP_MODS_DIR: &str = "WorkshopMods";
pub const WORKSHOP_INSTALLED_DIR: &str = "Installed";
pub const DAEDALIC_DIR: &str = "Daedalic Entertainment GmbH";
pub const BAROTRAUMA_DIR: &str = "Barotrauma";

/// A path that was considered during detection, with the reason it was
/// considered and whether it currently exists.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PathCandidate {
    pub label: String,
    pub path: PathBuf,
    pub exists: bool,
}

/// Environment inputs used for detection. Separated from the process
/// environment so tests can exercise XDG layouts deterministically.
#[derive(Debug, Clone, Default)]
pub struct DetectEnv {
    pub xdg_data_home: Option<PathBuf>,
    pub home: Option<PathBuf>,
}

impl DetectEnv {
    pub fn from_process() -> Self {
        let xdg_data_home = std::env::var_os("XDG_DATA_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute());

        let home = std::env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_path_buf()));

        Self {
            xdg_data_home,
            home,
        }
    }
}

/// Resolved layout of a Barotrauma client data directory.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientLayout {
    pub data_dir: PathBuf,
    pub config_file: PathBuf,
    pub local_mods_dir: PathBuf,
    pub mod_lists_dir: PathBuf,
    pub workshop_installed_dirs: Vec<PathBuf>,
    pub config_exists: bool,
    pub data_dir_exists: bool,
}

impl ClientLayout {
    /// Builds the conventional client layout for `data_dir`.
    ///
    /// The directory does not have to exist yet; `data_dir_exists` and
    /// `config_exists` let callers decide whether they can proceed.
    pub fn detect(data_dir: &Path) -> Result<Self, String> {
        Self::detect_with_env(data_dir, &DetectEnv::from_process())
    }

    /// Detects the client layout with explicit environment paths.
    ///
    /// Barotrauma keeps `LocalMods`, `ModLists` and `config_player.xml` in the
    /// game installation directory, but downloads Workshop content into the
    /// user data directory (XDG or the Flatpak equivalent). Both locations are
    /// returned as sources so downloaded mods can be reused.
    pub fn detect_with_env(data_dir: &Path, env: &DetectEnv) -> Result<Self, String> {
        if data_dir.as_os_str().is_empty() {
            return Err("The Barotrauma client data directory is not configured.".into());
        }
        let data_dir_exists = data_dir.is_dir();
        let config_file = data_dir.join(PLAYER_CONFIG_FILE);

        let mut workshop_candidates = vec![
            data_dir
                .join(WORKSHOP_MODS_DIR)
                .join(WORKSHOP_INSTALLED_DIR),
        ];
        if let Some(data_home) = env.xdg_data_home.as_deref() {
            workshop_candidates.push(
                data_home
                    .join(DAEDALIC_DIR)
                    .join(BAROTRAUMA_DIR)
                    .join(WORKSHOP_MODS_DIR)
                    .join(WORKSHOP_INSTALLED_DIR),
            );
        }
        if let Some(home) = env.home.as_deref() {
            workshop_candidates.push(
                home.join(".local")
                    .join("share")
                    .join(DAEDALIC_DIR)
                    .join(BAROTRAUMA_DIR)
                    .join(WORKSHOP_MODS_DIR)
                    .join(WORKSHOP_INSTALLED_DIR),
            );
            workshop_candidates.push(
                home.join(".var")
                    .join("app")
                    .join("com.valvesoftware.Steam")
                    .join(".local")
                    .join("share")
                    .join(DAEDALIC_DIR)
                    .join(BAROTRAUMA_DIR)
                    .join(WORKSHOP_MODS_DIR)
                    .join(WORKSHOP_INSTALLED_DIR),
            );
        }
        let mut workshop_installed_dirs = Vec::new();
        for candidate in workshop_candidates {
            if !workshop_installed_dirs.contains(&candidate) {
                workshop_installed_dirs.push(candidate);
            }
        }

        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            config_exists: config_file.is_file(),
            config_file,
            local_mods_dir: data_dir.join(LOCAL_MODS_DIR),
            mod_lists_dir: data_dir.join(MOD_LISTS_DIR),
            workshop_installed_dirs,
            data_dir_exists,
        })
    }
}

/// Resolved layout of a dedicated server installation.
///
/// `config_file` is the file that will be modified. `local_mods_dir` is the
/// directory the game resolves `LocalMods/<folder>/filelist.xml` against.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerLayout {
    pub install_dir: PathBuf,
    pub config_file: PathBuf,
    pub config_dir: PathBuf,
    pub local_mods_dir: PathBuf,
    pub mod_lists_dir: PathBuf,
    pub workshop_installed_dirs: Vec<PathBuf>,
    pub config_exists: bool,
    pub local_mods_exists: bool,
    pub using_data_dir_override: bool,
    pub candidates: Vec<PathCandidate>,
    pub notes: Vec<String>,
}

impl ServerLayout {
    pub fn detect(install_dir: &Path, data_dir: Option<&Path>) -> Result<Self, String> {
        Self::detect_with_env(install_dir, data_dir, &DetectEnv::from_process())
    }

    pub fn detect_with_env(
        install_dir: &Path,
        data_dir: Option<&Path>,
        env: &DetectEnv,
    ) -> Result<Self, String> {
        if install_dir.as_os_str().is_empty() {
            return Err("The dedicated server directory is not configured.".into());
        }
        if !install_dir.is_dir() {
            return Err(format!(
                "Dedicated server directory does not exist or is not a directory: {}",
                install_dir.display()
            ));
        }

        let install_dir = install_dir.to_path_buf();
        let override_dir = data_dir
            .filter(|path| !path.as_os_str().is_empty())
            .map(Path::to_path_buf);

        let mut candidates: Vec<PathCandidate> = Vec::new();
        let mut push_candidate = |label: &str, path: PathBuf| {
            if candidates.iter().any(|candidate| candidate.path == path) {
                return;
            }
            let exists = path.is_file();
            candidates.push(PathCandidate {
                label: label.to_string(),
                path,
                exists,
            });
        };

        if let Some(overridden) = override_dir.as_deref() {
            let path = if overridden.file_name() == Some(OsStr::new(PLAYER_CONFIG_FILE)) {
                overridden.to_path_buf()
            } else {
                overridden.join(PLAYER_CONFIG_FILE)
            };
            push_candidate("data directory override", path);
        }
        push_candidate(
            "dedicated server working directory",
            install_dir.join(PLAYER_CONFIG_FILE),
        );
        push_candidate(
            "server Data directory",
            install_dir.join("Data").join(PLAYER_CONFIG_FILE),
        );
        push_candidate(
            "isolated data directory inside the server",
            install_dir
                .join("data")
                .join(DAEDALIC_DIR)
                .join(BAROTRAUMA_DIR)
                .join(PLAYER_CONFIG_FILE),
        );
        if let Some(parent) = install_dir.parent() {
            push_candidate(
                "isolated data directory next to the server",
                parent
                    .join("data")
                    .join(DAEDALIC_DIR)
                    .join(BAROTRAUMA_DIR)
                    .join(PLAYER_CONFIG_FILE),
            );
        }
        if let Some(xdg) = env.xdg_data_home.as_deref() {
            push_candidate(
                "XDG_DATA_HOME",
                xdg.join(DAEDALIC_DIR)
                    .join(BAROTRAUMA_DIR)
                    .join(PLAYER_CONFIG_FILE),
            );
            push_candidate(
                "XDG_DATA_HOME (flat)",
                xdg.join(BAROTRAUMA_DIR).join(PLAYER_CONFIG_FILE),
            );
        }
        if let Some(home) = env.home.as_deref() {
            push_candidate(
                "user data directory",
                home.join(".local")
                    .join("share")
                    .join(DAEDALIC_DIR)
                    .join(BAROTRAUMA_DIR)
                    .join(PLAYER_CONFIG_FILE),
            );
        }

        let mut notes = Vec::new();
        let config_file = if let Some(overridden) = override_dir.as_deref() {
            let path = candidates[0].path.clone();
            if path.is_file() {
                notes.push(format!(
                    "Using the user supplied data directory: {}",
                    overridden.display()
                ));
            } else {
                notes.push(format!(
                    "config_player.xml was not found in the supplied data directory: {}",
                    overridden.display()
                ));
            }
            path
        } else if let Some(found) = candidates.iter().find(|candidate| candidate.exists) {
            notes.push(format!(
                "Detected config_player.xml via {}: {}",
                found.label,
                found.path.display()
            ));
            found.path.clone()
        } else {
            let fallback = install_dir.join(PLAYER_CONFIG_FILE);
            notes.push(
                "config_player.xml was not found. Launch the server once or set its data directory."
                    .to_string(),
            );
            fallback
        };
        let config_dir = config_file
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| install_dir.clone());
        let config_exists = config_file.is_file();

        let mut local_mods_candidates = Vec::new();
        if let Some(overridden) = override_dir.as_deref() {
            local_mods_candidates.push(overridden.join(LOCAL_MODS_DIR));
        }
        local_mods_candidates.push(install_dir.join(LOCAL_MODS_DIR));
        local_mods_candidates.push(install_dir.join("Data").join(LOCAL_MODS_DIR));
        if let Some(parent) = install_dir.parent() {
            local_mods_candidates.push(
                parent
                    .join("data")
                    .join(DAEDALIC_DIR)
                    .join(BAROTRAUMA_DIR)
                    .join(LOCAL_MODS_DIR),
            );
        }
        if config_dir != install_dir {
            local_mods_candidates.push(config_dir.join(LOCAL_MODS_DIR));
        }
        let local_mods_dir = local_mods_candidates
            .iter()
            .find(|path| path.is_dir())
            .cloned()
            .unwrap_or_else(|| install_dir.join(LOCAL_MODS_DIR));
        let local_mods_exists = local_mods_dir.is_dir();
        if local_mods_exists {
            notes.push(format!("Using LocalMods at {}", local_mods_dir.display()));
        } else {
            notes.push(format!(
                "LocalMods will be created at {}",
                local_mods_dir.display()
            ));
        }

        let mut mod_list_candidates = vec![
            config_dir.join(MOD_LISTS_DIR),
            install_dir.join(MOD_LISTS_DIR),
            install_dir.join("Data").join(MOD_LISTS_DIR),
        ];
        if let Some(parent) = install_dir.parent() {
            mod_list_candidates.push(
                parent
                    .join("data")
                    .join(DAEDALIC_DIR)
                    .join(BAROTRAUMA_DIR)
                    .join(MOD_LISTS_DIR),
            );
        }
        let mod_lists_dir = mod_list_candidates
            .iter()
            .find(|path| path.is_dir())
            .cloned()
            .unwrap_or_else(|| config_dir.join(MOD_LISTS_DIR));

        let mut workshop_installed_dirs = Vec::new();
        let mut push_workshop = |path: PathBuf| {
            if path.is_dir() && !workshop_installed_dirs.contains(&path) {
                workshop_installed_dirs.push(path);
            }
        };
        push_workshop(
            install_dir
                .join(WORKSHOP_MODS_DIR)
                .join(WORKSHOP_INSTALLED_DIR),
        );
        if config_dir != install_dir {
            push_workshop(
                config_dir
                    .join(WORKSHOP_MODS_DIR)
                    .join(WORKSHOP_INSTALLED_DIR),
            );
        }
        push_workshop(
            install_dir
                .join("data")
                .join(DAEDALIC_DIR)
                .join(BAROTRAUMA_DIR)
                .join(WORKSHOP_MODS_DIR)
                .join(WORKSHOP_INSTALLED_DIR),
        );
        if let Some(parent) = install_dir.parent() {
            push_workshop(
                parent
                    .join("data")
                    .join(DAEDALIC_DIR)
                    .join(BAROTRAUMA_DIR)
                    .join(WORKSHOP_MODS_DIR)
                    .join(WORKSHOP_INSTALLED_DIR),
            );
        }
        if let Some(xdg) = env.xdg_data_home.as_deref() {
            push_workshop(
                xdg.join(DAEDALIC_DIR)
                    .join(BAROTRAUMA_DIR)
                    .join(WORKSHOP_MODS_DIR)
                    .join(WORKSHOP_INSTALLED_DIR),
            );
        }
        if let Some(home) = env.home.as_deref() {
            push_workshop(
                home.join(".local")
                    .join("share")
                    .join(DAEDALIC_DIR)
                    .join(BAROTRAUMA_DIR)
                    .join(WORKSHOP_MODS_DIR)
                    .join(WORKSHOP_INSTALLED_DIR),
            );
        }

        Ok(Self {
            install_dir,
            config_file,
            config_dir,
            local_mods_dir,
            mod_lists_dir,
            workshop_installed_dirs,
            config_exists,
            local_mods_exists,
            using_data_dir_override: override_dir.is_some(),
            candidates,
            notes,
        })
    }

    /// Rejects client data paths that were picked up by automatic detection.
    ///
    /// A Barotrauma client and a dedicated server can share the same user data
    /// directory on Linux. When the server's own paths are missing, detection
    /// must not silently turn the client config or client LocalMods into the
    /// server target. The server then keeps its own working-directory paths and
    /// reports that config_player.xml was not found, so the user can select the
    /// server data directory explicitly.
    pub fn avoid_client_data(&mut self, client: &ClientLayout) {
        if same_path(&self.install_dir, &client.data_dir) {
            return;
        }

        if same_path(&self.config_file, &client.config_file) {
            let fallback = self.install_dir.join(PLAYER_CONFIG_FILE);
            self.notes.push(format!(
                "Ignored the client config {}; using the server working directory instead.",
                client.config_file.display()
            ));
            self.config_file = fallback;
            self.config_dir = self.install_dir.clone();
            self.config_exists = self.config_file.is_file();
        }

        if same_path(&self.local_mods_dir, &client.local_mods_dir) {
            let fallback = self.install_dir.join(LOCAL_MODS_DIR);
            self.notes.push(format!(
                "Ignored the client LocalMods directory {}; server mods stay in the server directory.",
                client.local_mods_dir.display()
            ));
            self.local_mods_dir = fallback;
            self.local_mods_exists = self.local_mods_dir.is_dir();
        }

        if same_path(&self.mod_lists_dir, &client.mod_lists_dir) {
            let fallback = self.config_dir.join(MOD_LISTS_DIR);
            self.notes.push(format!(
                "Ignored the client ModLists directory {}; profiles stay with the server.",
                client.mod_lists_dir.display()
            ));
            self.mod_lists_dir = fallback;
        }
    }

    /// Ensures the layout can be modified. Returns a message that points at
    /// the most useful fix instead of a bare "file not found".
    pub fn validate(&self) -> Result<(), String> {
        if !self.install_dir.is_dir() {
            return Err(format!(
                "Dedicated server directory does not exist: {}",
                self.install_dir.display()
            ));
        }
        if !self.config_exists {
            let searched = self
                .candidates
                .iter()
                .map(|candidate| format!("  - {}: {}", candidate.label, candidate.path.display()))
                .collect::<Vec<_>>()
                .join("\n");
            return Err(format!(
                "config_player.xml was not found for this dedicated server.\n\
                 Launch the server once so it creates the file, or set its data directory explicitly.\n\
                 Searched:\n{searched}"
            ));
        }
        Ok(())
    }

    pub fn mod_dir(&self, folder: &str) -> Result<PathBuf, String> {
        validate_folder_name(folder)?;
        Ok(self.local_mods_dir.join(folder))
    }

    pub fn config_backup_dir(&self) -> PathBuf {
        self.config_dir.join(".barobaro").join("config_backups")
    }
}

/// A directory that may contain content packages, plus metadata for the UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceDir {
    pub path: PathBuf,
    pub exists: bool,
    pub label: String,
}

/// A content package found in one of the source directories.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceMod {
    pub folder: String,
    pub path: PathBuf,
    pub steam_workshop_id: Option<u64>,
    pub origin: PathBuf,
}

/// Ordered read-only mod source directories.
#[derive(Debug, Clone, Default)]
pub struct ModSource {
    dirs: Vec<SourceDir>,
}

impl ModSource {
    pub fn new(dirs: impl IntoIterator<Item = (PathBuf, String)>) -> Self {
        let mut result = Vec::new();
        for (path, label) in dirs {
            if result
                .iter()
                .any(|existing: &SourceDir| existing.path == path)
            {
                continue;
            }
            result.push(SourceDir {
                exists: path.is_dir(),
                path,
                label,
            });
        }
        Self { dirs: result }
    }

    pub fn from_client(layout: &ClientLayout) -> Self {
        let mut dirs = vec![(
            layout.local_mods_dir.clone(),
            "client LocalMods".to_string(),
        )];
        for path in &layout.workshop_installed_dirs {
            dirs.push((path.clone(), "client WorkshopMods".to_string()));
        }
        Self::new(dirs)
    }

    pub fn extend_server(&mut self, layout: &ServerLayout) {
        for path in &layout.workshop_installed_dirs {
            if !self.dirs.iter().any(|existing| &existing.path == path) {
                self.dirs.push(SourceDir {
                    exists: path.is_dir(),
                    path: path.clone(),
                    label: "server WorkshopMods".to_string(),
                });
            }
        }
    }

    pub fn dirs(&self) -> &[SourceDir] {
        &self.dirs
    }

    pub fn find(&self, folder: &str) -> Option<PathBuf> {
        if validate_folder_name(folder).is_err() {
            return None;
        }
        self.dirs.iter().find_map(|dir| {
            let path = dir.path.join(folder);
            if path.join(FILELIST_FILE).is_file() {
                Some(path)
            } else {
                None
            }
        })
    }

    /// Scans all existing source directories. The first directory that
    /// contains a folder wins, matching the order the game would use.
    pub fn scan(&self) -> Vec<SourceMod> {
        let mut mods: Vec<SourceMod> = Vec::new();
        for dir in self.dirs.iter().filter(|dir| dir.exists) {
            let Ok(entries) = std::fs::read_dir(&dir.path) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.join(FILELIST_FILE).is_file() {
                    continue;
                }
                let Some(folder) = path.file_name().and_then(OsStr::to_str) else {
                    continue;
                };
                if validate_folder_name(folder).is_err() {
                    continue;
                }
                if mods.iter().any(|found| found.folder == folder) {
                    continue;
                }
                mods.push(SourceMod {
                    folder: folder.to_string(),
                    steam_workshop_id: folder.parse::<u64>().ok(),
                    path,
                    origin: dir.path.clone(),
                });
            }
        }
        mods.sort_by(|a, b| a.folder.cmp(&b.folder));
        mods
    }
}

fn same_path(left: &Path, right: &Path) -> bool {
    let left = std::fs::canonicalize(left).unwrap_or_else(|_| left.to_path_buf());
    let right = std::fs::canonicalize(right).unwrap_or_else(|_| right.to_path_buf());
    left == right
}

/// Validates a single path component used as a mod folder name or profile
/// name. Prevents `..`, separators and absolute paths from escaping.
pub fn validate_folder_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Name must not be empty.".into());
    }
    if name == "." || name == ".." {
        return Err(format!("Invalid name: {name}"));
    }
    if name.contains('\0') {
        return Err("Name must not contain NUL bytes.".into());
    }
    let mut components = Path::new(name).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err(format!(
            "Name must be a single path component without separators: {name}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn touch(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, b"<config/>").unwrap();
    }

    fn env(data_home: &Path, home: &Path) -> DetectEnv {
        DetectEnv {
            xdg_data_home: Some(data_home.to_path_buf()),
            home: Some(home.to_path_buf()),
        }
    }

    #[test]
    fn detects_server_layout_split_between_working_dir_and_xdg() {
        let root = TempDir::new().unwrap();
        let server = root.path().join("server");
        let data_home = root.path().join("data");
        let home = root.path().join("home");
        fs::create_dir_all(server.join("LocalMods")).unwrap();
        touch(&server.join(PLAYER_CONFIG_FILE));
        fs::create_dir_all(
            data_home
                .join(DAEDALIC_DIR)
                .join(BAROTRAUMA_DIR)
                .join(WORKSHOP_MODS_DIR)
                .join(WORKSHOP_INSTALLED_DIR),
        )
        .unwrap();

        let layout = ServerLayout::detect_with_env(&server, None, &env(&data_home, &home)).unwrap();
        assert_eq!(layout.config_file, server.join(PLAYER_CONFIG_FILE));
        assert_eq!(layout.local_mods_dir, server.join(LOCAL_MODS_DIR));
        assert_eq!(layout.mod_lists_dir, server.join(MOD_LISTS_DIR));
        assert!(layout.config_exists);
        assert!(layout.local_mods_exists);
        assert_eq!(layout.workshop_installed_dirs.len(), 1);
        assert!(layout.notes.iter().any(|note| note.contains("LocalMods")));
    }

    #[test]
    fn detects_config_only_in_xdg_while_mods_stay_in_working_dir() {
        let root = TempDir::new().unwrap();
        let server = root.path().join("server");
        let data_home = root.path().join("data");
        let home = root.path().join("home");
        fs::create_dir_all(server.join("LocalMods")).unwrap();
        touch(
            &data_home
                .join(DAEDALIC_DIR)
                .join(BAROTRAUMA_DIR)
                .join(PLAYER_CONFIG_FILE),
        );

        let layout = ServerLayout::detect_with_env(&server, None, &env(&data_home, &home)).unwrap();
        assert_eq!(
            layout.config_file,
            data_home
                .join(DAEDALIC_DIR)
                .join(BAROTRAUMA_DIR)
                .join(PLAYER_CONFIG_FILE)
        );
        assert_eq!(layout.local_mods_dir, server.join(LOCAL_MODS_DIR));
        assert_eq!(layout.mod_lists_dir, layout.config_dir.join(MOD_LISTS_DIR));
    }

    #[test]
    fn detects_isolated_sibling_data_directory() {
        let root = TempDir::new().unwrap();
        let server = root.path().join("baro-server").join("server");
        let data_home = root.path().join("baro-server").join("data");
        let home = root.path().join("home");
        fs::create_dir_all(server.join(LOCAL_MODS_DIR)).unwrap();
        let isolated = data_home.join(DAEDALIC_DIR).join(BAROTRAUMA_DIR);
        touch(&isolated.join(PLAYER_CONFIG_FILE));
        fs::create_dir_all(
            isolated
                .join(WORKSHOP_MODS_DIR)
                .join(WORKSHOP_INSTALLED_DIR),
        )
        .unwrap();

        let layout = ServerLayout::detect_with_env(&server, None, &env(&data_home, &home)).unwrap();
        assert_eq!(layout.config_file, isolated.join(PLAYER_CONFIG_FILE));
        assert_eq!(layout.local_mods_dir, server.join(LOCAL_MODS_DIR));
        assert!(
            layout.workshop_installed_dirs.contains(
                &isolated
                    .join(WORKSHOP_MODS_DIR)
                    .join(WORKSHOP_INSTALLED_DIR)
            )
        );
    }

    #[test]
    fn client_data_is_not_used_as_server_target() {
        let root = TempDir::new().unwrap();
        let data_home = root.path().join("data");
        let client_data = data_home.join(DAEDALIC_DIR).join(BAROTRAUMA_DIR);
        let server = root.path().join("server");
        fs::create_dir_all(client_data.join(LOCAL_MODS_DIR)).unwrap();
        fs::create_dir_all(client_data.join(MOD_LISTS_DIR)).unwrap();
        touch(&client_data.join(PLAYER_CONFIG_FILE));
        fs::create_dir_all(&server).unwrap();

        let client = ClientLayout::detect(&client_data).unwrap();
        let mut layout = ServerLayout::detect_with_env(
            &server,
            None,
            &DetectEnv {
                xdg_data_home: Some(data_home),
                home: None,
            },
        )
        .unwrap();
        // Automatic detection would otherwise pick the client's data.
        assert_eq!(layout.config_file, client.config_file);
        layout.avoid_client_data(&client);

        assert_eq!(layout.config_file, server.join(PLAYER_CONFIG_FILE));
        assert!(!layout.config_exists);
        assert_eq!(layout.local_mods_dir, server.join(LOCAL_MODS_DIR));
        assert_eq!(layout.mod_lists_dir, server.join(MOD_LISTS_DIR));
        assert!(
            layout
                .notes
                .iter()
                .any(|note| note.contains("Ignored the client"))
        );
        assert!(layout.validate().is_err());
    }

    #[test]
    fn explicit_data_dir_wins_even_if_server_dir_has_a_config() {
        let root = TempDir::new().unwrap();
        let server = root.path().join("server");
        let alternate = root.path().join("alternate");
        let home = root.path().join("home");
        touch(&server.join(PLAYER_CONFIG_FILE));
        touch(&alternate.join(PLAYER_CONFIG_FILE));
        fs::create_dir_all(server.join("LocalMods")).unwrap();

        let layout = ServerLayout::detect_with_env(
            &server,
            Some(&alternate),
            &DetectEnv {
                xdg_data_home: None,
                home: Some(home),
            },
        )
        .unwrap();
        assert_eq!(layout.config_file, alternate.join(PLAYER_CONFIG_FILE));
        assert!(layout.using_data_dir_override);
        assert_eq!(layout.local_mods_dir, server.join(LOCAL_MODS_DIR));
    }

    #[test]
    fn missing_config_is_reported_with_candidates() {
        let root = TempDir::new().unwrap();
        let server = root.path().join("server");
        let home = root.path().join("home");
        fs::create_dir_all(&server).unwrap();

        let layout = ServerLayout::detect_with_env(
            &server,
            None,
            &DetectEnv {
                xdg_data_home: None,
                home: Some(home),
            },
        )
        .unwrap();
        assert!(!layout.config_exists);
        assert!(!layout.candidates.is_empty());
        let error = layout.validate().unwrap_err();
        assert!(error.contains("Launch the server once"));
        assert!(error.contains("Searched"));
    }

    #[test]
    fn client_layout_finds_local_and_workshop_mods() {
        let root = TempDir::new().unwrap();
        let data = root.path().join("client");
        fs::create_dir_all(data.join(LOCAL_MODS_DIR).join("111")).unwrap();
        fs::write(
            data.join(LOCAL_MODS_DIR).join("111").join(FILELIST_FILE),
            b"<contentpackage/>",
        )
        .unwrap();
        fs::create_dir_all(
            data.join(WORKSHOP_MODS_DIR)
                .join(WORKSHOP_INSTALLED_DIR)
                .join("222"),
        )
        .unwrap();
        fs::write(
            data.join(WORKSHOP_MODS_DIR)
                .join(WORKSHOP_INSTALLED_DIR)
                .join("222")
                .join(FILELIST_FILE),
            b"<contentpackage/>",
        )
        .unwrap();

        let layout = ClientLayout::detect_with_env(
            &data,
            &DetectEnv {
                xdg_data_home: Some(root.path().join("xdg")),
                home: Some(root.path().join("home")),
            },
        )
        .unwrap();
        let source = ModSource::from_client(&layout);
        let mods = source.scan();
        assert_eq!(mods.len(), 2);
        assert_eq!(mods[0].folder, "111");
        assert_eq!(mods[0].steam_workshop_id, Some(111));
        assert_eq!(mods[1].folder, "222");
        assert!(source.find("111").is_some());
        assert!(source.find("../111").is_none());
    }

    #[test]
    fn client_layout_adds_xdg_workshop_cache() {
        let root = TempDir::new().unwrap();
        let install = root.path().join("steamapps/common/Barotrauma");
        let data_home = root.path().join("xdg");
        fs::create_dir_all(install.join(LOCAL_MODS_DIR)).unwrap();
        let workshop = data_home
            .join(DAEDALIC_DIR)
            .join(BAROTRAUMA_DIR)
            .join(WORKSHOP_MODS_DIR)
            .join(WORKSHOP_INSTALLED_DIR);
        fs::create_dir_all(workshop.join("333")).unwrap();
        fs::write(
            workshop.join("333").join(FILELIST_FILE),
            b"<contentpackage/>",
        )
        .unwrap();

        let layout = ClientLayout::detect_with_env(
            &install,
            &DetectEnv {
                xdg_data_home: Some(data_home),
                home: Some(root.path().join("home")),
            },
        )
        .unwrap();
        let mods = ModSource::from_client(&layout).scan();
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].folder, "333");
        assert_eq!(mods[0].origin, workshop);
    }

    #[test]
    fn folder_names_cannot_escape_their_parent() {
        assert!(validate_folder_name("123456").is_ok());
        assert!(validate_folder_name("My Mod").is_ok());
        assert!(validate_folder_name("..").is_err());
        assert!(validate_folder_name("../etc").is_err());
        assert!(validate_folder_name("a/b").is_err());
        assert!(validate_folder_name("/tmp").is_err());
        assert!(validate_folder_name("").is_err());
    }
}
