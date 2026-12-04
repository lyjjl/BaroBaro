//! Tauri commands for the Barotrauma mod manager.
//!
//! Every mod related command accepts an optional `target`:
//! - `None` / `"client"`: the Barotrauma client data directory (`game_home`),
//! - a server id: one of the user supplied dedicated server instances.
//!
//! Client and server state are always kept separate. Applying a server profile
//! never touches the client config and uninstalling a server mod only moves the
//! target entry to a local backup directory.

use configuration::{Config, ServerInstance};
use constants::{BAROTRAUMA_GAME_ID, GLOBAL_CONFIG_FILE, ROAMING};
use fs_utils::hash_directory;
use futures::TryFutureExt;
use imagen::{BackgroundConfig, process_background};
use logger::{debug, error, info, warn};
use mod_analyzer::{
    BarotraumaMod, ModList, backup_config_file, list_backups, parse_dependencies,
    restore_config_backup, write_enabled_mods,
};
use mod_targets::{
    ClientLayout, FILELIST_FILE, ModSource, ServerLayout, SourceDir, SourceMod, Strategy, install,
    uninstall,
};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::build_info::BuildInfo;
use crate::discovery::DiscoveredPaths;
use crate::once::{DOWNLOAD_CANCEL, STEAM_WORKSHOP_CLIENT};
use steam_api::WorkshopItem;
use steamcmd_rs::SteamCMD;

const CLIENT_TARGET: &str = "client";
const CONFIG_BACKUP_KEEP: usize = 5;
const MOD_BACKUP_KEEP: usize = 3;

static SERVER_ID_COUNTER: AtomicU64 = AtomicU64::new(0);

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

fn write_config_file(config: &Config) -> Result<(), String> {
    fs::create_dir_all(ROAMING.clone())
        .map_err(|e| format!("{e}, failed to create config directory."))?;
    config
        .to_file(GLOBAL_CONFIG_FILE.clone())
        .map_err(|e| format!("{e}, failed to write config file."))
}

fn update_config(
    mutator: impl FnOnce(&mut Config) -> Result<(), String>,
) -> Result<Config, String> {
    let mut config = read_config_internal()?;
    mutator(&mut config)?;
    config.migrate();
    write_config_file(&config)?;
    Ok(config)
}

fn read_config_internal() -> Result<Config, String> {
    if GLOBAL_CONFIG_FILE.exists() {
        let mut config = Config::from_file(GLOBAL_CONFIG_FILE.as_path())
            .map_err(|e| format!("{e}, failed to parse config file."))?;
        let before = config.clone();
        config.migrate();
        let discovered = crate::discovery::apply_to_config(&mut config);
        if (config != before || discovered)
            && let Err(error) = write_config_file(&config)
        {
            warn!(error = %error, "Migrated or discovered config could not be saved; using the in-memory value");
        }
        Ok(config)
    } else {
        let mut config = Config::default_settings();
        if crate::discovery::apply_to_config(&mut config)
            && let Err(error) = write_config_file(&config)
        {
            warn!(error = %error, "Discovered config could not be saved; using the in-memory value");
        }
        Ok(config)
    }
}

fn steamcmd_for(config: &Config) -> SteamCMD {
    let mut steamcmd = SteamCMD::default();
    if !config.steamcmd_home.trim().is_empty() {
        steamcmd.set_steamcmd_home(PathBuf::from(config.steamcmd_home.trim()));
    }
    if let Some(executable) = config
        .steamcmd_config
        .as_ref()
        .and_then(|settings| settings.executable.as_deref())
        .filter(|path| !path.trim().is_empty())
    {
        steamcmd.set_executable(Some(PathBuf::from(executable.trim())));
    }
    steamcmd
}

fn sanitize_key(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect()
}

fn new_server_id(existing: &[ServerInstance]) -> String {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    loop {
        let counter = SERVER_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let id = format!("srv-{stamp}-{counter}");
        if !existing.iter().any(|server| server.id == id) {
            return id;
        }
    }
}

fn folder_of(mod_obj: &BarotraumaMod) -> Option<String> {
    mod_obj
        .home_dir
        .as_deref()
        .and_then(|home| Path::new(home).file_name())
        .and_then(OsStr::to_str)
        .map(str::to_string)
}

/// Resolves profile mod names to installed folders, preserving order and
/// reporting names that are not installed in this target.
fn resolve_profile_folders(
    profile: &ModList,
    installed: &[BarotraumaMod],
) -> (Vec<String>, Vec<String>) {
    let mut by_name: HashMap<String, String> = HashMap::new();
    for mod_obj in installed {
        if let Some(folder) = folder_of(mod_obj) {
            // Keep the first installed mod for duplicate display names.
            by_name.entry(mod_obj.name.clone()).or_insert(folder);
        }
    }
    let installed_folders: HashSet<String> = installed.iter().filter_map(folder_of).collect();

    let mut applied = Vec::new();
    let mut missing = Vec::new();
    for name in &profile.mods {
        match by_name.get(name) {
            Some(folder) if installed_folders.contains(folder) => {
                applied.push(folder.clone());
            }
            _ => missing.push(name.clone()),
        }
    }
    (applied, missing)
}

fn profile_path(
    manager: &mod_analyzer::BarotraumaModManager,
    name: &str,
) -> Result<PathBuf, String> {
    manager.mod_list_path(name)
}

fn hash_cache_path(target_key: &str) -> PathBuf {
    if target_key == CLIENT_TARGET {
        ROAMING.join("mod_hashes.json")
    } else {
        ROAMING.join(format!("mod_hashes_{}.json", sanitize_key(target_key)))
    }
}

fn load_hash_cache(target_key: &str) -> HashMap<u64, String> {
    let path = hash_cache_path(target_key);
    if path.exists() {
        fs::read_to_string(&path)
            .ok()
            .and_then(|contents| serde_json::from_str(&contents).ok())
            .unwrap_or_default()
    } else {
        HashMap::new()
    }
}

fn save_hash_cache(target_key: &str, cache: &HashMap<u64, String>) -> Result<(), String> {
    let path = hash_cache_path(target_key);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create hash cache directory: {e}"))?;
    }
    let json = serde_json::to_string_pretty(cache)
        .map_err(|e| format!("Failed to serialize hash cache: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Failed to write hash cache: {e}"))
}

// ---------------------------------------------------------------------------
// Target resolution
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct TargetContext {
    key: String,
    is_server: bool,
    label: String,
    server_id: Option<String>,
    install_dir: PathBuf,
    local_mods_dir: PathBuf,
    mod_lists_dir: PathBuf,
    config_file: PathBuf,
    config_exists: bool,
    strategy: Strategy,
    source_dirs: Vec<(PathBuf, String)>,
    config_backup_dir: PathBuf,
    mod_trash_dir: PathBuf,
}

impl TargetContext {
    fn require_config(&self) -> Result<(), String> {
        if self.config_exists && self.config_file.is_file() {
            Ok(())
        } else {
            Err(format!(
                "config_player.xml was not found at {}. Launch the target once or set its data directory.",
                self.config_file.display()
            ))
        }
    }

    fn source(&self) -> ModSource {
        ModSource::new(self.source_dirs.clone())
    }

    fn backup_config(&self) -> Result<Option<PathBuf>, String> {
        if !self.config_file.is_file() {
            return Ok(None);
        }
        backup_config_file(
            &self.config_file,
            &self.config_backup_dir,
            CONFIG_BACKUP_KEEP,
        )
        .map(Some)
    }
}

