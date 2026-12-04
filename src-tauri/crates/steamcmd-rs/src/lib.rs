use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Output;
use tempfile::NamedTempFile;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info};

#[cfg(windows)]
const EXECUTABLE_NAMES: &[&str] = &["steamcmd.exe", "steamcmd", "steamcmd.sh"];
#[cfg(not(windows))]
const EXECUTABLE_NAMES: &[&str] = &["steamcmd.sh", "steamcmd", "steamcmd.exe"];

#[derive(Debug, Default)]
pub struct SteamCMD {
    home_dir: Option<PathBuf>,
    executable: Option<PathBuf>,
}

impl SteamCMD {
    pub fn new(home_dir: PathBuf) -> SteamCMD {
        debug!(home_dir = %home_dir.display(), "SteamCMD::new");
        SteamCMD {
            home_dir: Some(home_dir),
            executable: None,
        }
    }

    pub fn with_executable(mut self, executable: Option<PathBuf>) -> Self {
        self.executable = executable.filter(|path| !path.as_os_str().is_empty());
        self
    }

    pub fn set_steamcmd_home(&mut self, path: PathBuf) -> &mut Self {
        debug!(path = %path.display(), "set_steamcmd_home");
        self.home_dir = Some(path);
        self
    }

    pub fn set_executable(&mut self, executable: Option<PathBuf>) -> &mut Self {
        debug!(executable = ?executable, "set_executable");
        self.executable = executable.filter(|path| !path.as_os_str().is_empty());
        self
    }

