//! Mod installation strategies.
//!
//! All filesystem operations here are deliberately explicit about symlinks:
//! traversal never follows a link, so copying a mod cannot recurse into an
//! external directory or get stuck in a link cycle.

use crate::layout::{FILELIST_FILE, validate_folder_name};
use serde::Serialize;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Strategy used to materialize a mod inside a target `LocalMods` directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Strategy {
    Copy,
    Softlink,
    Hardlink,
}

impl Strategy {
    pub fn from_i32(value: i32) -> Result<Self, String> {
        match value {
            0 => Ok(Self::Copy),
            1 => Ok(Self::Softlink),
            2 => Ok(Self::Hardlink),
            other => Err(format!("Unknown install strategy: {other}")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Softlink => "softlink",
            Self::Hardlink => "hardlink",
        }
    }
}

#[derive(Debug, Clone)]
pub struct InstallRequest {
    pub source: PathBuf,
    pub destination_root: PathBuf,
    pub name: String,
    pub strategy: Strategy,
    pub replace: bool,
    pub trash_root: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallOutcome {
    pub target: PathBuf,
    pub strategy: Strategy,
    pub replaced: bool,
    pub files: u64,
    pub directories: u64,
    pub links: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallOutcome {
    pub target: PathBuf,
    pub trashed_to: PathBuf,
    pub was_symlink: bool,
}

/// Device identifier used for the "same filesystem" hardlink check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceId(pub u64);

#[cfg(unix)]
fn metadata_device(metadata: &fs::Metadata) -> DeviceId {
    use std::os::unix::fs::MetadataExt;
    DeviceId(metadata.dev())
}

#[cfg(not(unix))]
fn metadata_device(_metadata: &fs::Metadata) -> DeviceId {
    // The supported target is Linux. On other platforms hardlinks are
    // checked by volume prefix in `ensure_same_filesystem`.
    DeviceId(0)
}

fn check_same_device(source: DeviceId, destination: DeviceId) -> Result<(), String> {
    if source == destination {
        return Ok(());
    }
    Err(format!(
        "Hardlink requires the mod source and the target LocalMods directory to be on the same \
         filesystem/volume (source device {}, destination device {}). The mod was not installed. \
         Choose Copy or Softlink instead.",
        source.0, destination.0
    ))
}

/// Verifies that `source` and the existing directory `destination_dir` are on
/// the same filesystem before any links are created.
pub fn ensure_same_filesystem(source: &Path, destination_dir: &Path) -> Result<(), String> {
    let source_meta = fs::metadata(source)
        .map_err(|e| format!("Failed to stat mod source {}: {e}", source.display()))?;
    let destination_meta = fs::metadata(destination_dir).map_err(|e| {
        format!(
            "Failed to stat target directory {}: {e}",
            destination_dir.display()
        )
    })?;

    #[cfg(unix)]
    {
        check_same_device(
            metadata_device(&source_meta),
            metadata_device(&destination_meta),
        )
    }

    #[cfg(windows)]
    {
        let source_root = fs::canonicalize(source)
            .map_err(|e| format!("Failed to resolve {}: {e}", source.display()))?;
        let destination_root = fs::canonicalize(destination_dir)
            .map_err(|e| format!("Failed to resolve {}: {e}", destination_dir.display()))?;
        if source_root.components().next() != destination_root.components().next() {
            return Err(format!(
                "Hardlink requires the mod source and the target LocalMods directory to be on \
                 the same volume. The mod was not installed. Choose Copy or Softlink instead."
            ));
        }
        let _ = (&source_meta, &destination_meta);
        Ok(())
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = (&source_meta, &destination_meta);
        Ok(())
    }
}

/// Installs one mod directory into `destination_root/<name>`.
pub fn install(request: &InstallRequest) -> Result<InstallOutcome, String> {
    validate_folder_name(&request.name)?;

    let source = fs::canonicalize(&request.source).map_err(|e| {
        format!(
            "Failed to resolve mod source {}: {e}",
            request.source.display()
        )
    })?;
    if !source.is_dir() {
        return Err(format!(
            "Mod source is not a directory: {}",
            source.display()
        ));
    }
    if !source.join(FILELIST_FILE).is_file() {
        return Err(format!(
            "Mod source is missing {FILELIST_FILE}: {}",
            source.display()
        ));
    }

    fs::create_dir_all(&request.destination_root).map_err(|e| {
        format!(
            "Failed to create LocalMods directory {}: {e}",
            request.destination_root.display()
        )
    })?;
    let destination_root = fs::canonicalize(&request.destination_root).map_err(|e| {
        format!(
            "Failed to resolve LocalMods directory {}: {e}",
            request.destination_root.display()
        )
    })?;
    if destination_root.starts_with(&source) {
        return Err(format!(
            "Refusing to install a mod into itself (source {}, target {})",
            source.display(),
            destination_root.display()
        ));
    }

    let target = destination_root.join(&request.name);
    let mut replaced = false;
    let mut replaced_backup = None;

    if fs::symlink_metadata(&target).is_ok() {
        if !request.replace {
            return Err(format!(
                "Target already exists: {}\nUninstall it first or enable replacement.",
                target.display()
            ));
        }
        let trash_root = request
            .trash_root
            .clone()
            .unwrap_or_else(|| destination_root.join(".barobaro_trash"));
        replaced_backup = Some(move_to_trash(&target, &trash_root)?);
        replaced = true;
    }

    if request.strategy == Strategy::Hardlink {
        ensure_same_filesystem(&source, &destination_root)?;
    }

    let mut stats = Stats::default();
    let result = match request.strategy {
        Strategy::Copy => copy_tree(&source, &target).map(|copy_stats| stats = copy_stats),
        Strategy::Softlink => create_softlink(&source, &target).map(|()| stats.links = 1),
        Strategy::Hardlink => hardlink_tree(&source, &target, &mut stats),
    };
    if let Err(error) = result {
        let _ = remove_tree_no_follow(&target);
        if let Some(backup) = replaced_backup {
            if let Err(restore_error) = fs::rename(&backup, &target) {
                return Err(format!(
                    "{error}\nThe previous target could not be restored from {}: {restore_error}",
                    backup.display()
                ));
            }
        }
        return Err(error);
    }

    if !target.join(FILELIST_FILE).is_file() {
        let _ = remove_tree_no_follow(&target);
        return Err(format!(
            "Installation finished but {} is missing in {}",
            FILELIST_FILE,
            target.display()
        ));
    }

    Ok(InstallOutcome {
        target,
        strategy: request.strategy,
        replaced,
        files: stats.files,
        directories: stats.directories,
        links: stats.links,
    })
}

/// Moves a managed mod directory out of `destination_root` into a backup
/// directory. The move never follows symlinks and never touches the source.
pub fn uninstall(
    destination_root: &Path,
    name: &str,
    trash_root: &Path,
    keep: usize,
) -> Result<UninstallOutcome, String> {
    validate_folder_name(name)?;
    let target = destination_root.join(name);
    let metadata = fs::symlink_metadata(&target)
        .map_err(|e| format!("Mod directory not found at {}: {e}", target.display()))?;
    let was_symlink = metadata.file_type().is_symlink();
    let trashed_to = move_to_trash(&target, trash_root)?;
    prune_trash(trash_root, keep)?;
    Ok(UninstallOutcome {
        target,
        trashed_to,
        was_symlink,
    })
}

#[derive(Debug, Default, Clone, Copy)]
struct Stats {
    files: u64,
    directories: u64,
    links: u64,
}

fn copy_tree(source: &Path, target: &Path) -> Result<Stats, String> {
    let mut stats = Stats::default();
    copy_entry(source, target, &mut stats)?;
    Ok(stats)
}

fn copy_entry(source: &Path, target: &Path, stats: &mut Stats) -> Result<(), String> {
    let metadata = fs::symlink_metadata(source)
        .map_err(|e| format!("Failed to stat {}: {e}", source.display()))?;

    if metadata.file_type().is_symlink() {
        let link_target = fs::read_link(source)
            .map_err(|e| format!("Failed to read symlink {}: {e}", source.display()))?;
        let link_is_dir = fs::metadata(source)
            .map(|meta| meta.is_dir())
            .unwrap_or(false);
        create_symlink(&link_target, target, link_is_dir)
            .map_err(|e| format!("Failed to recreate symlink {}: {e}", target.display()))?;
        stats.links += 1;
        return Ok(());
    }

    if metadata.is_dir() {
        fs::create_dir(target)
            .map_err(|e| format!("Failed to create directory {}: {e}", target.display()))?;
        stats.directories += 1;
        let entries = fs::read_dir(source)
            .map_err(|e| format!("Failed to read directory {}: {e}", source.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("Failed to read {}: {e}", source.display()))?;
            copy_entry(&entry.path(), &target.join(entry.file_name()), stats)?;
        }
        copy_permissions(&metadata, target)?;
        return Ok(());
    }

    if metadata.is_file() {
        fs::copy(source, target).map_err(|e| {
            format!(
                "Failed to copy {} to {}: {e}",
                source.display(),
                target.display()
            )
        })?;
        copy_permissions(&metadata, target)?;
        stats.files += 1;
        return Ok(());
    }

    Err(format!(
        "Unsupported special file in mod: {} (only regular files, directories and symlinks can be installed)",
        source.display()
    ))
}

fn hardlink_tree(source: &Path, target: &Path, stats: &mut Stats) -> Result<(), String> {
    let metadata = fs::symlink_metadata(source)
        .map_err(|e| format!("Failed to stat {}: {e}", source.display()))?;

    if metadata.file_type().is_symlink() {
        let link_target = fs::read_link(source)
            .map_err(|e| format!("Failed to read symlink {}: {e}", source.display()))?;
        let link_is_dir = fs::metadata(source)
            .map(|meta| meta.is_dir())
            .unwrap_or(false);
        create_symlink(&link_target, target, link_is_dir)
            .map_err(|e| format!("Failed to recreate symlink {}: {e}", target.display()))?;
        stats.links += 1;
        return Ok(());
    }

    if metadata.is_dir() {
        fs::create_dir(target)
            .map_err(|e| format!("Failed to create directory {}: {e}", target.display()))?;
        stats.directories += 1;
        let entries = fs::read_dir(source)
            .map_err(|e| format!("Failed to read directory {}: {e}", source.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("Failed to read {}: {e}", source.display()))?;
            hardlink_tree(&entry.path(), &target.join(entry.file_name()), stats)?;
        }
        copy_permissions(&metadata, target)?;
        return Ok(());
    }

    if metadata.is_file() {
        fs::hard_link(source, target).map_err(|e| {
            format!(
                "Failed to create hard link {} -> {}: {e}",
                target.display(),
                source.display()
            )
        })?;
        stats.files += 1;
        return Ok(());
    }

    Err(format!(
        "Unsupported special file in mod: {} (hard links are only created for regular files)",
        source.display()
    ))
}

fn copy_permissions(metadata: &fs::Metadata, target: &Path) -> Result<(), String> {
    let permissions = metadata.permissions();
    #[cfg(unix)]
    let permissions = {
        use std::os::unix::fs::PermissionsExt;
        fs::Permissions::from_mode(permissions.mode())
    };
    fs::set_permissions(target, permissions).map_err(|e| {
        format!(
            "Failed to preserve permissions on {}: {e}",
            target.display()
        )
    })
}

#[cfg(unix)]
fn create_softlink(source: &Path, target: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(source, target).map_err(|e| {
        format!(
            "Failed to create symbolic link {} -> {}: {e}",
            target.display(),
            source.display()
        )
    })
}

#[cfg(windows)]
fn create_softlink(source: &Path, target: &Path) -> Result<(), String> {
    let is_dir = fs::metadata(source).map(|m| m.is_dir()).unwrap_or(true);
    let result = if is_dir {
        std::os::windows::fs::symlink_dir(source, target)
    } else {
        std::os::windows::fs::symlink_file(source, target)
    };
    result.map_err(|e| {
        format!(
            "Failed to create symbolic link {} -> {}: {e}. \
             Windows may require Developer Mode or administrator rights.",
            target.display(),
            source.display()
        )
    })
}

#[cfg(not(any(unix, windows)))]
fn create_softlink(_source: &Path, _target: &Path) -> Result<(), String> {
    Err("Symbolic links are not supported on this platform.".into())
}

fn create_symlink(link_target: &Path, link_path: &Path, link_is_dir: bool) -> io::Result<()> {
    #[cfg(unix)]
    {
        let _ = link_is_dir;
        std::os::unix::fs::symlink(link_target, link_path)
    }
    #[cfg(windows)]
    {
        if link_is_dir {
            std::os::windows::fs::symlink_dir(link_target, link_path)
        } else {
            std::os::windows::fs::symlink_file(link_target, link_path)
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (link_target, link_path, link_is_dir);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "symbolic links are not supported on this platform",
        ))
    }
}

/// Removes a directory tree without following symbolic links. This is the only
/// deletion primitive used for managed targets.
pub fn remove_tree_no_follow(path: &Path) -> Result<(), String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("Failed to stat {}: {error}", path.display())),
    };

    if metadata.file_type().is_symlink() {
        return fs::remove_file(path)
            .map_err(|e| format!("Failed to remove symlink {}: {e}", path.display()));
    }
    if metadata.is_dir() {
        let entries = fs::read_dir(path)
            .map_err(|e| format!("Failed to read directory {}: {e}", path.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
            remove_tree_no_follow(&entry.path())?;
        }
        return fs::remove_dir(path)
            .map_err(|e| format!("Failed to remove directory {}: {e}", path.display()));
    }
    fs::remove_file(path).map_err(|e| format!("Failed to remove file {}: {e}", path.display()))
}