fn client_source_dirs(config: &Config) -> Vec<(PathBuf, String)> {
    let mut dirs = Vec::new();
    if !config.game_home.trim().is_empty()
        && let Ok(layout) = ClientLayout::detect(Path::new(config.game_home.trim()))
    {
        dirs.extend(
            ModSource::from_client(&layout)
                .dirs()
                .iter()
                .map(|dir| (dir.path.clone(), format!("client: {}", dir.label))),
        );
    }
    if let Ok(workshop) = steamcmd_for(config).workshop_content_dir(BAROTRAUMA_GAME_ID) {
        dirs.push((workshop, "SteamCMD workshop cache".to_string()));
    }
    dirs
}

fn client_layout_for(config: &Config) -> Option<ClientLayout> {
    let game_home = config.game_home.trim();
    if game_home.is_empty() {
        None
    } else {
        ClientLayout::detect(Path::new(game_home)).ok()
    }
}

fn client_target(config: &Config) -> Result<TargetContext, String> {
    let game_home = config.game_home.trim();
    if game_home.is_empty() {
        return Err(
            "The Barotrauma client data directory is not configured. Set it in Settings first."
                .to_string(),
        );
    }
    let layout = ClientLayout::detect(Path::new(game_home))?;
    let strategy = Strategy::from_i32(config.install_strategy)
        .map_err(|e| format!("{e} (client install strategy)"))?;
    Ok(TargetContext {
        key: CLIENT_TARGET.to_string(),
        is_server: false,
        label: "Barotrauma client".to_string(),
        server_id: None,
        install_dir: layout.data_dir.clone(),
        local_mods_dir: layout.local_mods_dir.clone(),
        mod_lists_dir: layout.mod_lists_dir.clone(),
        config_exists: layout.config_exists,
        config_file: layout.config_file,
        strategy,
        source_dirs: client_source_dirs(config),
        config_backup_dir: ROAMING.join("backups").join(CLIENT_TARGET).join("config"),
        mod_trash_dir: layout.local_mods_dir.join(".barobaro_trash"),
    })
}

fn server_target(config: &Config, server_id: &str) -> Result<TargetContext, String> {
    let instance = config
        .servers
        .iter()
        .find(|server| server.id == server_id)
        .ok_or_else(|| format!("Dedicated server instance not found: {server_id}"))?;
    if instance.install_dir.trim().is_empty() {
        return Err(format!(
            "Dedicated server '{}' has no directory configured.",
            instance.name
        ));
    }
    let data_dir = instance
        .data_dir
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from);
    let mut layout =
        ServerLayout::detect(Path::new(instance.install_dir.trim()), data_dir.as_deref())?;
    if let Some(client) = client_layout_for(config) {
        layout.avoid_client_data(&client);
    }
    let strategy = Strategy::from_i32(instance.install_strategy)
        .map_err(|e| format!("{e} (server install strategy)"))?;
    debug!(
        server = %instance.id,
        config = %layout.config_file.display(),
        local_mods = %layout.local_mods_dir.display(),
        mod_lists = %layout.mod_lists_dir.display(),
        "Resolved dedicated server target"
    );

    let mut source_dirs = client_source_dirs(config);
    for dir in &layout.workshop_installed_dirs {
        source_dirs.push((dir.clone(), "server WorkshopMods".to_string()));
    }

    Ok(TargetContext {
        key: instance.id.clone(),
        is_server: true,
        label: instance.name.clone(),
        server_id: Some(instance.id.clone()),
        install_dir: layout.install_dir.clone(),
        local_mods_dir: layout.local_mods_dir.clone(),
        mod_lists_dir: layout.mod_lists_dir.clone(),
        config_file: layout.config_file.clone(),
        config_exists: layout.config_exists,
        strategy,
        source_dirs,
        config_backup_dir: ROAMING
            .join("backups")
            .join(format!("server-{}", sanitize_key(&instance.id)))
            .join("config"),
        mod_trash_dir: layout.local_mods_dir.join(".barobaro_trash"),
    })
}

fn target_context(config: &Config, target: Option<&str>) -> Result<TargetContext, String> {
    match target.map(str::trim) {
        None | Some("") | Some(CLIENT_TARGET) => client_target(config),
        Some(server_id) => server_target(config, server_id),
    }
}

fn manager_for(target: &TargetContext) -> Result<mod_analyzer::BarotraumaModManager, String> {
    let mut manager = mod_analyzer::BarotraumaModManager::new(
        target.local_mods_dir.clone(),
        target.mod_lists_dir.clone(),
        target.config_file.clone(),
    );
    manager.refresh_mods()?;
    Ok(manager)
}

// ---------------------------------------------------------------------------
// Basic configuration
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn write_config(mut config: Config) -> Result<(), String> {
    config.migrate();
    write_config_file(&config)
}

#[tauri::command]
pub fn read_config() -> Result<Config, String> {
    read_config_internal()
}

#[tauri::command]
pub fn get_default_config() -> Config {
    Config::default_settings()
}

/// Returns paths found in common Steam/SteamCMD/Barotrauma locations.
/// Discovery only inspects known roots and Steam library metadata.
#[tauri::command]
pub fn discover_paths() -> DiscoveredPaths {
    crate::discovery::discover()
}

/// Lists installed mods for the client or one dedicated server.
#[tauri::command]
pub async fn list_installed_mods(target: Option<String>) -> Result<Vec<BarotraumaMod>, String> {
    let config = read_config_internal()?;
    let target = target_context(&config, target.as_deref())?;
    let manager = manager_for(&target)?;
    Ok(manager.get_mods().to_vec())
}

#[tauri::command]
pub async fn list_enabled_mods(target: Option<String>) -> Result<Vec<BarotraumaMod>, String> {
    let config = read_config_internal()?;
    let target = target_context(&config, target.as_deref())?;
    target.require_config()?;
    manager_for(&target)?.enabled_mods()
}

#[tauri::command]
pub async fn retrieve_mod_metadata(
    mods: Vec<BarotraumaMod>,
    batch_size: usize,
) -> Result<Vec<BarotraumaMod>, String> {
    mod_analyzer::retrieve_mod_metadata(
        mods,
        batch_size,
        STEAM_WORKSHOP_CLIENT.read().await.deref(),
    )
    .map_err(|e| format!("{e}, failed to retrieve mod metadata."))
    .await
}

