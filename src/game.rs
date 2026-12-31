use std::sync::Arc;
use std::time::Duration;

use tokio::time::sleep;

use crate::router::Router;
use crate::win;

const GAMES: [&str; 2] = ["League of Legends.exe", "cs2.exe"];
const INTERVAL: Duration = Duration::from_secs(2);

pub async fn watch(router: Arc<Router>) {
    loop {
        router.reserve_for_game(win::any_running(&GAMES));
        sleep(INTERVAL).await;
    }
}
