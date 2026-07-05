use mod_analyzer::BarotraumaModManager;
use std::sync::LazyLock;
use steam_api::SteamWorkShopClient;
use steamcmd_rs::SteamCMD;
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;

/// A static instance of BarotraumaModManager
pub static BARO_MANAGER: LazyLock<RwLock<BarotraumaModManager>> =
    LazyLock::new(|| BarotraumaModManager::default().into());

/// A static instance of SteamCMD
pub static STEAMCMD_MANAGER: LazyLock<RwLock<SteamCMD>> =
    LazyLock::new(|| SteamCMD::default().into());

/// Cancellation token for in-flight SteamCMD downloads.
/// Wrapped in RwLock so `download_mods` can replace it with a fresh one each run.
/// `cancel_download` takes a read lock to cancel; `download_mods` takes a write lock to reset.
pub static DOWNLOAD_CANCEL: LazyLock<RwLock<CancellationToken>> =
    LazyLock::new(|| RwLock::new(CancellationToken::new()));

pub static STEAM_WORKSHOP_CLIENT: LazyLock<RwLock<SteamWorkShopClient>> =
    LazyLock::new(|| SteamWorkShopClient::new().into());