// ---------------------------------------------------------------------------
// Install / uninstall
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledModReport {
    pub mod_id: u64,
    pub folder: String,
    pub source: PathBuf,
    pub target: PathBuf,
    pub strategy: Strategy,
    pub replaced: bool,
    pub files: u64,
    pub directories: u64,
    pub links: u64,
    pub already_present: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedModReport {
    pub mod_id: u64,
    pub folder: String,
    pub error: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallReport {
    pub target: String,
    pub target_label: String,
    pub install_dir: PathBuf,
    pub local_mods_dir: PathBuf,
    pub config_file: PathBuf,
    pub strategy: Strategy,
    pub installed: Vec<InstalledModReport>,
    pub failed: Vec<FailedModReport>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallPreviewItem {
    pub mod_id: u64,
    pub folder: String,
    pub source: Option<PathBuf>,
    pub target: PathBuf,
    pub strategy: Strategy,
    pub already_present: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallPreview {
    pub target: String,
    pub target_label: String,
    pub install_dir: PathBuf,
    pub local_mods_dir: PathBuf,
    pub config_file: PathBuf,
    pub strategy: Strategy,
    pub items: Vec<InstallPreviewItem>,
}

fn resolve_source_for_id(
    config: &Config,
    target: &TargetContext,
    mod_id: u64,
    explicit_source: Option<&str>,
) -> Result<PathBuf, String> {
    if let Some(source) = explicit_source.filter(|path| !path.trim().is_empty()) {
        let source = PathBuf::from(source.trim());
        if source.join(FILELIST_FILE).is_file() {
            return Ok(source);
        }
        let candidate = source.join(mod_id.to_string());
        if candidate.join(FILELIST_FILE).is_file() {
            return Ok(candidate);
        }
        return Err(format!(
            "Mod {mod_id} was not found in the supplied source directory {}.",
            source.display()
        ));
    }

    if let Ok(workshop) = steamcmd_for(config).workshop_item_dir(BAROTRAUMA_GAME_ID, mod_id)
        && workshop.join(FILELIST_FILE).is_file()
    {
        return Ok(workshop);
    }
    if let Some(found) = target.source().find(&mod_id.to_string()) {
        return Ok(found);
    }
    if !config.game_home.trim().is_empty()
        && let Ok(layout) = ClientLayout::detect(Path::new(config.game_home.trim()))
    {
        let manager = mod_analyzer::BarotraumaModManager::new(
            layout.local_mods_dir,
            layout.mod_lists_dir,
            layout.config_file,
        );
        if let Some(found) = manager.find_mod(mod_id)
            && let Some(home) = found.home_dir.as_deref()
        {
            return Ok(PathBuf::from(home));
        }
    }

    Err(format!(
        "Mod {mod_id} was not found in the client mod directories or the SteamCMD workshop cache. \
         Download it first or choose a source directory that contains the mod."
    ))
}

fn install_one(
    target: &TargetContext,
    mod_id: u64,
    folder: &str,
    source: &Path,
    strategy: Strategy,
    replace: bool,
) -> Result<InstalledModReport, String> {
    let destination = target.local_mods_dir.join(folder);
    let canonical_source = fs::canonicalize(source)
        .map_err(|e| format!("Failed to resolve source {}: {e}", source.display()))?;
    let canonical_destination = fs::canonicalize(&destination).unwrap_or(destination.clone());

    if canonical_source == canonical_destination {
        return Ok(InstalledModReport {
            mod_id,
            folder: folder.to_string(),
            source: canonical_source,
            target: destination,
            strategy,
            replaced: false,
            files: 0,
            directories: 0,
            links: 0,
            already_present: true,
        });
    }

    let outcome = install(&mod_targets::InstallRequest {
        source: canonical_source.clone(),
        destination_root: target.local_mods_dir.clone(),
        name: folder.to_string(),
        strategy,
        replace,
        trash_root: Some(target.mod_trash_dir.clone()),
    })?;

    Ok(InstalledModReport {
        mod_id,
        folder: folder.to_string(),
        source: canonical_source,
        target: outcome.target,
        strategy: outcome.strategy,
        replaced: outcome.replaced,
        files: outcome.files,
        directories: outcome.directories,
        links: outcome.links,
        already_present: false,
    })
}

fn finish_install(cache_key: &str, installed: &[InstalledModReport]) -> Result<(), String> {
    if installed.is_empty() {
        return Ok(());
    }
    let mut cache = load_hash_cache(cache_key);
    for report in installed {
        if report.already_present {
            continue;
        }
        match hash_directory(&report.target) {
            Ok(hash) => {
                if report.mod_id != 0 {
                    cache.insert(report.mod_id, hash);
                }
            }
            Err(error) => {
                warn!(mod_id = report.mod_id, error = %error, "Failed to hash installed mod");
            }
        }
    }
    save_hash_cache(cache_key, &cache)
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallReport {
    pub target: String,
    pub removed: Vec<String>,
    pub backups: Vec<PathBuf>,
    pub errors: Vec<String>,
}

#[tauri::command]
pub async fn install_mods(
    mod_ids: Vec<u64>,
    target: Option<String>,
    strategy: Option<i32>,
    source: Option<String>,
    replace: Option<bool>,
) -> Result<InstallReport, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    let strategy = match strategy {
        Some(value) => Strategy::from_i32(value)?,
        None => context.strategy,
    };
    let replace = replace.unwrap_or(true);
    debug!(
        target = %context.key,
        mod_count = mod_ids.len(),
        strategy = strategy.as_str(),
        "install_mods: invoked"
    );

    let _ = context.backup_config();
    let mut report = InstallReport {
        target: context.key.clone(),
        target_label: context.label.clone(),
        install_dir: context.install_dir.clone(),
        local_mods_dir: context.local_mods_dir.clone(),
        config_file: context.config_file.clone(),
        strategy,
        installed: Vec::new(),
        failed: Vec::new(),
    };

    for mod_id in mod_ids {
        let resolved = resolve_source_for_id(&config, &context, mod_id, source.as_deref());
        let source_path = match resolved {
            Ok(path) => path,
            Err(error) => {
                report.failed.push(FailedModReport {
                    mod_id,
                    folder: mod_id.to_string(),
                    error,
                });
                continue;
            }
        };
        let folder = source_path
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or(&mod_id.to_string())
            .to_string();
        match install_one(&context, mod_id, &folder, &source_path, strategy, replace) {
            Ok(installed) => report.installed.push(installed),
            Err(error) => {
                error!(mod_id, folder = %folder, error = %error, "install_mods: failed");
                report.failed.push(FailedModReport {
                    mod_id,
                    folder,
                    error,
                });
            }
        }
    }

    finish_install(&context.key, &report.installed)?;
    info!(
        target = %context.key,
        installed = report.installed.len(),
        failed = report.failed.len(),
        "install_mods: completed"
    );
    Ok(report)
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientSourceView {
    pub dirs: Vec<SourceDir>,
    pub mods: Vec<SourceMod>,
}

/// Lists read-only client mod directories and every content package they
/// contain. Used to install an existing client mod into a dedicated server.
#[tauri::command]
pub fn list_client_mod_sources() -> Result<ClientSourceView, String> {
    let config = read_config_internal()?;
    if config.game_home.trim().is_empty() {
        return Err("The Barotrauma client data directory is not configured.".to_string());
    }
    let layout = ClientLayout::detect(Path::new(config.game_home.trim()))?;
    let source = ModSource::from_client(&layout);
    Ok(ClientSourceView {
        dirs: source.dirs().to_vec(),
        mods: source.scan(),
    })
}

#[tauri::command]
pub async fn install_client_mods(
    folders: Vec<String>,
    target: Option<String>,
    strategy: Option<i32>,
    source: Option<String>,
    replace: Option<bool>,
) -> Result<InstallReport, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    let strategy = match strategy {
        Some(value) => Strategy::from_i32(value)?,
        None => context.strategy,
    };
    let replace = replace.unwrap_or(true);
    let source_set = context.source();
    let manager = manager_for(&context)?;
    let explicit = source
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty());

    let _ = context.backup_config();
    let mut report = InstallReport {
        target: context.key.clone(),
        target_label: context.label.clone(),
        install_dir: context.install_dir.clone(),
        local_mods_dir: context.local_mods_dir.clone(),
        config_file: context.config_file.clone(),
        strategy,
        installed: Vec::new(),
        failed: Vec::new(),
    };

    for folder in folders {
        if let Some(existing) = manager.find_mod_by_folder(&folder) {
            let target = existing
                .home_dir
                .as_deref()
                .map(PathBuf::from)
                .unwrap_or_else(|| context.local_mods_dir.join(&folder));
            report.installed.push(InstalledModReport {
                mod_id: folder.parse::<u64>().unwrap_or(0),
                folder: folder.clone(),
                source: target.clone(),
                target,
                strategy,
                replaced: false,
                files: 0,
                directories: 0,
                links: 0,
                already_present: true,
            });
            continue;
        }
        if mod_targets::validate_name(&folder).is_err() {
            report.failed.push(FailedModReport {
                mod_id: 0,
                folder,
                error: "Invalid mod folder name.".to_string(),
            });
            continue;
        }
        let source_path = explicit
            .map(PathBuf::from)
            .and_then(|root| {
                let nested = root.join(&folder);
                if nested.join(FILELIST_FILE).is_file() {
                    Some(nested)
                } else if root.join(FILELIST_FILE).is_file()
                    && root.file_name().and_then(OsStr::to_str) == Some(folder.as_str())
                {
                    Some(root)
                } else {
                    None
                }
            })
            .or_else(|| source_set.find(&folder));
        let Some(source_path) = source_path else {
            report.failed.push(FailedModReport {
                mod_id: 0,
                folder,
                error: "Mod was not found in any configured source directory.".to_string(),
            });
            continue;
        };
        let mod_id = folder.parse::<u64>().unwrap_or(0);
        match install_one(&context, mod_id, &folder, &source_path, strategy, replace) {
            Ok(installed) => report.installed.push(installed),
            Err(error) => report.failed.push(FailedModReport {
                mod_id,
                folder,
                error,
            }),
        }
    }

    finish_install(&context.key, &report.installed)?;
    Ok(report)
}

#[tauri::command]
pub async fn preview_install(
    mod_ids: Vec<u64>,
    target: Option<String>,
    strategy: Option<i32>,
    source: Option<String>,
) -> Result<InstallPreview, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    let strategy = match strategy {
        Some(value) => Strategy::from_i32(value)?,
        None => context.strategy,
    };
    let mut items = Vec::with_capacity(mod_ids.len());
    for mod_id in mod_ids {
        match resolve_source_for_id(&config, &context, mod_id, source.as_deref()) {
            Ok(source_path) => {
                let folder = source_path
                    .file_name()
                    .and_then(OsStr::to_str)
                    .unwrap_or_default()
                    .to_string();
                let destination = context.local_mods_dir.join(&folder);
                let already_present = fs::canonicalize(&source_path)
                    .ok()
                    .and_then(|source| {
                        fs::canonicalize(&destination)
                            .ok()
                            .map(|destination| source == destination)
                    })
                    .unwrap_or(false);
                items.push(InstallPreviewItem {
                    mod_id,
                    folder,
                    source: Some(source_path),
                    target: destination,
                    strategy,
                    already_present,
                    error: None,
                });
            }
            Err(error) => items.push(InstallPreviewItem {
                mod_id,
                folder: mod_id.to_string(),
                source: None,
                target: context.local_mods_dir.join(mod_id.to_string()),
                strategy,
                already_present: false,
                error: Some(error),
            }),
        }
    }
    Ok(InstallPreview {
        target: context.key,
        target_label: context.label,
        install_dir: context.install_dir,
        local_mods_dir: context.local_mods_dir,
        config_file: context.config_file,
        strategy,
        items,
    })
}

#[tauri::command]
pub async fn uninstall_mods(
    mod_ids: Vec<u64>,
    target: Option<String>,
) -> Result<UninstallReport, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    let manager = manager_for(&context)?;
    let mut folders = Vec::new();
    for mod_id in &mod_ids {
        if let Some(found) = manager.find_mod(*mod_id)
            && let Some(folder) = folder_of(found)
        {
            folders.push(folder);
        }
    }
    uninstall_folders(&context, folders, &mod_ids).await
}

#[tauri::command]
pub async fn uninstall_mod_folders(
    folders: Vec<String>,
    target: Option<String>,
) -> Result<UninstallReport, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    uninstall_folders(&context, folders, &[]).await
}

