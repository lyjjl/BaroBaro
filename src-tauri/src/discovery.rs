//! Small, bounded path discovery for Steam, Barotrauma and SteamCMD.
//!
//! Only known locations and Steam library metadata are inspected; this module
//! never walks a whole drive or user home directory.

use configuration::{Config, SteamCmdConfig};
use mod_targets::DetectEnv;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

const BAROTRAUMA_DIR_NAME: &str = "Barotrauma";
const DAEDALIC_DIR_NAME: &str = "Daedalic Entertainment GmbH";
const WORKSHOP_MODS_DIR: &str = "WorkshopMods";
const WORKSHOP_INSTALLED_DIR: &str = "Installed";

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredPaths {
    pub steam_roots: Vec<PathBuf>,
    pub steam_libraries: Vec<PathBuf>,
    pub game_install: Option<PathBuf>,
    pub client_data_dir: Option<PathBuf>,
    pub steamcmd_home: Option<PathBuf>,
    pub steamcmd_executable: Option<PathBuf>,
    pub notes: Vec<String>,
}

pub fn discover() -> DiscoveredPaths {
    discover_with_env(&DetectEnv::from_process())
}

pub fn discover_with_env(env: &DetectEnv) -> DiscoveredPaths {
    let mut notes = Vec::new();
    let steam_roots = discover_steam_roots(env);
    if !steam_roots.is_empty() {
        notes.push(format!("Steam roots: {}", join_paths(&steam_roots)));
    }

    let steam_libraries = discover_steam_libraries(&steam_roots, env);
    if !steam_libraries.is_empty() {
        notes.push(format!("Steam libraries: {}", join_paths(&steam_libraries)));
    }

    let game_install = steam_libraries
        .iter()
        .map(|library| {
            library
                .join("steamapps")
                .join("common")
                .join(BAROTRAUMA_DIR_NAME)
        })
        .find(|candidate| candidate.is_dir());
    if let Some(game) = game_install.as_deref() {
        notes.push(format!("Barotrauma client install: {}", game.display()));
    } else if !steam_libraries.is_empty() {
        notes
            .push("Steam libraries were found, but Barotrauma is not installed there.".to_string());
    }

    let client_data_dir = discover_client_data(env, &steam_libraries);
    if let Some(data) = client_data_dir.as_deref() {
        notes.push(format!("Barotrauma user data: {}", data.display()));
    }

    let (steamcmd_home, steamcmd_executable) = discover_steamcmd(env);
    if let Some(home) = steamcmd_home.as_deref() {
        notes.push(format!("SteamCMD home: {}", home.display()));
    }
    if let Some(executable) = steamcmd_executable.as_deref() {
        notes.push(format!("SteamCMD executable: {}", executable.display()));
    }
    if steamcmd_executable.is_none() {
        notes.push("SteamCMD was not found in common locations or PATH.".to_string());
    }

    DiscoveredPaths {
        steam_roots,
        steam_libraries,
        game_install,
        client_data_dir,
        steamcmd_home,
        steamcmd_executable,
        notes,
    }
}

/// Fills empty config fields from discovery. Non-empty user values are kept.
/// Returns true when the config changed and should be persisted.
pub fn apply_to_config(config: &mut Config) -> bool {
    apply_discovered(config, &discover())
}

fn apply_discovered(config: &mut Config, discovered: &DiscoveredPaths) -> bool {
    let mut changed = false;

    if config.game_home.trim().is_empty()
        && let Some(game) = preferred_client_home(discovered)
    {
        config.game_home = game.display().to_string();
        changed = true;
    }

    if config.steamcmd_home.trim().is_empty()
        && let Some(home) = discovered.steamcmd_home.as_ref()
    {
        config.steamcmd_home = home.display().to_string();
        changed = true;
    }

    let has_executable = config
        .steamcmd_config
        .as_ref()
        .and_then(|settings| settings.executable.as_deref())
        .is_some_and(|path| !path.trim().is_empty());
    if !has_executable && let Some(executable) = discovered.steamcmd_executable.as_ref() {
        let settings = config
            .steamcmd_config
            .get_or_insert_with(SteamCmdConfig::default);
        settings.executable = Some(executable.display().to_string());
        changed = true;
    }

    changed
}

