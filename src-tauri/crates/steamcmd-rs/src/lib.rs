use std::io::Write;
use std::path::PathBuf;
use tempfile::NamedTempFile;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info};

const STEAMCMD_NAME: &str = "steamcmd.exe";

#[derive(Debug, Default)]
pub struct SteamCMD {
    home_dir: Option<PathBuf>,
}

impl SteamCMD {
    const WORKSHOP_DIR_BASE: &'static str = r"steamapps\workshop\content";

    pub fn new(home_dir: PathBuf) -> SteamCMD {
        debug!(home_dir = %home_dir.display(), "SteamCMD::new");
        SteamCMD {
            home_dir: Some(home_dir),
        }
    }

    pub fn workshop_item_dir(&self, app_id: u64, mod_id: u64) -> Result<PathBuf, String> {
        let base = self
            .home_dir
            .as_ref()
            .ok_or("SteamCMD home directory not set")?;
        let dir = base
            .join(Self::WORKSHOP_DIR_BASE)
            .join(app_id.to_string())
            .join(mod_id.to_string());
        debug!(app_id, mod_id, dir = %dir.display(), "workshop_item_dir resolved");
        Ok(dir)
    }

    pub fn set_steamcmd_home(&mut self, path: PathBuf) -> &mut Self {
        debug!(path = %path.display(), "set_steamcmd_home");
        self.home_dir = Some(path);
        self
    }

    fn steamcmd_full_path(&self) -> Result<PathBuf, String> {
        let base = self
            .home_dir
            .as_ref()
            .ok_or("SteamCMD home directory not set")?;
        let path = base.join(STEAMCMD_NAME);
        debug!(path = %path.display(), exists = path.exists(), "steamcmd_full_path resolved");
        Ok(path)
    }

    pub async fn run_script_from_path(&self, script: &PathBuf) -> Result<(), String> {
        let steamcmd_path = self.steamcmd_full_path()?;
        debug!(script_path = %script.display(), steamcmd = %steamcmd_path.display(), "run_script_from_path: spawning steamcmd");

        let output = tokio::process::Command::new(&steamcmd_path)
            .arg("+runscript")
            .arg(script)
            .kill_on_drop(true)
            .output()
            .await
            .map_err(|e| {
                debug!(error = %e, "run_script_from_path: failed to spawn steamcmd process");
                format!("Failed to run steamcmd: {}", e)
            })?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        debug!(
            exit_code = output.status.code(),
            stdout_len = stdout.len(),
            stderr_len = stderr.len(),
            "run_script_from_path: process exited"
        );

        // SteamCMD puts most diagnostic output (login, download progress/errors) in stdout
        if !stdout.is_empty() {
            debug!(stdout = %stdout, "run_script_from_path: stdout output");
        }
        if !stderr.is_empty() {
            debug!(stderr = %stderr, "run_script_from_path: stderr output");
        }

        if output.status.success() {
            debug!("run_script_from_path: success");
            Ok(())
        } else {
            let msg = format!(
                "SteamCMD failed (exit {:?}): stdout=[{}] stderr=[{}]",
                output.status.code(),
                stdout,
                stderr
            );
            debug!(error = %msg, "run_script_from_path: failure");
            Err(msg)
        }
    }

    pub async fn run_script(&self, script: &str) -> Result<(), String> {
        debug!(script_len = script.len(), "run_script: creating temp file");
        let mut file =
            NamedTempFile::new().map_err(|e| {
                debug!(error = %e, "run_script: failed to create temp file");
                format!("Failed to create temp file: {}", e)
            })?;
        file.write_all(script.as_bytes())
            .map_err(|e| {
                debug!(error = %e, "run_script: failed to write script");
                format!("Failed to write script: {}", e)
            })?;
        debug!(temp_path = %file.path().display(), "run_script: temp file written, invoking run_script_from_path");
        self.run_script_from_path(&file.path().to_path_buf()).await
    }

    fn download_item(game_id: u64, mod_id: u64) -> String {
        let cmd = format!("workshop_download_item {} {}", game_id, mod_id);
        debug!(game_id, mod_id, cmd = %cmd, "download_item: built command");
        cmd
    }

    fn login(username: Option<&str>, password: Option<&str>) -> String {
        let mut s = String::from("+login anonymous");
        if let Some(u) = username {
            s = format!("+login {} {}", u, password.unwrap_or(""));
            debug!(username = %u, has_password = password.is_some(), "login: using credentials");
        } else {
            debug!("login: using anonymous login");
        }
        s
    }