async fn uninstall_folders(
    context: &TargetContext,
    folders: Vec<String>,
    requested_ids: &[u64],
) -> Result<UninstallReport, String> {
    let mut report = UninstallReport {
        target: context.key.clone(),
        removed: Vec::new(),
        backups: Vec::new(),
        errors: Vec::new(),
    };
    if folders.is_empty() {
        return Err("No matching mods found for the given IDs.".to_string());
    }

    let _ = context.backup_config();
    let mut unique = HashSet::new();
    for folder in folders {
        if !unique.insert(folder.clone()) {
            continue;
        }
        match uninstall(
            &context.local_mods_dir,
            &folder,
            &context.mod_trash_dir,
            MOD_BACKUP_KEEP,
        ) {
            Ok(outcome) => {
                info!(
                    target = %context.key,
                    folder = %folder,
                    backup = %outcome.trashed_to.display(),
                    "Uninstalled mod from target; source was not touched"
                );
                report.removed.push(folder);
                report.backups.push(outcome.trashed_to);
            }
            Err(error) => {
                error!(target = %context.key, folder = %folder, error = %error, "Uninstall failed");
                report.errors.push(format!("{folder}: {error}"));
            }
        }
    }

    if !report.removed.is_empty() {
        let mut cache = load_hash_cache(&context.key);
        for mod_id in requested_ids {
            cache.remove(mod_id);
        }
        save_hash_cache(&context.key, &cache)?;
    }
    Ok(report)
}

#[tauri::command]
pub async fn get_mod_occupation(mod_id: u64, target: Option<String>) -> Result<u64, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    manager_for(&context)?.get_mod_occupation(mod_id)
}

#[tauri::command]
pub async fn get_mod_hash(mod_id: u64, target: Option<String>) -> Result<String, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    manager_for(&context)?.get_mod_hash(mod_id)
}

#[tauri::command]
pub async fn get_mod_occupation_by_folder(
    folder: String,
    target: Option<String>,
) -> Result<u64, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    let manager = manager_for(&context)?;
    manager
        .find_mod_by_folder(&folder)
        .ok_or_else(|| "Mod not found".to_string())?
        .mod_occupation()
}

#[tauri::command]
pub async fn get_mod_hash_by_folder(
    folder: String,
    target: Option<String>,
) -> Result<String, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    let manager = manager_for(&context)?;
    manager
        .find_mod_by_folder(&folder)
        .ok_or_else(|| "Mod not found".to_string())?
        .mod_hash()
}

// ---------------------------------------------------------------------------
// Profiles
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn list_mod_lists(target: Option<String>) -> Result<Vec<ModList>, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    manager_for(&context)?.discover_mod_lists()
}

#[tauri::command]
pub async fn create_mod_list(
    profile_name: String,
    target: Option<String>,
) -> Result<ModList, String> {
    ModList::validate_profile_name(&profile_name)?;
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    context.require_config()?;
    let manager = manager_for(&context)?;
    let enabled = manager.enabled_mods()?;
    if enabled.is_empty() {
        return Err("No enabled mods to save as a profile.".to_string());
    }
    let base_package = manager
        .enabled_config()
        .map(|parsed| parsed.base_package_name())
        .unwrap_or_else(|_| "Vanilla".to_string());
    let mod_list = ModList {
        profile_name: profile_name.clone(),
        base_package,
        mods: enabled.iter().map(|mod_obj| mod_obj.name.clone()).collect(),
    };
    manager.save_mod_list(&mod_list)?;
    info!(
        target = %context.key,
        profile = %profile_name,
        mods = enabled.len(),
        "Created profile"
    );
    Ok(mod_list)
}

#[tauri::command]
pub async fn delete_mod_list(profile_name: String, target: Option<String>) -> Result<(), String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    manager_for(&context)?.delete_mod_list(&profile_name)?;
    clear_active_profile_if(&context, &profile_name)?;
    info!(target = %context.key, profile = %profile_name, "Deleted profile");
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileDiff {
    only_in_a: Vec<String>,
    only_in_b: Vec<String>,
    in_both: Vec<String>,
}