fn preferred_client_home(discovered: &DiscoveredPaths) -> Option<PathBuf> {
    let usable = |path: &&PathBuf| {
        path.join("config_player.xml").is_file() || path.join("LocalMods").is_dir()
    };
    discovered
        .game_install
        .as_ref()
        .filter(usable)
        .or_else(|| discovered.client_data_dir.as_ref().filter(usable))
        .or(discovered.game_install.as_ref())
        .cloned()
}

fn discover_steam_roots(env: &DetectEnv) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(home) = env.home.as_deref() {
        candidates.push(home.join(".steam").join("steam"));
        candidates.push(home.join(".steam").join("root"));
        candidates.push(home.join(".local").join("share").join("Steam"));
        candidates.push(
            home.join(".var")
                .join("app")
                .join("com.valvesoftware.Steam")
                .join(".local")
                .join("share")
                .join("Steam"),
        );
    }
    if let Some(data_home) = env.xdg_data_home.as_deref() {
        candidates.push(data_home.join("Steam"));
    }
    dedup_existing_dirs(candidates)
}

fn discover_steam_libraries(roots: &[PathBuf], _env: &DetectEnv) -> Vec<PathBuf> {
    let mut libraries = Vec::new();
    for root in roots {
        if root.join("steamapps").is_dir() {
            libraries.push(root.clone());
        }
        for metadata in [
            root.join("steamapps").join("libraryfolders.vdf"),
            root.join("config").join("libraryfolders.vdf"),
        ] {
            if let Ok(text) = fs::read_to_string(&metadata) {
                for path in parse_library_folders(&text) {
                    if path.join("steamapps").is_dir() {
                        libraries.push(path);
                    }
                }
            }
        }
    }

    // A sibling `SteamLibrary` is common on multi-drive Linux setups and is
    // not always present in libraryfolders.vdf.
    for root in roots {
        if let Some(parent) = root.parent() {
            let sibling = parent.join("SteamLibrary");
            if sibling.join("steamapps").is_dir() {
                libraries.push(sibling);
            }
        }
    }

    dedup_existing_dirs(libraries)
}

fn discover_client_data(env: &DetectEnv, libraries: &[PathBuf]) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(data_home) = env.xdg_data_home.as_deref() {
        candidates.push(data_home.join(DAEDALIC_DIR_NAME).join(BAROTRAUMA_DIR_NAME));
    }
    if let Some(home) = env.home.as_deref() {
        candidates.push(
            home.join(".local")
                .join("share")
                .join(DAEDALIC_DIR_NAME)
                .join(BAROTRAUMA_DIR_NAME),
        );
        candidates.push(
            home.join(".var")
                .join("app")
                .join("com.valvesoftware.Steam")
                .join(".local")
                .join("share")
                .join(DAEDALIC_DIR_NAME)
                .join(BAROTRAUMA_DIR_NAME),
        );
    }
    for library in libraries {
        candidates.push(
            library
                .join("steamapps")
                .join("compatdata")
                .join("602960")
                .join("pfx")
                .join("drive_c")
                .join("users")
                .join("steamuser")
                .join("AppData")
                .join("Local")
                .join(DAEDALIC_DIR_NAME)
                .join(BAROTRAUMA_DIR_NAME),
        );
    }

    candidates.into_iter().find(|candidate| {
        candidate
            .join(WORKSHOP_MODS_DIR)
            .join(WORKSHOP_INSTALLED_DIR)
            .is_dir()
            || candidate.join("config_player.xml").is_file()
    })
}