    /// Resolves the SteamCMD executable.
    ///
    /// Order:
    /// 1. an explicitly configured executable (file or directory),
    /// 2. `steamcmd` / `steamcmd.sh` / `steamcmd.exe` inside `home_dir`,
    /// 3. the same names on `PATH`.
    pub fn executable_path(&self) -> Result<PathBuf, String> {
        let mut searched = Vec::new();

        if let Some(configured) = self.executable.as_deref() {
            for candidate in executable_candidates(configured) {
                searched.push(candidate.clone());
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
            return Err(format!(
                "The configured SteamCMD executable was not found. Tried: {}",
                join_paths(&searched)
            ));
        }

        if let Some(home) = self.home_dir.as_deref() {
            if home.is_file() {
                return Ok(home.to_path_buf());
            }
            let mut candidates = Vec::new();
            for name in EXECUTABLE_NAMES {
                candidates.push(home.join(name));
            }
            candidates.push(home.join("linux32").join("steamcmd"));
            for candidate in candidates {
                searched.push(candidate.clone());
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
        }

        if let Some(found) = find_on_path() {
            return Ok(found);
        }

        Err(format!(
            "SteamCMD was not found. Set the SteamCMD directory or an explicit executable path in settings. Tried: {}",
            join_paths(&searched)
        ))
    }

    pub fn is_available(&self) -> bool {
        self.executable_path().is_ok()
    }

    fn workshop_base(&self) -> Result<PathBuf, String> {
        if let Some(home) = self.home_dir.as_deref() {
            if home.is_file() {
                return home
                    .parent()
                    .map(Path::to_path_buf)
                    .ok_or_else(|| format!("Invalid SteamCMD path: {}", home.display()));
            }
            return Ok(home.to_path_buf());
        }
        if self.executable.is_some() {
            let resolved = self.executable_path()?;
            return resolved
                .parent()
                .map(Path::to_path_buf)
                .ok_or_else(|| format!("Invalid SteamCMD path: {}", resolved.display()));
        }
        Err("SteamCMD home directory not set".to_string())
    }

    /// Directory SteamCMD uses for this app's workshop content.
    pub fn workshop_content_dir(&self, app_id: u64) -> Result<PathBuf, String> {
        Ok(self
            .workshop_base()?
            .join("steamapps")
            .join("workshop")
            .join("content")
            .join(app_id.to_string()))
    }

    pub fn workshop_item_dir(&self, app_id: u64, mod_id: u64) -> Result<PathBuf, String> {
        let dir = self.workshop_content_dir(app_id)?.join(mod_id.to_string());
        debug!(app_id, mod_id, dir = %dir.display(), "workshop_item_dir resolved");
        Ok(dir)
    }

    fn working_dir(&self) -> Option<PathBuf> {
        if let Some(home) = self.home_dir.as_deref() {
            if home.is_dir() {
                return Some(home.to_path_buf());
            }
            return home.parent().map(Path::to_path_buf);
        }
        self.executable
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
    }

    fn command_for(&self, executable: &Path) -> Command {
        let mut command = Command::new(executable);
        command.kill_on_drop(true);
        if let Some(working_dir) = self.working_dir() {
            command.current_dir(working_dir);
        }
        command
    }

    async fn spawn_script(&self, script: &Path) -> Result<Output, String> {
        let executable = self.executable_path()?;
        debug!(
            script_path = %script.display(),
            steamcmd = %executable.display(),
            "run_script_from_path: spawning steamcmd"
        );

        let mut command = self.command_for(&executable);
        command.arg("+runscript").arg(script);
        let output = match command.output().await {
            Ok(output) => output,
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                // A `steamcmd.sh` without the executable bit is common when an
                // archive is unpacked by a tool that drops permissions. Invoke
                // it through `sh`, still with separate arguments and no shell
                // command concatenation.
                #[cfg(unix)]
                {
                    let mut fallback = self.command_for(Path::new("sh"));
                    fallback.arg(&executable).arg("+runscript").arg(script);
                    fallback.output().await.map_err(|fallback_error| {
                        format!(
                            "Failed to run SteamCMD script {} (permission denied and sh fallback failed: {fallback_error})",
                            executable.display()
                        )
                    })?
                }
                #[cfg(not(unix))]
                {
                    return Err(format!(
                        "Failed to run SteamCMD {}: {error}. Make sure the executable has execute permission.",
                        executable.display()
                    ));
                }
            }
            Err(error) => {
                debug!(error = %error, "run_script_from_path: failed to spawn steamcmd process");
                return Err(format!("Failed to run steamcmd: {error}"));
            }
        };

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        debug!(
            exit_code = output.status.code(),
            stdout_len = stdout.len(),
            stderr_len = stderr.len(),
            "run_script_from_path: process exited"
        );

        if !stdout.is_empty() {
            debug!(stdout = %stdout, "run_script_from_path: stdout output");
        }
        if !stderr.is_empty() {
            debug!(stderr = %stderr, "run_script_from_path: stderr output");
        }

        // SteamCMD can exit 0 while a workshop item failed (private, hidden,
        // removed, or not accessible to anonymous login).
        let download_error = stdout.contains("ERROR! Download item")
            || stdout.contains("ERROR! Failed to download")
            || stderr.contains("ERROR! Download item")
            || stderr.contains("ERROR! Failed to download");
        if output.status.success() && !download_error {
            Ok(output)
        } else {
            Err(format!(
                "SteamCMD failed (exit {:?}): stdout=[{}] stderr=[{}]",
                output.status.code(),
                stdout,
                stderr
            ))
        }
    }

    pub async fn run_script_from_path(&self, script: &Path) -> Result<(), String> {
        self.spawn_script(script).await.map(|_| ())
    }

    pub async fn run_script(&self, script: &str) -> Result<(), String> {
        let mut file = NamedTempFile::new().map_err(|e| {
            debug!(error = %e, "run_script: failed to create temp file");
            format!("Failed to create temp file: {e}")
        })?;
        file.write_all(script.as_bytes())
            .map_err(|e| format!("Failed to write script: {e}"))?;
        file.flush()
            .map_err(|e| format!("Failed to flush script: {e}"))?;
        self.run_script_from_path(file.path()).await
    }

    fn download_item(game_id: u64, mod_id: u64) -> String {
        format!("workshop_download_item {game_id} {mod_id}")
    }

    fn login() -> &'static str {
        "+login anonymous"
    }

    fn build_script(game_id: u64, mod_ids: &[u64]) -> String {
        let mut script = String::new();
        script.push_str(SteamCMD::login());
        script.push('\n');
        for mod_id in mod_ids {
            script.push_str(&SteamCMD::download_item(game_id, *mod_id));
            script.push('\n');
        }
        script.push_str("quit");
        script
    }

