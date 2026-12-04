use std::sync::LazyLock;
use steam_api::SteamWorkShopClient;
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;

/// Cancellation token for in-flight SteamCMD downloads.
/// Wrapped in RwLock so `download_mods` can replace it with a fresh one each run.
/// `cancel_download` takes a read lock to cancel; `download_mods` takes a write lock to reset.
pub static DOWNLOAD_CANCEL: LazyLock<RwLock<CancellationToken>> =
    LazyLock::new(|| RwLock::new(CancellationToken::new()));

pub static STEAM_WORKSHOP_CLIENT: LazyLock<RwLock<SteamWorkShopClient>> =
    LazyLock::new(|| SteamWorkShopClient::new().into());
