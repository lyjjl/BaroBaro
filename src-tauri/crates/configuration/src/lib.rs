mod config;
pub use config::*;
use figment::providers::{Format, Toml};
use figment::value::{Dict, Map};
use figment::{Error, Figment, Profile, Provider};
use logger::info;
use std::path::Path;
use toml::to_string_pretty;

impl Config {
    pub fn default_settings() -> Self {
        Self {
            loglevel: Level::Info as i32,
            game_home: "".to_string(),
            steamcmd_home: "".to_string(),
            metadata_retrieve_batchsize: 10,
            install_strategy: InstallStrategy::Copy as i32,
            steamcmd_config: Some(SteamCmdConfig {
                username: None,
                password: None,
                executable: None,
                parallel: 3,
            }),
            ui_config: Some(UiConfig {
                theme: Theme::Light as i32,
                language: Language::En as i32,
                background_image: None,
                background_opacity: 0.8,
                background_blur: 5,
                foreground_opacity: 0.9,
            }),
            active_profile: None,
            servers: Vec::new(),
            active_server: None,
        }
    }

    /// Normalizes values produced by older versions of the application.
    ///
    /// Older configs only knew `game_home`; it keeps its meaning as the client
    /// data directory (the mod source), so no settings are lost. Server
    /// entries are validated so a hand-edited or partially written config
    /// cannot produce duplicate ids.
    pub fn migrate(&mut self) {
        // Credentials were never consumed by the download path, which always
        // logs in anonymously. Remove any legacy plaintext values.
        if let Some(settings) = self.steamcmd_config.as_mut() {
            settings.username = None;
            settings.password = None;
        }
        self.game_home = trim_trailing_separators(&self.game_home);
        self.steamcmd_home = trim_trailing_separators(&self.steamcmd_home);
        let mut seen = std::collections::HashSet::new();
        for server in &mut self.servers {
            server.name = server.name.trim().to_string();
            server.install_dir = trim_trailing_separators(&server.install_dir);
            if let Some(data_dir) = server.data_dir.as_mut() {
                *data_dir = trim_trailing_separators(data_dir);
            }
            if server.id.is_empty() || !seen.insert(server.id.clone()) {
                server.id = format!(
                    "srv-{}-{}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|duration| duration.as_millis())
                        .unwrap_or(0),
                    seen.len()
                );
                seen.insert(server.id.clone());
            }
        }
    }

    pub fn from_file<P: AsRef<Path>>(path: P) -> Result<Self, Box<dyn std::error::Error>> {
        info!("Loading config from {:?}", path.as_ref());
        Figment::new()
            .join(Toml::file(path))
            .join(Self::default_settings())
            .extract()
            .map_err(|e| e.into())
    }

    pub fn to_file<P: AsRef<Path>>(&self, path: P) -> Result<(), Box<dyn std::error::Error>> {
        let s = to_string_pretty(self)?;
        std::fs::write(path, s)?;
        Ok(())
    }
}

fn trim_trailing_separators(value: &str) -> String {
    if value.is_empty() || std::path::Path::new(value).parent().is_none() {
        return value.to_string();
    }
    value.trim_end_matches(['/', '\\']).to_string()
}

impl Provider for Config {
    fn metadata(&self) -> figment::Metadata {
        figment::Metadata::named("Barotrauma Mod Manager Config")
    }

    fn data(&self) -> Result<Map<Profile, Dict>, Error> {
        figment::providers::Serialized::defaults(Config::default_settings()).data()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn loads_a_legacy_game_home_config_without_losing_settings() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("BaroBaro.toml");
        let mut file = std::fs::File::create(&path).unwrap();
        // A config written before dedicated server support existed.
        writeln!(
            file,
            r#"
loglevel = 3
gameHome = "/games/barotrauma"
steamcmdHome = "/opt/steamcmd/"
metadataRetrieveBatchsize = 7
installStrategy = 1
activeProfile = "Legacy"
[steamcmdConfig]
parallel = 2
[uiConfig]
theme = 0
language = 1
backgroundOpacity = 0.8
backgroundBlur = 5
foregroundOpacity = 0.9
"#
        )
        .unwrap();
        drop(file);

        let config = Config::from_file(&path).unwrap();
        assert_eq!(config.game_home, "/games/barotrauma");
        assert_eq!(config.metadata_retrieve_batchsize, 7);
        // Numeric 1 was the old "Link" strategy and is now Softlink.
        assert_eq!(config.install_strategy, InstallStrategy::Softlink as i32);
        assert_eq!(config.active_profile.as_deref(), Some("Legacy"));
        assert!(config.servers.is_empty());
        assert!(config.active_server.is_none());
        assert_eq!(config.steamcmd_config.as_ref().unwrap().executable, None);
    }

    #[test]
    fn server_instances_roundtrip_through_toml() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("BaroBaro.toml");
        let mut config = Config::default_settings();
        config.game_home = "/games/client".to_string();
        config.active_server = Some("srv-1".to_string());
        config.servers.push(ServerInstance {
            id: "srv-1".to_string(),
            name: "Test server".to_string(),
            install_dir: "/games/server".to_string(),
            data_dir: Some("/games/server-data".to_string()),
            install_strategy: InstallStrategy::Hardlink as i32,
            active_profile: Some("P".to_string()),
        });
        config.to_file(&path).unwrap();

        let loaded = Config::from_file(&path).unwrap();
        assert_eq!(loaded.game_home, "/games/client");
        assert_eq!(loaded.active_server.as_deref(), Some("srv-1"));
        assert_eq!(loaded.servers.len(), 1);
        assert_eq!(loaded.servers[0].name, "Test server");
        assert_eq!(
            loaded.servers[0].install_strategy,
            InstallStrategy::Hardlink as i32
        );
        assert_eq!(loaded.servers[0].active_profile.as_deref(), Some("P"));
    }

    #[test]
    fn migration_keeps_root_paths_and_generates_unique_server_ids() {
        let mut config = Config::default_settings();
        config.game_home = "/".to_string();
        config.steamcmd_home = "/opt/steamcmd/".to_string();
        let settings = config.steamcmd_config.as_mut().unwrap();
        settings.username = Some("user".to_string());
        settings.password = Some("secret".to_string());
        config.servers = vec![
            ServerInstance {
                id: String::new(),
                name: " one ".to_string(),
                install_dir: "/srv/baro/".to_string(),
                data_dir: Some("/srv/baro/data/".to_string()),
                install_strategy: 0,
                active_profile: None,
            },
            ServerInstance {
                id: String::new(),
                name: "two".to_string(),
                install_dir: "/srv/baro2/".to_string(),
                data_dir: None,
                install_strategy: 0,
                active_profile: None,
            },
        ];
        config.migrate();
        assert_eq!(config.game_home, "/");
        assert_eq!(config.steamcmd_home, "/opt/steamcmd");
        assert!(config.steamcmd_config.as_ref().unwrap().username.is_none());
        assert!(config.steamcmd_config.as_ref().unwrap().password.is_none());
        assert_eq!(config.servers[0].name, "one");
        assert_eq!(config.servers[0].install_dir, "/srv/baro");
        assert_eq!(
            config.servers[0].data_dir.as_deref(),
            Some("/srv/baro/data")
        );
        assert!(!config.servers[0].id.is_empty());
        assert!(!config.servers[1].id.is_empty());
        assert_ne!(config.servers[0].id, config.servers[1].id);
    }
}