#[tauri::command]
pub async fn rename_profile(
    old_name: String,
    new_name: String,
    target: Option<String>,
) -> Result<ModList, String> {
    ModList::validate_profile_name(&new_name)?;
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    let manager = manager_for(&context)?;
    let old_path = profile_path(&manager, &old_name)?;
    if !old_path.exists() {
        return Err(format!("Profile '{}' not found.", old_name));
    }
    if old_name == new_name {
        return ModList::from_xml_path(&old_path)
            .map_err(|e| format!("{e}, failed to read profile."));
    }
    let new_path = profile_path(&manager, &new_name)?;
    if new_name != old_name && new_path.exists() {
        return Err(format!("Profile '{}' already exists.", new_name));
    }
    let mut mod_list =
        ModList::from_xml_path(&old_path).map_err(|e| format!("{e}, failed to read profile."))?;
    mod_list.profile_name = new_name.clone();
    manager.save_mod_list(&mod_list)?;
    manager.delete_mod_list(&old_name)?;
    update_active_profile_name(&context, &old_name, Some(&new_name))?;
    Ok(mod_list)
}

#[tauri::command]
pub async fn compare_profiles(
    name_a: String,
    name_b: String,
    target: Option<String>,
) -> Result<ProfileDiff, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    let manager = manager_for(&context)?;
    let path_a = profile_path(&manager, &name_a)?;
    let path_b = profile_path(&manager, &name_b)?;
    if !path_a.exists() {
        return Err(format!("Profile '{}' not found.", name_a));
    }
    if !path_b.exists() {
        return Err(format!("Profile '{}' not found.", name_b));
    }
    let list_a =
        ModList::from_xml_path(&path_a).map_err(|e| format!("{e}, failed to read profile."))?;
    let list_b =
        ModList::from_xml_path(&path_b).map_err(|e| format!("{e}, failed to read profile."))?;
    let set_a: HashSet<&str> = list_a.mods.iter().map(String::as_str).collect();
    let set_b: HashSet<&str> = list_b.mods.iter().map(String::as_str).collect();
    Ok(ProfileDiff {
        only_in_a: set_a.difference(&set_b).map(|s| s.to_string()).collect(),
        only_in_b: set_b.difference(&set_a).map(|s| s.to_string()).collect(),
        in_both: set_a.intersection(&set_b).map(|s| s.to_string()).collect(),
    })
}

#[tauri::command]
pub async fn export_profile(
    profile_name: String,
    export_path: String,
    target: Option<String>,
) -> Result<(), String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    let path = profile_path(&manager_for(&context)?, &profile_name)?;
    if !path.exists() {
        return Err(format!("Profile '{}' not found.", profile_name));
    }
    fs::copy(&path, &export_path).map_err(|e| format!("{e}, failed to export profile."))?;
    Ok(())
}

#[tauri::command]
pub async fn import_profile(path: String, target: Option<String>) -> Result<ModList, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    let mod_list =
        ModList::from_xml_path(&path).map_err(|e| format!("{e}, failed to read profile file."))?;
    ModList::validate_profile_name(&mod_list.profile_name)?;
    manager_for(&context)?.save_mod_list(&mod_list)?;
    info!(
        target = %context.key,
        profile = %mod_list.profile_name,
        path = %path,
        "Imported profile"
    );
    Ok(mod_list)
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyReport {
    pub target: String,
    pub profile: String,
    pub applied: Vec<String>,
    pub missing: Vec<String>,
    pub changed: bool,
    pub backup: Option<PathBuf>,
}

#[tauri::command]
pub async fn apply_mod_list(
    profile_name: String,
    target: Option<String>,
) -> Result<ApplyReport, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    context.require_config()?;
    let manager = manager_for(&context)?;
    let profile = profile_path(&manager, &profile_name)?;
    if !profile.exists() {
        return Err(format!("Profile '{}' not found.", profile_name));
    }
    let mod_list =
        ModList::from_xml_path(&profile).map_err(|e| format!("{e}, failed to read profile."))?;

    let (applied, missing) = resolve_profile_folders(&mod_list, manager.get_mods());

    let write_report = write_enabled_mods(
        &context.config_file,
        &applied,
        &context.config_backup_dir,
        CONFIG_BACKUP_KEEP,
    )?;

    set_active_profile_value(&context, Some(profile_name.clone()))?;
    info!(
        target = %context.key,
        profile = %profile_name,
        applied = applied.len(),
        missing = missing.len(),
        changed = write_report.changed,
        "Applied profile"
    );
    Ok(ApplyReport {
        target: context.key,
        profile: profile_name,
        applied,
        missing,
        changed: write_report.changed,
        backup: write_report.backup,
    })
}

#[tauri::command]
pub fn set_active_profile(profile_name: String, target: Option<String>) -> Result<(), String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    let manager = manager_for(&context)?;
    let path = profile_path(&manager, &profile_name)?;
    if !path.exists() {
        return Err(format!("Profile '{}' not found.", profile_name));
    }
    set_active_profile_inner(&context, Some(profile_name))
}

#[tauri::command]
pub fn clear_active_profile(target: Option<String>) -> Result<(), String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    set_active_profile_inner(&context, None)
}

fn set_active_profile_inner(
    context: &TargetContext,
    profile: Option<String>,
) -> Result<(), String> {
    if context.is_server {
        let server_id = context.server_id.clone().unwrap_or_default();
        update_config(|config| {
            let instance = config
                .servers
                .iter_mut()
                .find(|server| server.id == server_id)
                .ok_or_else(|| format!("Dedicated server instance not found: {server_id}"))?;
            instance.active_profile = profile;
            Ok(())
        })?;
    } else {
        update_config(|config| {
            config.active_profile = profile;
            Ok(())
        })?;
    }
    Ok(())
}

fn set_active_profile_value(
    context: &TargetContext,
    profile: Option<String>,
) -> Result<(), String> {
    set_active_profile_inner(context, profile)
}

fn clear_active_profile_if(context: &TargetContext, profile_name: &str) -> Result<(), String> {
    let active = if context.is_server {
        let config = read_config_internal()?;
        config
            .servers
            .iter()
            .find(|server| Some(&server.id) == context.server_id.as_ref())
            .and_then(|server| server.active_profile.clone())
    } else {
        read_config_internal()?.active_profile
    };
    if active.as_deref() == Some(profile_name) {
        set_active_profile_inner(context, None)?;
    }
    Ok(())
}

fn update_active_profile_name(
    context: &TargetContext,
    old_name: &str,
    new_name: Option<&str>,
) -> Result<(), String> {
    let active = if context.is_server {
        let config = read_config_internal()?;
        config
            .servers
            .iter()
            .find(|server| Some(&server.id) == context.server_id.as_ref())
            .and_then(|server| server.active_profile.clone())
    } else {
        read_config_internal()?.active_profile
    };
    if active.as_deref() == Some(old_name) {
        set_active_profile_inner(context, new_name.map(str::to_string))?;
    }
    Ok(())
}

#[tauri::command]
pub async fn reorder_enabled_mods(
    ordered_ids: Vec<u64>,
    target: Option<String>,
) -> Result<(), String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    context.require_config()?;
    let manager = manager_for(&context)?;
    let mut used = HashSet::new();
    let mut folders = Vec::new();
    for mod_id in ordered_ids {
        let found = manager
            .get_mods()
            .iter()
            .filter(|mod_obj| mod_obj.steam_workshop_id == mod_id)
            .filter_map(folder_of)
            .find(|folder| !used.contains(folder));
        match found {
            Some(folder) => {
                used.insert(folder.clone());
                folders.push(folder);
            }
            None => return Err(format!("Invalid mod ID: {mod_id}")),
        }
    }
    reorder_folders(&context, folders)
}

#[tauri::command]
pub async fn reorder_enabled_folders(
    folders: Vec<String>,
    target: Option<String>,
) -> Result<(), String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    context.require_config()?;
    reorder_folders(&context, folders)
}