/// Moves `target` into `trash_root/<timestamp>/<name>`.
pub fn move_to_trash(target: &Path, trash_root: &Path) -> Result<PathBuf, String> {
    let file_name = target
        .file_name()
        .ok_or_else(|| format!("Invalid target path: {}", target.display()))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| format!("System clock error: {e}"))?
        .as_millis();
    let mut destination_dir = trash_root.join(stamp.to_string());
    let mut suffix = 0u32;
    while destination_dir.exists() {
        suffix += 1;
        destination_dir = trash_root.join(format!("{stamp}-{suffix}"));
    }
    fs::create_dir_all(&destination_dir).map_err(|e| {
        format!(
            "Failed to create backup directory {}: {e}",
            destination_dir.display()
        )
    })?;
    let destination = destination_dir.join(file_name);
    fs::rename(target, &destination).map_err(|e| {
        format!(
            "Failed to move {} to backup {}: {e}",
            target.display(),
            destination.display()
        )
    })?;
    Ok(destination)
}

/// Keeps the newest `keep` backup batches and deletes older ones.
pub fn prune_trash(trash_root: &Path, keep: usize) -> Result<(), String> {
    let entries = match fs::read_dir(trash_root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "Failed to read backup directory {}: {error}",
                trash_root.display()
            ));
        }
    };
    let mut batches: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|entry| entry.path())
        .collect();
    batches.sort();
    let remove_count = batches.len().saturating_sub(keep);
    for batch in batches.into_iter().take(remove_count) {
        remove_tree_no_follow(&batch)?;
    }
    Ok(())
}