    pub async fn download_mod(&self, game_id: u64, mod_ids: Vec<u64>) -> Result<(), String> {
        if mod_ids.is_empty() {
            return Ok(());
        }
        debug!(
            game_id,
            mod_ids = ?mod_ids,
            mod_count = mod_ids.len(),
            "download_mod: starting single-stream download"
        );
        let script = SteamCMD::build_script(game_id, &mod_ids);
        self.run_script(&script).await
    }

    pub async fn download_mod_par(
        &self,
        game_id: u64,
        mod_ids: Vec<u64>,
        n: usize,
        cancel_token: CancellationToken,
    ) -> Result<(), String> {
        if mod_ids.is_empty() {
            return Ok(());
        }
        let requested_parallelism = n;
        let effective_parallelism = n.min(mod_ids.len()).max(1);
        let chunk_size = mod_ids.len().div_ceil(effective_parallelism);
        info!(
            game_id,
            mod_count = mod_ids.len(),
            requested_parallelism,
            effective_parallelism,
            chunk_size,
            "download_mod_par: starting parallel download"
        );

        let scripts: Vec<(Vec<u64>, String)> = mod_ids
            .chunks(chunk_size)
            .enumerate()
            .map(|(chunk_index, chunk)| {
                debug!(
                    chunk_index,
                    mod_ids = ?chunk,
                    "download_mod_par: built script for chunk"
                );
                (chunk.to_vec(), SteamCMD::build_script(game_id, chunk))
            })
            .collect();

        let handles: Vec<tokio::task::JoinHandle<(Vec<u64>, Result<(), String>)>> = scripts
            .into_iter()
            .map(|(chunk_mod_ids, script)| {
                let home = self.home_dir.clone();
                let executable = self.executable.clone();
                let cancel = cancel_token.clone();
                tokio::spawn(async move {
                    let command = SteamCMD {
                        home_dir: home,
                        executable,
                    };
                    let result = tokio::select! {
                        result = command.run_script(&script) => result,
                        _ = cancel.cancelled() => {
                            debug!(mod_ids = ?chunk_mod_ids, "download_mod_par: chunk cancelled");
                            Err("Download cancelled by user".into())
                        }
                    };
                    (chunk_mod_ids, result)
                })
            })
            .collect();

        let count = handles.len();
        debug!(
            count,
            "download_mod_par: all tasks spawned, awaiting completion"
        );
        let results = futures::future::join_all(handles).await;

        let mut all_ok = true;
        let mut failed_mods = Vec::new();
        for (index, result) in results.iter().enumerate() {
            match result {
                Ok((mods, Ok(()))) => {
                    debug!(chunk_index = index, mod_ids = ?mods, "download_mod_par: chunk succeeded");
                }
                Ok((mods, Err(error))) => {
                    info!(chunk_index = index, mod_ids = ?mods, error = %error, "download_mod_par: chunk FAILED");
                    all_ok = false;
                    failed_mods.extend(mods.iter().copied());
                }
                Err(error) => {
                    info!(chunk_index = index, error = %error, "download_mod_par: task panicked");
                    all_ok = false;
                }
            }
        }

        if all_ok {
            info!("download_mod_par: all chunks succeeded");
            Ok(())
        } else {
            Err(format!(
                "Failed to download some mods. Failed mod IDs: {failed_mods:?}"
            ))
        }
    }
}

fn executable_candidates(configured: &Path) -> Vec<PathBuf> {
    if configured.is_file() {
        return vec![configured.to_path_buf()];
    }
    let mut candidates = Vec::new();
    for name in EXECUTABLE_NAMES {
        candidates.push(configured.join(name));
    }
    candidates.push(configured.join("linux32").join("steamcmd"));
    candidates
}