fn discover_steamcmd(env: &DetectEnv) -> (Option<PathBuf>, Option<PathBuf>) {
    let mut homes = Vec::new();
    if let Some(home) = env.home.as_deref() {
        homes.push(home.join(".steam").join("steamcmd"));
        homes.push(home.join(".steam").join("root").join("steamcmd"));
        homes.push(home.join(".local").join("share").join("steamcmd"));
        homes.push(home.join("steamcmd"));
    }
    homes.push(PathBuf::from("/opt/steamcmd"));
    homes.push(PathBuf::from("/usr/local/steamcmd"));
    homes.push(PathBuf::from("/data/steamcmd"));

    for home in dedup_existing_dirs(homes) {
        if let Some(executable) = first_steamcmd_executable(&home) {
            return (Some(home), Some(executable));
        }
    }

    for executable in [
        PathBuf::from("/usr/bin/steamcmd"),
        PathBuf::from("/usr/local/bin/steamcmd"),
        PathBuf::from("/usr/games/steamcmd"),
    ] {
        if executable.is_file() {
            let home = default_steamcmd_home(env);
            return (Some(home), Some(executable));
        }
    }

    if let Some(executable) = find_on_path("steamcmd").or_else(|| find_on_path("steamcmd.sh")) {
        let home = default_steamcmd_home(env);
        return (Some(home), Some(executable));
    }

    (None, None)
}