/// Returns whether `name` is a valid single folder name. Exposed for command
/// handlers that need to validate input before touching the filesystem.
pub fn validate_name(name: &str) -> Result<(), String> {
    validate_folder_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    use tempfile::TempDir;

    fn write_mod(root: &Path, name: &str) -> PathBuf {
        let dir = root.join(name);
        fs::create_dir_all(dir.join("Sub")).unwrap();
        fs::write(dir.join(FILELIST_FILE), b"<contentpackage/>").unwrap();
        fs::write(dir.join("Sub").join("data.txt"), b"hello").unwrap();
        fs::write(dir.join("root.txt"), b"root").unwrap();
        dir
    }

    fn request(source: &Path, root: &Path, strategy: Strategy) -> InstallRequest {
        InstallRequest {
            source: source.to_path_buf(),
            destination_root: root.to_path_buf(),
            name: source.file_name().unwrap().to_string_lossy().to_string(),
            strategy,
            replace: false,
            trash_root: None,
        }
    }

    #[test]
    fn copy_preserves_tree_and_symlinks() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        let source = write_mod(dir.path(), "123");
        fs::set_permissions(source.join("root.txt"), fs::Permissions::from_mode(0o640)).unwrap();
        std::os::unix::fs::symlink("root.txt", source.join("link.txt")).unwrap();
        let destination = dir.path().join("server/LocalMods");

        let outcome = install(&request(&source, &destination, Strategy::Copy)).unwrap();
        assert_eq!(outcome.strategy, Strategy::Copy);
        assert_eq!(outcome.files, 3);
        assert!(outcome.target.join(FILELIST_FILE).is_file());
        assert_eq!(
            fs::read(outcome.target.join("Sub/data.txt")).unwrap(),
            b"hello"
        );
        let link = fs::read_link(outcome.target.join("link.txt")).unwrap();
        assert_eq!(link, Path::new("root.txt"));
        assert_eq!(
            fs::metadata(outcome.target.join("root.txt"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o640
        );
    }

    #[test]
    fn softlink_sees_source_changes_and_removal_keeps_source() {
        let dir = TempDir::new().unwrap();
        let source = write_mod(dir.path(), "456");
        let destination = dir.path().join("LocalMods");

        let outcome = install(&request(&source, &destination, Strategy::Softlink)).unwrap();
        assert!(
            fs::symlink_metadata(&outcome.target)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        fs::write(source.join("Sub/data.txt"), b"changed").unwrap();
        assert_eq!(
            fs::read(outcome.target.join("Sub/data.txt")).unwrap(),
            b"changed"
        );

        // Moving the source makes the soft link dangle.
        let moved = dir.path().join("moved");
        fs::rename(&source, &moved).unwrap();
        assert!(!outcome.target.join(FILELIST_FILE).exists());

        let removed = uninstall(&destination, "456", &dir.path().join("trash"), 3).unwrap();
        assert!(removed.was_symlink);
        assert!(!destination.join("456").exists());
        assert!(moved.join(FILELIST_FILE).is_file());
        assert!(fs::symlink_metadata(&removed.trashed_to).is_ok());
    }

    #[test]
    fn hardlink_shares_inodes_and_does_not_follow_source_replacement() {
        let dir = TempDir::new().unwrap();
        let source = write_mod(dir.path(), "789");
        let destination = dir.path().join("LocalMods");

        let outcome = install(&request(&source, &destination, Strategy::Hardlink)).unwrap();
        let source_meta = fs::metadata(source.join("root.txt")).unwrap();
        let target_meta = fs::metadata(outcome.target.join("root.txt")).unwrap();
        assert_eq!(source_meta.ino(), target_meta.ino());

        // In-place modification is visible through the shared inode.
        fs::write(source.join("root.txt"), b"in-place").unwrap();
        assert_eq!(
            fs::read(outcome.target.join("root.txt")).unwrap(),
            b"in-place"
        );

        // Replacing the source file creates a new inode, so the target keeps
        // the old content until it is re-synced.
        let replacement = source.join("root.txt.new");
        fs::write(&replacement, b"replacement").unwrap();
        fs::rename(&replacement, source.join("root.txt")).unwrap();
        assert_eq!(
            fs::read(outcome.target.join("root.txt")).unwrap(),
            b"in-place"
        );

        // Removing the installed tree leaves the source untouched.
        remove_tree_no_follow(&outcome.target).unwrap();
        assert!(source.join(FILELIST_FILE).is_file());
    }

    #[test]
    fn cross_device_check_is_explicit() {
        let error = check_same_device(DeviceId(1), DeviceId(2)).unwrap_err();
        assert!(error.contains("same filesystem/volume"));
        assert!(error.contains("Choose Copy or Softlink"));
        check_same_device(DeviceId(3), DeviceId(3)).unwrap();
    }

    #[test]
    fn hardlink_on_different_filesystems_is_rejected_without_fallback() {
        let shm = Path::new("/dev/shm");
        if !shm.is_dir() {
            return;
        }
        let source_root = TempDir::new().unwrap();
        let destination_root = match TempDir::new_in(shm) {
            Ok(dir) => dir,
            Err(_) => return,
        };
        let source = write_mod(source_root.path(), "999");
        let source_device = metadata_device(&fs::metadata(&source).unwrap());
        let destination_device = metadata_device(&fs::metadata(destination_root.path()).unwrap());
        if source_device == destination_device {
            return;
        }

        let error = install(&request(
            &source,
            destination_root.path(),
            Strategy::Hardlink,
        ))
        .unwrap_err();
        assert!(error.contains("same filesystem/volume"));
        assert!(!destination_root.path().join("999").exists());
        assert!(source.join(FILELIST_FILE).is_file());
    }

    #[test]
    fn copy_and_softlink_work_across_filesystems() {
        let shm = Path::new("/dev/shm");
        if !shm.is_dir() {
            return;
        }
        let source_root = TempDir::new().unwrap();
        let destination_root = match TempDir::new_in(shm) {
            Ok(dir) => dir,
            Err(_) => return,
        };
        let source = write_mod(source_root.path(), "555");
        let source_device = metadata_device(&fs::metadata(&source).unwrap());
        let destination_device = metadata_device(&fs::metadata(destination_root.path()).unwrap());
        if source_device == destination_device {
            return;
        }

        let copy = install(&request(&source, destination_root.path(), Strategy::Copy)).unwrap();
        assert_eq!(fs::read(copy.target.join("root.txt")).unwrap(), b"root");

        let link_root = destination_root.path().join("linked");
        let softlink = install(&request(&source, &link_root, Strategy::Softlink)).unwrap();
        assert!(
            fs::symlink_metadata(&softlink.target)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read(softlink.target.join("root.txt")).unwrap(), b"root");
    }

    #[test]
    fn special_files_are_rejected() {
        let dir = TempDir::new().unwrap();
        let source = write_mod(dir.path(), "321");
        let socket_path = source.join("socket");
        let _listener = std::os::unix::net::UnixListener::bind(&socket_path).unwrap();
        for strategy in [Strategy::Copy, Strategy::Hardlink] {
            let destination = dir.path().join(format!("LocalMods-{}", strategy.as_str()));
            let error = install(&request(&source, &destination, strategy)).unwrap_err();
            assert!(error.contains("Unsupported special file"));
            assert!(!destination.join("321").exists());
        }
    }

    #[test]
    fn failed_replacement_restores_the_previous_target() {
        let dir = TempDir::new().unwrap();
        let source = write_mod(dir.path(), "222");
        let destination = dir.path().join("LocalMods");
        install(&request(&source, &destination, Strategy::Copy)).unwrap();

        // Make the new source invalid after the first install.
        let _listener = std::os::unix::net::UnixListener::bind(source.join("socket")).unwrap();
        let mut update = request(&source, &destination, Strategy::Copy);
        update.replace = true;
        update.trash_root = Some(dir.path().join("backups"));
        let error = install(&update).unwrap_err();
        assert!(error.contains("Unsupported special file"));

        let target = destination.join("222");
        assert!(target.join(FILELIST_FILE).is_file());
        assert_eq!(fs::read(target.join("root.txt")).unwrap(), b"root");
    }

    #[test]
    fn replacement_is_backed_up_and_restorable() {
        let dir = TempDir::new().unwrap();
        let source = write_mod(dir.path(), "111");
        let destination = dir.path().join("LocalMods");
        install(&request(&source, &destination, Strategy::Copy)).unwrap();

        fs::write(source.join("root.txt"), b"v2").unwrap();
        let trash = dir.path().join("backups");
        let mut update = request(&source, &destination, Strategy::Copy);
        update.replace = true;
        update.trash_root = Some(trash.clone());
        let outcome = install(&update).unwrap();
        assert!(outcome.replaced);
        assert_eq!(fs::read(outcome.target.join("root.txt")).unwrap(), b"v2");

        let batches = fs::read_dir(&trash).unwrap().flatten().collect::<Vec<_>>();
        assert_eq!(batches.len(), 1);
        let backup = batches[0].path().join("111");
        assert_eq!(fs::read(backup.join("root.txt")).unwrap(), b"root");
    }

    #[test]
    fn uninstall_refuses_to_escape_the_mod_root() {
        let dir = TempDir::new().unwrap();
        let destination = dir.path().join("LocalMods");
        fs::create_dir_all(&destination).unwrap();
        let error = uninstall(&destination, "../x", &dir.path().join("trash"), 3).unwrap_err();
        assert!(error.contains("single path component"));
    }
}
