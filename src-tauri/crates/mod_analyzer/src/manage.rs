use crate::config_analyzer::BaroConfig;
use crate::retrieve::retrieve_mod_metadata;
use crate::{BarotraumaMod, ModList};
use rayon::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};
use steam_api::SteamWorkShopClient;

/// Manages the mods of one target (the client or a dedicated server).
///
/// Paths are supplied explicitly instead of being derived from a single
/// `game_home`, because a dedicated server keeps `config_player.xml`,
/// `LocalMods` and user data in different directories.
#[derive(Default, Debug)]
pub struct BarotraumaModManager {
    mod_dir: PathBuf,
    mod_list_dir: PathBuf,
    player_config_file: PathBuf,
    mods: Vec<BarotraumaMod>,
}

impl BarotraumaModManager {
    pub fn new(mod_dir: PathBuf, mod_list_dir: PathBuf, player_config_file: PathBuf) -> Self {
        let mut manager = Self {
            mod_dir,
            mod_list_dir,
            player_config_file,
            mods: Vec::new(),
        };
        let _ = manager.refresh_mods();
        manager
    }

    pub fn from_game_dir(game_dir: PathBuf) -> Self {
        Self::new(
            game_dir.join(constants::BarotraumaHome::MOD_DIR),
            game_dir.join(constants::BarotraumaHome::MOD_LIST_DIR),
            game_dir.join(constants::BarotraumaHome::PLAYER_CONFIG),
        )
    }

    pub fn set_layout(
        &mut self,
        mod_dir: PathBuf,
        mod_list_dir: PathBuf,
        player_config_file: PathBuf,
    ) -> &mut Self {
        self.mod_dir = mod_dir;
        self.mod_list_dir = mod_list_dir;
        self.player_config_file = player_config_file;
        self
    }

    fn discover_mods(mod_dir: &Path) -> Vec<BarotraumaMod> {
        let entries = match fs::read_dir(mod_dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
            Err(error) => {
                logger::warn!(
                    path = %mod_dir.display(),
                    error = %error,
                    "Failed to read mod directory"
                );
                return Vec::new();
            }
        };
        let mut mods: Vec<BarotraumaMod> = entries
            .par_bridge()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.join(constants::MOD_FILELIST_FILE).is_file())
            .filter_map(|path| BarotraumaMod::from_mod_dir(path).ok())
            .collect();
        mods.sort_by(|a, b| {
            a.steam_workshop_id
                .cmp(&b.steam_workshop_id)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.home_dir.cmp(&b.home_dir))
        });
        mods
    }

    pub fn mod_dir(&self) -> &Path {
        &self.mod_dir
    }

    pub fn mod_list_dir(&self) -> &Path {
        &self.mod_list_dir
    }

    pub fn player_config_file(&self) -> &Path {
        &self.player_config_file
    }

    pub fn refresh_mods(&mut self) -> Result<&mut Self, String> {
        self.mods = Self::discover_mods(&self.mod_dir);
        Ok(self)
    }

    pub fn get_mods(&self) -> &Vec<BarotraumaMod> {
        &self.mods
    }

    pub fn find_mod(&self, mod_id: u64) -> Option<&BarotraumaMod> {
        self.mods
            .iter()
            .rfind(|mod_obj| mod_obj.steam_workshop_id == mod_id)
    }

    pub fn find_mod_by_folder(&self, folder: &str) -> Option<&BarotraumaMod> {
        self.mods.iter().find(|mod_obj| {
            mod_obj
                .home_dir
                .as_deref()
                .and_then(|home| Path::new(home).file_name())
                .and_then(|name| name.to_str())
                == Some(folder)
        })
    }

    pub fn get_mod_occupation(&self, mod_id: u64) -> Result<u64, String> {
        self.find_mod(mod_id)
            .ok_or_else(|| "Mod not found".to_string())?
            .mod_occupation()
    }

    pub fn get_mod_hash(&self, mod_id: u64) -> Result<String, String> {
        self.find_mod(mod_id)
            .ok_or_else(|| "Mod not found".to_string())?
            .mod_hash()
    }

    pub fn enabled_config(&self) -> Result<BaroConfig, String> {
        BaroConfig::from_file(&self.player_config_file).map_err(|e| {
            format!(
                "{e}, failed to parse player config {}.",
                self.player_config_file.display()
            )
        })
    }

    pub fn enabled_folders(&self) -> Result<Vec<String>, String> {
        Ok(self.enabled_config()?.enabled_folders())
    }

    pub fn enabled_mods(&self) -> Result<Vec<BarotraumaMod>, String> {
        let folders = self.enabled_folders()?;
        Ok(folders
            .into_iter()
            .filter_map(|folder| {
                let path = self.mod_dir.join(folder).join(constants::MOD_FILELIST_FILE);
                BarotraumaMod::from_path(path).ok()
            })
            .collect())
    }

    pub async fn retrieve_metadata(
        &mut self,
        client: &SteamWorkShopClient,
        batch_size: usize,
    ) -> Result<&mut Self, String> {
        let mods = self.mods.clone();
        self.mods = retrieve_mod_metadata(mods, batch_size, client)
            .await
            .map_err(|e| format!("{e}, failed to retrieve mod metadata."))?;
        Ok(self)
    }

    pub fn discover_mod_lists(&self) -> Result<Vec<ModList>, String> {
        let entries = match fs::read_dir(&self.mod_list_dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(format!(
                    "Failed to read ModLists directory {}: {error}",
                    self.mod_list_dir.display()
                ));
            }
        };
        let mut lists: Vec<ModList> = entries
            .flatten()
            .filter(|entry| entry.file_type().map(|t| t.is_file()).unwrap_or(false))
            .filter(|entry| {
                entry
                    .path()
                    .extension()
                    .and_then(|extension| extension.to_str())
                    == Some("xml")
            })
            .filter_map(|entry| ModList::from_xml_path(entry.path()).ok())
            .collect();
        lists.sort_by(|a, b| a.profile_name.cmp(&b.profile_name));
        Ok(lists)
    }

    pub fn save_mod_list(&self, mod_list: &ModList) -> Result<(), String> {
        ModList::validate_profile_name(&mod_list.profile_name)?;
        fs::create_dir_all(&self.mod_list_dir).map_err(|e| {
            format!(
                "{e}, failed to create ModLists directory {}.",
                self.mod_list_dir.display()
            )
        })?;
        let path = self
            .mod_list_dir
            .join(format!("{}.xml", mod_list.profile_name));
        mod_list
            .save_to_file(&path)
            .map_err(|e| format!("{e}, failed to save mod list."))
    }

    pub fn mod_list_path(&self, profile_name: &str) -> Result<PathBuf, String> {
        ModList::validate_profile_name(profile_name)?;
        Ok(self.mod_list_dir.join(format!("{profile_name}.xml")))
    }

    pub fn delete_mod_list(&self, profile_name: &str) -> Result<(), String> {
        let path = self.mod_list_path(profile_name)?;
        if !path.exists() {
            return Err(format!("Profile '{}' not found.", profile_name));
        }
        fs::remove_file(&path).map_err(|e| format!("{e}, failed to delete mod list."))
    }
}