fn find_on_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&path) {
        for name in EXECUTABLE_NAMES {
            let candidate = directory.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn join_paths(paths: &[PathBuf]) -> String {
    if paths.is_empty() {
        return "(none)".to_string();
    }
    paths
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[cfg(unix)]
    fn write_script(path: &Path, contents: &str, executable: bool) {
        fs::write(path, contents).unwrap();
        use std::os::unix::fs::PermissionsExt;
        let mode = if executable { 0o755 } else { 0o644 };
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn workshop_path_uses_native_components() {
        let steam = SteamCMD::new(PathBuf::from("/opt/steamcmd"));
        let path = steam.workshop_item_dir(602960, 123456).unwrap();
        assert_eq!(
            path,
            PathBuf::from("/opt/steamcmd/steamapps/workshop/content/602960/123456")
        );
        assert!(!path.to_string_lossy().contains('\\'));
    }

    #[test]
    fn workshop_path_accepts_an_executable_as_home() {
        let dir = TempDir::new().unwrap();
        let executable = dir.path().join("steamcmd");
        fs::write(&executable, b"#!/bin/sh\n").unwrap();
        let steam = SteamCMD::new(executable);
        assert_eq!(
            steam.workshop_item_dir(602960, 1).unwrap(),
            dir.path().join("steamapps/workshop/content/602960/1")
        );
    }

    #[test]
    fn resolves_names_in_home_directory() {
        let dir = TempDir::new().unwrap();
        let script = dir.path().join("steamcmd.sh");
        fs::write(&script, b"#!/bin/sh\n").unwrap();
        let steam = SteamCMD::new(dir.path().to_path_buf());
        assert_eq!(steam.executable_path().unwrap(), script);
        assert!(steam.is_available());
    }

    #[test]
    fn configured_executable_wins_and_missing_paths_are_reported() {
        let dir = TempDir::new().unwrap();
        let exe = dir.path().join("custom-steamcmd");
        fs::write(&exe, b"#!/bin/sh\n").unwrap();
        let steam = SteamCMD::new(PathBuf::from("/nonexistent")).with_executable(Some(exe.clone()));
        assert_eq!(steam.executable_path().unwrap(), exe);

        let missing = SteamCMD::new(dir.path().to_path_buf())
            .with_executable(Some(dir.path().join("missing")));
        let error = missing.executable_path().unwrap_err();
        assert!(error.contains("not found"));
        assert!(error.contains("missing"));
    }

    #[test]
    fn empty_download_is_a_no_op() {
        let steam = SteamCMD::default();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime
            .block_on(steam.download_mod_par(602960, Vec::new(), 3, CancellationToken::new()))
            .unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn invokes_linux_steamcmd_script_with_separate_arguments() {
        let dir = TempDir::new().unwrap();
        let script = dir.path().join("steamcmd.sh");
        write_script(
            &script,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\n",
            true,
        );
        let steam = SteamCMD::new(dir.path().to_path_buf());
        let runscript = dir.path().join("commands.txt");
        fs::write(&runscript, b"+login anonymous\nquit\n").unwrap();

        steam.run_script_from_path(&runscript).await.unwrap();
        let args = fs::read_to_string(dir.path().join("steamcmd.sh.args")).unwrap();
        assert!(args.contains("+runscript"));
        assert!(args.contains("commands.txt"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn reports_per_item_failures_even_when_steamcmd_exits_zero() {
        let dir = TempDir::new().unwrap();
        let script = dir.path().join("steamcmd.sh");
        write_script(
            &script,
            "#!/bin/sh\nprintf 'ERROR! Download item 123 failed (Failure)\\n'
",
            true,
        );
        let steam = SteamCMD::new(dir.path().to_path_buf());
        let runscript = dir.path().join("commands.txt");
        fs::write(&runscript, b"workshop_download_item 602960 123\nquit\n").unwrap();

        let error = steam.run_script_from_path(&runscript).await.unwrap_err();
        assert!(error.contains("ERROR! Download item"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn falls_back_to_sh_for_a_non_executable_script() {
        let dir = TempDir::new().unwrap();
        let script = dir.path().join("steamcmd.sh");
        write_script(&script, "#!/bin/sh\nprintf 'ok' > \"$0.marker\"\n", false);
        let steam = SteamCMD::new(dir.path().to_path_buf());
        let runscript = dir.path().join("commands.txt");
        fs::write(&runscript, b"quit\n").unwrap();

        steam.run_script_from_path(&runscript).await.unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("steamcmd.sh.marker")).unwrap(),
            "ok"
        );
    }
}
