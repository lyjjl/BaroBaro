//! Shared layout detection and mod installation primitives for the Barotrauma
//! client and dedicated servers.

mod install;
mod layout;

pub use install::{
    DeviceId, InstallOutcome, InstallRequest, Strategy, UninstallOutcome, ensure_same_filesystem,
    install, move_to_trash, prune_trash, remove_tree_no_follow, uninstall, validate_name,
};
pub use layout::{
    BAROTRAUMA_DIR, ClientLayout, DAEDALIC_DIR, DetectEnv, FILELIST_FILE, LOCAL_MODS_DIR,
    MOD_LISTS_DIR, ModSource, PLAYER_CONFIG_FILE, PathCandidate, ServerLayout, SourceDir,
    SourceMod, WORKSHOP_INSTALLED_DIR, WORKSHOP_MODS_DIR, validate_folder_name,
};