fn reorder_folders(context: &TargetContext, folders: Vec<String>) -> Result<(), String> {
    let manager = manager_for(context)?;
    for folder in &folders {
        if manager.find_mod_by_folder(folder).is_none() {
            return Err(format!("Mod is not installed: {folder}"));
        }
    }
    write_enabled_mods(
        &context.config_file,
        &folders,
        &context.config_backup_dir,
        CONFIG_BACKUP_KEEP,
    )?;
    info!(
        target = %context.key,
        mods = folders.len(),
        "Reordered enabled mods"
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// Updates and dependency checks
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ModUpdateStatus {
    pub mod_id: u64,
    pub needs_update: bool,
    pub stored_hash: Option<String>,
    pub current_hash: Option<String>,
}

#[tauri::command]
pub async fn check_mod_updates(
    mod_ids: Vec<u64>,
    target: Option<String>,
) -> Result<Vec<ModUpdateStatus>, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    let manager = manager_for(&context)?;
    let cache = load_hash_cache(&context.key);

    let mut results = Vec::with_capacity(mod_ids.len());
    for mod_id in mod_ids {
        let mod_obj = manager.find_mod(mod_id);
        let stored_hash = cache.get(&mod_id).cloned();
        let current_hash = mod_obj.and_then(|mod_obj| mod_obj.mod_hash().ok());
        let needs_update = match (&stored_hash, &current_hash) {
            (Some(stored), Some(current)) => stored != current,
            _ => true,
        };
        results.push(ModUpdateStatus {
            mod_id,
            needs_update,
            stored_hash,
            current_hash,
        });
    }
    Ok(results)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingDependency {
    pub mod_name: String,
    pub mod_steam_id: u64,
    pub dependency_name: String,
    pub dependency_steam_id: Option<u64>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictReport {
    pub missing_dependencies: Vec<MissingDependency>,
}

#[tauri::command]
pub async fn detect_mod_conflicts(target: Option<String>) -> Result<ConflictReport, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    context.require_config()?;
    let manager = manager_for(&context)?;
    let enabled = manager.enabled_mods()?;
    let enabled_ids: HashSet<u64> = enabled
        .iter()
        .map(|mod_obj| mod_obj.steam_workshop_id)
        .filter(|mod_id| *mod_id != 0)
        .collect();
    let enabled_names: HashSet<&str> = enabled
        .iter()
        .map(|mod_obj| mod_obj.name.as_str())
        .collect();

    let mut missing = Vec::new();
    for mod_obj in &enabled {
        let Some(home_dir) = mod_obj.home_dir.as_deref() else {
            continue;
        };
        let xml_path = Path::new(home_dir).join(constants::MOD_FILELIST_FILE);
        let Ok(xml) = fs::read_to_string(&xml_path) else {
            continue;
        };
        let Ok(dependencies) = parse_dependencies(&xml) else {
            continue;
        };
        for dependency in &dependencies {
            let found = match dependency.steam_workshop_id {
                Some(id) if id != 0 => enabled_ids.contains(&id),
                _ => enabled_names.contains(dependency.name.as_str()),
            };
            if !found {
                missing.push(MissingDependency {
                    mod_name: mod_obj.name.clone(),
                    mod_steam_id: mod_obj.steam_workshop_id,
                    dependency_name: dependency.name.clone(),
                    dependency_steam_id: dependency.steam_workshop_id,
                });
            }
        }
    }
    Ok(ConflictReport {
        missing_dependencies: missing,
    })
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkshopUpdateStatus {
    pub mod_id: u64,
    pub mod_name: String,
    pub has_update: bool,
    pub local_last_modified: Option<u64>,
    pub workshop_last_updated: Option<u64>,
}

#[tauri::command]
pub async fn check_workshop_updates(
    target: Option<String>,
) -> Result<Vec<WorkshopUpdateStatus>, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    let enabled = manager_for(&context)?.enabled_mods()?;
    if enabled.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<u64> = enabled
        .iter()
        .map(|mod_obj| mod_obj.steam_workshop_id)
        .filter(|mod_id| *mod_id > 0)
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let workshop_items = STEAM_WORKSHOP_CLIENT
        .read()
        .await
        .get_items_batched(ids, config.metadata_retrieve_batchsize as usize)
        .map_err(|e| format!("{e}, failed to check workshop updates."))
        .await?;
    let workshop_map: HashMap<u64, &WorkshopItem> = workshop_items
        .iter()
        .map(|item| (item.published_file_id, item))
        .collect();
    Ok(enabled
        .iter()
        .filter(|mod_obj| mod_obj.steam_workshop_id > 0)
        .map(|mod_obj| {
            let workshop_time = workshop_map
                .get(&mod_obj.steam_workshop_id)
                .map(|item| item.time_updated);
            let has_update = match (mod_obj.last_modified, workshop_time) {
                (Some(local), Some(workshop)) => workshop > local,
                (None, Some(_)) => true,
                _ => false,
            };
            WorkshopUpdateStatus {
                mod_id: mod_obj.steam_workshop_id,
                mod_name: mod_obj.name.clone(),
                has_update,
                local_last_modified: mod_obj.last_modified,
                workshop_last_updated: workshop_time,
            }
        })
        .collect())
}

// ---------------------------------------------------------------------------
// Server instances
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerView {
    pub instance: ServerInstance,
    pub layout: Option<ServerLayout>,
    pub error: Option<String>,
}

fn server_view(instance: &ServerInstance, client: Option<&ClientLayout>) -> ServerView {
    if instance.install_dir.trim().is_empty() {
        return ServerView {
            instance: instance.clone(),
            layout: None,
            error: Some("Dedicated server directory is not configured.".to_string()),
        };
    }
    let data_dir = instance
        .data_dir
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from);
    match ServerLayout::detect(Path::new(instance.install_dir.trim()), data_dir.as_deref()) {
        Ok(mut layout) => {
            if let Some(client) = client {
                layout.avoid_client_data(client);
            }
            ServerView {
                instance: instance.clone(),
                layout: Some(layout),
                error: None,
            }
        }
        Err(error) => ServerView {
            instance: instance.clone(),
            layout: None,
            error: Some(error),
        },
    }
}

#[tauri::command]
pub fn list_servers() -> Result<Vec<ServerView>, String> {
    let config = read_config_internal()?;
    let client = client_layout_for(&config);
    Ok(config
        .servers
        .iter()
        .map(|instance| server_view(instance, client.as_ref()))
        .collect())
}

#[tauri::command]
pub fn detect_server_layout(
    install_dir: String,
    data_dir: Option<String>,
) -> Result<ServerLayout, String> {
    let data_dir = data_dir
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from);
    let mut layout = ServerLayout::detect(Path::new(install_dir.trim()), data_dir.as_deref())?;
    if let Some(client) = client_layout_for(&read_config_internal()?) {
        layout.avoid_client_data(&client);
    }
    Ok(layout)
}