fn default_steamcmd_home(env: &DetectEnv) -> PathBuf {
    let base = env
        .xdg_data_home
        .clone()
        .or_else(|| {
            env.home
                .as_deref()
                .map(|home| home.join(".local").join("share"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("BaroBaro").join("steamcmd")
}

fn first_steamcmd_executable(home: &Path) -> Option<PathBuf> {
    for name in ["steamcmd.sh", "steamcmd", "steamcmd.exe"] {
        let candidate = home.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let linux32 = home.join("linux32").join("steamcmd");
    linux32.is_file().then_some(linux32)
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file())
}

fn dedup_existing_dirs(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut result = Vec::new();
    for path in paths {
        let Ok(path) = fs::canonicalize(&path) else {
            continue;
        };
        if path.is_dir() && !result.contains(&path) {
            result.push(path);
        }
    }
    result
}

fn join_paths(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Extracts library paths from both current and legacy
/// `libraryfolders.vdf` formats.
fn parse_library_folders(text: &str) -> Vec<PathBuf> {
    let tokens = quoted_tokens(text);
    let mut paths = Vec::new();
    for index in 0..tokens.len() {
        if tokens[index].eq_ignore_ascii_case("path")
            && let Some(value) = tokens.get(index + 1)
        {
            push_path(&mut paths, value);
        } else if tokens[index]
            .chars()
            .all(|character| character.is_ascii_digit())
            && let Some(value) = tokens.get(index + 1)
            && looks_like_path(value)
        {
            push_path(&mut paths, value);
        }
    }
    paths
}

fn push_path(paths: &mut Vec<PathBuf>, value: &str) {
    let path = PathBuf::from(value);
    if path.is_absolute() && !paths.contains(&path) {
        paths.push(path);
    }
}

fn looks_like_path(value: &str) -> bool {
    value.starts_with('/') || value.as_bytes().get(1) == Some(&b':')
}

fn quoted_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = text.chars();
    while let Some(character) = chars.next() {
        if character != '"' {
            continue;
        }
        let mut token = String::new();
        while let Some(character) = chars.next() {
            match character {
                '"' => break,
                '\\' => {
                    if let Some(escaped) = chars.next() {
                        token.push(escaped);
                    }
                }
                other => token.push(other),
            }
        }
        tokens.push(token);
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn env(home: &Path, data_home: &Path) -> DetectEnv {
        DetectEnv {
            xdg_data_home: Some(data_home.to_path_buf()),
            home: Some(home.to_path_buf()),
        }
    }

    #[test]
    fn parses_current_and_legacy_library_folders() {
        let text = r#"
"libraryfolders"
{
    "0"
    {
        "path" "/data/SteamClient"
    }
    "1" "/data/SteamLibrary"
    "2" { "path" "/mnt/games/SteamLibrary" }
}
"#;
        let paths = parse_library_folders(text);
        assert_eq!(
            paths,
            vec![
                PathBuf::from("/data/SteamClient"),
                PathBuf::from("/data/SteamLibrary"),
                PathBuf::from("/mnt/games/SteamLibrary")
            ]
        );

        let unicode = parse_library_folders("\"path\" \"/data/游戏/SteamLibrary\"");
        assert_eq!(unicode, vec![PathBuf::from("/data/游戏/SteamLibrary")]);
    }

    #[test]
    fn discovers_game_install_and_libraries_without_walking_the_drive() {
        let root = TempDir::new().unwrap();
        let home = root.path().join("home");
        let steam = home.join(".local/share/Steam");
        let library = root.path().join("SteamLibrary");
        fs::create_dir_all(steam.join("steamapps")).unwrap();
        fs::write(
            steam.join("steamapps/libraryfolders.vdf"),
            format!(
                "\"libraryfolders\"\n{{\n \"0\"\n {{\n  \"path\" \"{}\"\n }}\n}}\n",
                library.display()
            ),
        )
        .unwrap();
        fs::create_dir_all(library.join("steamapps/common/Barotrauma")).unwrap();
        let data_home = home.join(".local/share");
        fs::create_dir_all(
            data_home
                .join(DAEDALIC_DIR_NAME)
                .join(BAROTRAUMA_DIR_NAME)
                .join(WORKSHOP_MODS_DIR)
                .join(WORKSHOP_INSTALLED_DIR),
        )
        .unwrap();
        let steamcmd_home = home.join(".steam/steamcmd");
        fs::create_dir_all(&steamcmd_home).unwrap();
        fs::write(steamcmd_home.join("steamcmd.sh"), b"#!/bin/sh\n").unwrap();

        let found = discover_with_env(&env(&home, &data_home));
        assert_eq!(found.steam_roots, vec![steam]);
        assert!(found.steam_libraries.contains(&library));
        assert_eq!(
            found.game_install,
            Some(library.join("steamapps/common/Barotrauma"))
        );
        assert!(found.client_data_dir.is_some());
        assert_eq!(found.steamcmd_home, Some(steamcmd_home.clone()));
        assert_eq!(
            found.steamcmd_executable,
            Some(steamcmd_home.join("steamcmd.sh"))
        );
    }

    #[test]
    fn missing_game_leaves_game_install_empty() {
        let root = TempDir::new().unwrap();
        let home = root.path().join("home");
        let data_home = home.join(".local/share");
        fs::create_dir_all(&data_home).unwrap();
        fs::create_dir_all(home.join(".local/share/Steam/steamapps")).unwrap();

        let found = discover_with_env(&env(&home, &data_home));
        assert!(found.game_install.is_none());
    }

    #[test]
    fn fills_only_empty_config_fields() {
        let root = TempDir::new().unwrap();
        let game = root.path().join("steamapps/common/Barotrauma");
        fs::create_dir_all(game.join("LocalMods")).unwrap();
        fs::write(game.join("config_player.xml"), b"<config/>").unwrap();
        let steamcmd_home = root.path().join("steamcmd");
        fs::create_dir_all(&steamcmd_home).unwrap();
        let steamcmd_executable = steamcmd_home.join("steamcmd.sh");
        fs::write(&steamcmd_executable, b"#!/bin/sh\n").unwrap();

        let discovered = DiscoveredPaths {
            game_install: Some(game.clone()),
            steamcmd_home: Some(steamcmd_home.clone()),
            steamcmd_executable: Some(steamcmd_executable.clone()),
            ..Default::default()
        };

        let mut config = Config::default_settings();
        assert!(apply_discovered(&mut config, &discovered));
        assert_eq!(config.game_home, game.display().to_string());
        assert_eq!(config.steamcmd_home, steamcmd_home.display().to_string());
        assert_eq!(
            config
                .steamcmd_config
                .as_ref()
                .and_then(|settings| settings.executable.as_deref()),
            Some(steamcmd_executable.to_str().unwrap())
        );

        let mut chosen = Config::default_settings();
        chosen.game_home = "/user/chosen".to_string();
        chosen.steamcmd_home = "/user/steamcmd".to_string();
        let settings = chosen.steamcmd_config.as_mut().unwrap();
        settings.executable = Some("/user/steamcmd/steamcmd.sh".to_string());
        assert!(!apply_discovered(&mut chosen, &discovered));
        assert_eq!(chosen.game_home, "/user/chosen");
        assert_eq!(chosen.steamcmd_home, "/user/steamcmd");
    }
}