    pub async fn download_mod(&self, game_id: u64, mod_ids: Vec<u64>) -> Result<(), String> {
        debug!(game_id, mod_ids = ?mod_ids, mod_count = mod_ids.len(), "download_mod: starting single-stream download");
        let script = {
            let mut script = String::new();
            script += &SteamCMD::login(None, None);
            script += "\n";
            script += &mod_ids
                .iter()
                .map(|mod_id| SteamCMD::download_item(game_id, *mod_id))
                .collect::<Vec<String>>()
                .join("\n");
            script += "\n";
            script += "quit";
            script
        };
        debug!(script_lines = script.lines().count(), "download_mod: script built, running");
        self.run_script(&script).await
    }

    pub async fn download_mod_par(
        &self,
        game_id: u64,
        mod_ids: Vec<u64>,
        n: usize,
        cancel_token: CancellationToken,
    ) -> Result<(), String> {
        let original_n = n;
        let n = n.min(mod_ids.len()).max(1);
        let chunk_size = (mod_ids.len() + n - 1) / n;
        info!(
            game_id,
            mod_count = mod_ids.len(),
            requested_parallelism = original_n,
            effective_parallelism = n,
            chunk_size,
            "download_mod_par: starting parallel download"
        );

        let scripts: Vec<(Vec<u64>, String)> = mod_ids
            .chunks(chunk_size)
            .enumerate()
            .map(|(chunk_idx, chunk)| {
                let mut script = String::new();
                script += &SteamCMD::login(None, None);
                script += "\n";
                script += &chunk
                    .iter()
                    .map(|mod_id| SteamCMD::download_item(game_id, *mod_id))
                    .collect::<Vec<String>>()
                    .join("\n");
                script += "\n";
                script += "quit";
                debug!(
                    chunk_idx,
                    mod_ids = ?chunk,
                    script_lines = script.lines().count(),
                    "download_mod_par: built script for chunk"
                );
                (chunk.to_vec(), script)
            })
            .collect();

        // Spawn each chunk as an independent tokio task.
        // Each task races run_script against the shared cancel_token.
        // `kill_on_drop(true)` in run_script_from_path ensures the steamcmd child
        // process is killed when the run_script future is dropped on cancel.
        let handles: Vec<tokio::task::JoinHandle<(Vec<u64>, Result<(), String>)>> = scripts
            .into_iter()
            .map(|(chunk_mod_ids, script)| {
                debug!(mod_ids = ?chunk_mod_ids, "download_mod_par: spawning task for chunk");
                let home = self.home_dir.clone()
                    .expect("steamcmd_home must be set before download_mod_par");
                let cancel = cancel_token.clone();
                tokio::spawn(async move {
                    let cmd = SteamCMD {
                        home_dir: Some(home),
                    };
                    let result = tokio::select! {
                        r = cmd.run_script(&script) => r,
                        _ = cancel.cancelled() => {
                            debug!(mod_ids = ?chunk_mod_ids, "download_mod_par: chunk cancelled");
                            // run_script_from_path has kill_on_drop(true),
                            // so dropping its future here kills the child process.
                            Err("Download cancelled by user".into())
                        }
                    };
                    (chunk_mod_ids, result)
                })
            })
            .collect();

        let count = handles.len();
        debug!(count, "download_mod_par: all tasks spawned, awaiting completion");

        let results = futures::future::join_all(handles).await;

        // Log per-chunk results
        let mut all_ok = true;
        for (i, result) in results.iter().enumerate() {
            match result {
                Ok((mods, Ok(()))) => {
                    debug!(chunk_idx = i, mod_ids = ?mods, "download_mod_par: chunk succeeded");
                }
                Ok((mods, Err(e))) => {
                    info!(chunk_idx = i, mod_ids = ?mods, error = %e, "download_mod_par: chunk FAILED");
                    all_ok = false;
                }
                Err(e) => {
                    info!(chunk_idx = i, error = %e, "download_mod_par: task panicked");
                    all_ok = false;
                }
            }
        }

        if all_ok {
            info!("download_mod_par: all chunks succeeded");
            Ok(())
        } else {
            let failed_mods: Vec<u64> = results
                .iter()
                .filter(|r| matches!(r, Err(_) | Ok((_, Err(_)))))
                .flat_map(|r| match r {
                    Ok((mods, _)) => mods.clone(),
                    _ => vec![],
                })
                .collect();
            let err_msg = format!(
                "Failed to download some mods. Failed mod IDs: {:?}",
                failed_mods
            );
            info!(error = %err_msg, "download_mod_par: overall failure");
            Err(err_msg)
        }
    }
}