#[tauri::command]
pub fn add_server(mut instance: ServerInstance) -> Result<ServerView, String> {
    instance.install_dir = instance.install_dir.trim().to_string();
    instance.name = instance.name.trim().to_string();
    instance.data_dir = instance
        .data_dir
        .map(|path| path.trim().to_string())
        .filter(|path| !path.is_empty());
    if instance.install_dir.is_empty() {
        return Err("A dedicated server directory is required.".to_string());
    }
    if instance.name.is_empty() {
        instance.name = Path::new(&instance.install_dir)
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or("Dedicated Server")
            .to_string();
    }
    Strategy::from_i32(instance.install_strategy)?;

    let data_dir = instance.data_dir.as_deref().map(PathBuf::from);
    let mut layout = ServerLayout::detect(Path::new(&instance.install_dir), data_dir.as_deref())?;
    if let Some(client) = client_layout_for(&read_config_internal()?) {
        layout.avoid_client_data(&client);
    }
    layout.validate()?;

    let config = update_config(|config| {
        if instance.id.is_empty() {
            instance.id = new_server_id(&config.servers);
        }
        if config.servers.iter().any(|server| server.id == instance.id) {
            return Err(format!(
                "Server instance id already exists: {}",
                instance.id
            ));
        }
        config.active_server = Some(instance.id.clone());
        config.servers.push(instance.clone());
        Ok(())
    })?;
    let stored = config
        .servers
        .iter()
        .find(|server| server.id == instance.id)
        .cloned()
        .ok_or_else(|| "Failed to persist the server instance.".to_string())?;
    Ok(server_view(&stored, client_layout_for(&config).as_ref()))
}

#[tauri::command]
pub fn update_server(mut instance: ServerInstance) -> Result<ServerView, String> {
    instance.install_dir = instance.install_dir.trim().to_string();
    instance.name = instance.name.trim().to_string();
    instance.data_dir = instance
        .data_dir
        .map(|path| path.trim().to_string())
        .filter(|path| !path.is_empty());
    if instance.id.is_empty() {
        return Err("Server instance id is required.".to_string());
    }
    if instance.install_dir.is_empty() {
        return Err("A dedicated server directory is required.".to_string());
    }
    if instance.name.is_empty() {
        instance.name = Path::new(&instance.install_dir)
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or("Dedicated Server")
            .to_string();
    }
    Strategy::from_i32(instance.install_strategy)?;

    let data_dir = instance.data_dir.as_deref().map(PathBuf::from);
    let mut layout = ServerLayout::detect(Path::new(&instance.install_dir), data_dir.as_deref())?;
    if let Some(client) = client_layout_for(&read_config_internal()?) {
        layout.avoid_client_data(&client);
    }
    layout.validate()?;

    let config = update_config(|config| {
        let existing = config
            .servers
            .iter_mut()
            .find(|server| server.id == instance.id)
            .ok_or_else(|| format!("Server instance not found: {}", instance.id))?;
        let active_profile = existing.active_profile.clone();
        *existing = instance.clone();
        if existing.active_profile.is_none() {
            existing.active_profile = active_profile;
        }
        Ok(())
    })?;
    let stored = config
        .servers
        .iter()
        .find(|server| server.id == instance.id)
        .cloned()
        .ok_or_else(|| "Failed to persist the server instance.".to_string())?;
    Ok(server_view(&stored, client_layout_for(&config).as_ref()))
}

#[tauri::command]
pub fn remove_server(id: String) -> Result<(), String> {
    update_config(|config| {
        let before = config.servers.len();
        config.servers.retain(|server| server.id != id);
        if config.servers.len() == before {
            return Err(format!("Server instance not found: {id}"));
        }
        if config.active_server.as_deref() == Some(id.as_str()) {
            config.active_server = None;
        }
        Ok(())
    })?;
    info!(server = %id, "Removed dedicated server instance (files were not deleted)");
    Ok(())
}

#[tauri::command]
pub fn set_active_server(id: Option<String>) -> Result<(), String> {
    update_config(|config| {
        match id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(id) => {
                if !config.servers.iter().any(|server| server.id == id) {
                    return Err(format!("Server instance not found: {id}"));
                }
                config.active_server = Some(id.to_string());
            }
            None => config.active_server = None,
        }
        Ok(())
    })?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Client -> server import
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub server_id: String,
    pub profile_name: String,
    pub installed: Vec<String>,
    pub already_present: Vec<String>,
    pub missing: Vec<String>,
    pub profile_path: PathBuf,
}

#[tauri::command]
pub async fn import_client_to_server(
    server_id: String,
    profile_name: Option<String>,
    overwrite: Option<bool>,
) -> Result<ImportReport, String> {
    let config = read_config_internal()?;
    let client = client_target(&config)?;
    client.require_config()?;
    let server = server_target(&config, &server_id)?;
    server.require_config()?;

    let client_manager = manager_for(&client)?;
    let client_config = client_manager.enabled_config()?;
    let client_folders = client_config.enabled_folders();
    if client_folders.is_empty() {
        return Err("The client has no enabled mods to import.".to_string());
    }
    let client_installed: HashMap<String, String> = client_manager
        .get_mods()
        .iter()
        .filter_map(|mod_obj| folder_of(mod_obj).map(|folder| (folder, mod_obj.name.clone())))
        .collect();
    let client_source = client.source();

    let mut server_manager = manager_for(&server)?;
    let mut folders = Vec::new();
    let mut names = Vec::new();
    let mut installed = Vec::new();
    let mut already_present = Vec::new();
    let mut missing = Vec::new();

    let _ = server.backup_config();

    for folder in client_folders {
        let Some(name) = client_installed.get(&folder) else {
            missing.push(folder);
            continue;
        };
        if server_manager.find_mod_by_folder(&folder).is_some() {
            already_present.push(folder.clone());
            folders.push(folder);
            names.push(name.clone());
            continue;
        }
        let source = client_source.find(&folder).or_else(|| {
            folder
                .parse::<u64>()
                .ok()
                .and_then(|mod_id| {
                    steamcmd_for(&config)
                        .workshop_item_dir(BAROTRAUMA_GAME_ID, mod_id)
                        .ok()
                })
                .filter(|path| path.join(FILELIST_FILE).is_file())
        });
        let Some(source) = source else {
            missing.push(folder);
            continue;
        };
        let mod_id = folder.parse::<u64>().unwrap_or(0);
        match install_one(&server, mod_id, &folder, &source, server.strategy, false) {
            Ok(_) => {
                installed.push(folder.clone());
                folders.push(folder);
                names.push(name.clone());
                server_manager.refresh_mods()?;
            }
            Err(error) => {
                warn!(folder = %folder, error = %error, "Failed to install client mod on server");
                missing.push(format!("{folder}: {error}"));
            }
        }
    }

    server_manager = manager_for(&server)?;
    let profile_name = profile_name
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Imported from client".to_string());
    ModList::validate_profile_name(&profile_name)?;
    let profile_path = profile_path(&server_manager, &profile_name)?;
    if profile_path.exists() && !overwrite.unwrap_or(false) {
        return Err(format!(
            "Profile '{}' already exists on the server. Choose another name or allow overwrite.",
            profile_name
        ));
    }
    let profile = ModList {
        profile_name: profile_name.clone(),
        base_package: client_config.base_package_name(),
        mods: names,
    };
    server_manager.save_mod_list(&profile)?;

    Ok(ImportReport {
        server_id,
        profile_name,
        installed,
        already_present,
        missing,
        profile_path,
    })
}

// ---------------------------------------------------------------------------
// Config backups
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn list_config_backups(target: Option<String>) -> Result<Vec<PathBuf>, String> {
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    list_backups(&context.config_backup_dir)
}

#[tauri::command]
pub fn restore_config_backup_command(
    file_name: String,
    target: Option<String>,
) -> Result<(), String> {
    mod_targets::validate_name(&file_name)?;
    let config = read_config_internal()?;
    let context = target_context(&config, target.as_deref())?;
    let backup = context.config_backup_dir.join(&file_name);
    restore_config_backup(
        &context.config_file,
        &backup,
        &context.config_backup_dir,
        CONFIG_BACKUP_KEEP,
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// SteamCMD downloads, workshop browsing and misc
// ---------------------------------------------------------------------------

fn missing_downloads(steamcmd: &SteamCMD, mod_ids: &[u64]) -> Vec<u64> {
    mod_ids
        .iter()
        .copied()
        .filter(|mod_id| {
            steamcmd
                .workshop_item_dir(BAROTRAUMA_GAME_ID, *mod_id)
                .map(|dir| !dir.join(constants::MOD_FILELIST_FILE).is_file())
                .unwrap_or(true)
        })
        .collect()
}

#[tauri::command]
pub async fn download_mods(mods: Vec<u64>) -> Result<(), String> {
    let config = read_config_internal()?;
    let parallel = config
        .steamcmd_config
        .as_ref()
        .map(|settings| settings.parallel)
        .unwrap_or(1);
    info!(
        mod_count = mods.len(),
        mod_ids = ?mods,
        steamcmd_home = %config.steamcmd_home,
        parallel,
        game_id = BAROTRAUMA_GAME_ID,
        "download_mods: command invoked"
    );

    let cancel_token = {
        let mut token = DOWNLOAD_CANCEL.write().await;
        *token = tokio_util::sync::CancellationToken::new();
        token.clone()
    };
    let steamcmd = steamcmd_for(&config);
    steamcmd.executable_path()?;
    if !config.steamcmd_home.trim().is_empty() {
        fs::create_dir_all(config.steamcmd_home.trim()).map_err(|e| {
            format!(
                "Failed to create SteamCMD directory {}: {e}",
                config.steamcmd_home
            )
        })?;
    }
    let expected_mods = mods.clone();
    let result = steamcmd
        .download_mod_par(BAROTRAUMA_GAME_ID, mods, parallel as usize, cancel_token)
        .await;
    match &result {
        Ok(()) => {
            let missing = missing_downloads(&steamcmd_for(&config), &expected_mods);
            if !missing.is_empty() {
                let message = format!(
                    "SteamCMD exited successfully, but these Workshop items were not downloaded: {missing:?}. \
                     They may be private, hidden, removed, or not accessible with anonymous login."
                );
                info!(error = %message, "download_mods: incomplete");
                return Err(message);
            }
            info!("download_mods: completed successfully");
        }
        Err(error) => info!(error = %error, "download_mods: failed"),
    }
    result
}

#[tauri::command]
pub async fn cancel_download() {
    debug!("cancel_download: command invoked");
    DOWNLOAD_CANCEL.read().await.cancel();
}

#[tauri::command]
pub async fn is_barotrauma_mod(item_id: u64) -> Result<bool, String> {
    STEAM_WORKSHOP_CLIENT
        .read()
        .await
        .get_item(item_id)
        .map_err(|e| format!("{e}, failed to retrieve mod metadata."))
        .await
        .map(|item: WorkshopItem| item.consumer_app_id == BAROTRAUMA_GAME_ID)
}

#[tauri::command]
pub async fn get_workshop_items(item_ids: Vec<u64>) -> Result<Vec<WorkshopItem>, String> {
    let config = read_config_internal()?;
    STEAM_WORKSHOP_CLIENT
        .read()
        .await
        .get_items_batched(item_ids, config.metadata_retrieve_batchsize as usize)
        .map_err(|e| format!("{e}, failed to retrieve workshop items."))
        .await
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkStatus {
    pub steam_api: bool,
    pub steamcmd_available: bool,
    pub steamcmd_executable: Option<String>,
    pub client_configured: bool,
    pub server_count: usize,
}

#[tauri::command]
pub async fn check_network_status() -> NetworkStatus {
    let steam_api_ok = STEAM_WORKSHOP_CLIENT
        .read()
        .await
        .get_items_batched(vec![BAROTRAUMA_GAME_ID], 1)
        .await
        .is_ok();
    let config = read_config_internal().ok();
    let steamcmd = config.as_ref().map(steamcmd_for).unwrap_or_default();
    let executable = steamcmd.executable_path().ok();
    NetworkStatus {
        steam_api: steam_api_ok,
        steamcmd_available: executable.is_some(),
        steamcmd_executable: executable.map(|path| path.display().to_string()),
        client_configured: config
            .as_ref()
            .map(|config| !config.game_home.trim().is_empty())
            .unwrap_or(false),
        server_count: config.map(|config| config.servers.len()).unwrap_or(0),
    }
}

const POPULAR_MOD_IDS: &[u64] = &[2942414988, 2942414988];

#[tauri::command]
pub async fn get_popular_mods() -> Result<Vec<WorkshopItem>, String> {
    let config = read_config_internal()?;
    STEAM_WORKSHOP_CLIENT
        .read()
        .await
        .get_items_batched(
            POPULAR_MOD_IDS.to_vec(),
            config.metadata_retrieve_batchsize as usize,
        )
        .map_err(|e| format!("{e}, failed to fetch popular mods."))
        .await
}

#[tauri::command]
pub async fn get_background_image() -> Result<Option<String>, String> {
    let config = read_config_internal()?;
    if let Some(ui_config) = config.ui_config
        && let Some(raw_path) = ui_config.background_image
        && let Ok(path) = PathBuf::from_str(raw_path.as_str())
        && path.exists()
    {
        process_background(BackgroundConfig {
            image_path: Some(raw_path),
            blur_radius: ui_config.background_blur,
            opacity: ui_config.background_opacity as f64,
        })
        .map_err(|e| format!("{e}, failed to process background image."))
    } else {
        Ok(None)
    }
}

#[tauri::command]
pub fn get_build_info() -> BuildInfo {
    BuildInfo {
        version: crate::rust_built_info::PKG_VERSION.to_string(),
        commit: crate::rust_built_info::GIT_COMMIT_HASH.expect("Can get the commit hash")[..7]
            .into(),
        date: crate::rust_built_info::BUILT_TIME_UTC[5..16].into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed(name: &str, folder: &str) -> BarotraumaMod {
        BarotraumaMod {
            name: name.to_string(),
            home_dir: Some(format!("/server/LocalMods/{folder}")),
            ..Default::default()
        }
    }

    #[test]
    fn profile_resolution_preserves_order_and_reports_missing_mods() {
        let mods = vec![
            installed("A", "111"),
            installed("B", "222"),
            installed("C", "333"),
        ];
        let profile = ModList {
            profile_name: "P".to_string(),
            base_package: "Vanilla".to_string(),
            mods: vec!["C".to_string(), "Missing".to_string(), "A".to_string()],
        };
        let (applied, missing) = resolve_profile_folders(&profile, &mods);
        assert_eq!(applied, vec!["333".to_string(), "111".to_string()]);
        assert_eq!(missing, vec!["Missing".to_string()]);
    }

    #[test]
    fn detects_workshop_items_missing_after_a_successful_script() {
        let dir = tempfile::TempDir::new().unwrap();
        let steamcmd = SteamCMD::new(dir.path().to_path_buf());
        let item = steamcmd.workshop_item_dir(BAROTRAUMA_GAME_ID, 1).unwrap();
        fs::create_dir_all(&item).unwrap();
        fs::write(
            item.join(constants::MOD_FILELIST_FILE),
            b"<contentpackage/>",
        )
        .unwrap();

        assert!(missing_downloads(&steamcmd, &[1]).is_empty());
        assert_eq!(missing_downloads(&steamcmd, &[1, 2]), vec![2]);
    }

    #[test]
    fn profile_resolution_keeps_the_first_duplicate_name() {
        let mods = vec![installed("Same", "111"), installed("Same", "222")];
        let profile = ModList {
            profile_name: "P".to_string(),
            base_package: "Vanilla".to_string(),
            mods: vec!["Same".to_string()],
        };
        let (applied, missing) = resolve_profile_folders(&profile, &mods);
        assert_eq!(applied, vec!["111".to_string()]);
        assert!(missing.is_empty());
    }
}
