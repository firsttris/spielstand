//! What people chose on a lost server (modes, custom games, folders and prefixes) comes back from
//! the mirror: a game that was only backed up must not be written to after a rebuild.

mod common;

use common::{mirror::*, *};
use reqwest::Method;
use serde_json::json;
use spielstand_protocol::{AgentSettings, CustomGame, PreviousPairing, SaveMode, paths};
use spielstand_server::{custom_games, hidden, importer::IMPORT_DEVICE, keep_both, mirror, modes};

const OTHER: &str = "Celeste";
const SETTINGS: &str = "_state/settings.json";

fn custom(name: &str) -> CustomGame {
    serde_json::from_value(json!({ "name": name, "files": [format!("<xdgData>/{name}/saves")] })).unwrap()
}

fn previous(a: &TestAgent) -> Option<PreviousPairing> {
    Some(PreviousPairing {
        device_id: a.device_id.clone(),
        token: a.token.clone(),
        keep_name: true,
    })
}

async fn settings(s: &TestServer, a: &TestAgent) -> AgentSettings {
    let res = s.agent(a, Method::GET, paths::SETTINGS).send().await.unwrap();
    res.json().await.unwrap()
}

/// A mirrored server on which everything was chosen that can be.
async fn chosen() -> (TestServer, TestAgent, Mirror) {
    let (s, a, m, _, _) = mirrored().await;
    let (st, id) = (&s.state, a.device_id.as_str());
    modes::set_default_mode(st, SaveMode::Backup).await.unwrap();
    modes::set_game_mode(st, None, GAME, Some(SaveMode::Backup))
        .await
        .unwrap();
    modes::set_game_mode(st, None, OTHER, Some(SaveMode::Sync))
        .await
        .unwrap();
    modes::set_game_folders(st, id, &["/games".into()]).await.unwrap();
    modes::set_prefix_choice(st, id, GAME, "~/prefixes/hades")
        .await
        .unwrap();
    let put = async |by, name| assert!(custom_games::put(st, by, &custom(name)).await.is_ok());
    put(custom_games::By::Admin, "Everywhere").await;
    put(custom_games::By::Device(id), "Proposed").await;
    hidden::set(st, OTHER, true).await.unwrap();
    m.sync(&s).await.unwrap();
    (s, a, m)
}

#[tokio::test]
async fn a_pc_that_pairs_with_the_rebuilt_server_gets_the_settings_it_had() {
    let (s, a, m) = chosen().await;
    let before = settings(&s, &a).await;
    assert_eq!(before.game_modes.len(), 2);
    assert_eq!(before.custom_games.len(), 2);

    let fresh = start().await;
    m.restore(&fresh).await.unwrap();
    let again = fresh.pair_again("desktop", previous(&a)).await;
    assert_eq!(again.device_id, a.device_id, "the same PC as in the history");
    assert_ne!(again.token, a.token);
    assert_eq!(settings(&fresh, &again).await, before);
    let hidden = hidden::all(&fresh.state.db).await.unwrap();
    assert_eq!(hidden.iter().collect::<Vec<_>>(), [OTHER]);
}

#[tokio::test]
async fn another_pc_gets_only_what_is_for_every_pc() {
    let (_s, a, m) = chosen().await;
    let fresh = start().await;
    m.restore(&fresh).await.unwrap();
    let other = fresh.pair("desktop").await;
    assert_ne!(other.device_id, a.device_id, "a name does not tell a PC");
    let got = settings(&fresh, &other).await;
    assert_eq!(got.default_mode, SaveMode::Backup);
    assert_eq!(got.game_modes[GAME], SaveMode::Backup);
    assert_eq!(got.custom_games, [custom("Everywhere")]);
    assert!(got.prefix_choices.is_empty() && got.game_folders.is_empty());
}

#[tokio::test]
async fn only_a_restored_pc_is_taken_up_again_and_only_once() {
    let (_s, a, m) = chosen().await;
    let fresh = start().await;
    m.restore(&fresh).await.unwrap();
    let first = fresh.pair_again("desktop", previous(&a)).await;
    // The token of the lost server says nothing here: whoever comes second is another PC.
    let second = fresh.pair_again("desktop", previous(&a)).await;
    assert_ne!(second.device_id, first.device_id);
    assert_eq!(
        settings(&fresh, &first).await.game_folders,
        ["/games"],
        "still paired"
    );

    sqlx::query("INSERT INTO devices (id, name, created_at) VALUES (?, 'Ludusavi', '2020-01-01T00:00:00Z')")
        .bind(IMPORT_DEVICE)
        .execute(&fresh.state.db)
        .await
        .unwrap();
    let import = PreviousPairing {
        device_id: IMPORT_DEVICE.into(),
        token: "x".into(),
        keep_name: true,
    };
    let stranger = fresh.pair_again("deck", Some(import)).await;
    assert_ne!(stranger.device_id, IMPORT_DEVICE, "an import is no PC");
}

#[tokio::test]
async fn a_removed_pc_stays_removed() {
    let (s, a, m) = chosen().await;
    let res = s
        .admin(Method::DELETE, &format!("/api/devices/{}", a.device_id))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    m.sync(&s).await.unwrap();
    let fresh = start().await;
    m.restore(&fresh).await.unwrap();
    let again = fresh.pair_again("desktop", previous(&a)).await;
    assert_ne!(again.device_id, a.device_id);
}

/// An old backup of the server and the mirror may differ; nobody can tell which choice is newer.
#[tokio::test]
async fn backing_up_only_wins_over_another_mode() {
    let (_s, _, m) = chosen().await;
    let old = start().await;
    let st = &old.state;
    modes::set_default_mode(st, SaveMode::Sync).await.unwrap();
    modes::set_game_mode(st, None, GAME, Some(SaveMode::Sync))
        .await
        .unwrap();
    modes::set_game_mode(st, None, OTHER, Some(SaveMode::Backup))
        .await
        .unwrap();
    m.restore(&old).await.unwrap();
    assert_eq!(modes::default_mode(st).await.unwrap(), SaveMode::Backup);
    let now = modes::game_modes(st).await.unwrap();
    assert_eq!((now[GAME], now[OTHER]), (SaveMode::Backup, SaveMode::Backup));
}

#[tokio::test]
async fn damaged_settings_are_named_and_hold_up_nothing_else() {
    let (_s, _, m) = chosen().await;
    std::fs::write(m.path(SETTINGS), "{").unwrap();
    let fresh = start().await;
    let error = m.restore(&fresh).await.unwrap_err().to_string();
    assert!(
        error.contains("restored 2 versions") && error.contains(SETTINGS),
        "{error}"
    );
}

#[tokio::test]
async fn a_custom_game_with_a_place_no_one_may_choose_is_named_and_left_out() {
    let (_s, _, m) = chosen().await;
    let text = std::fs::read_to_string(m.path(SETTINGS)).unwrap();
    std::fs::write(
        m.path(SETTINGS),
        text.replace("<xdgData>/Everywhere/saves", "<home>"),
    )
    .unwrap();
    let fresh = start().await;
    let error = m.restore(&fresh).await.unwrap_err().to_string();
    assert!(error.contains("Everywhere"), "{error}");
    let left: Vec<String> = custom_games::list(&fresh.state)
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.game.name)
        .collect();
    assert_eq!(left, ["Proposed"]);
}

#[tokio::test]
async fn a_mirror_without_settings_still_restores() {
    let (_s, _, m) = chosen().await;
    let _ = std::fs::remove_file(m.path(SETTINGS));
    let fresh = start().await;
    assert_eq!(m.restore(&fresh).await.unwrap(), 2);
}

#[tokio::test]
async fn a_change_wakes_the_mirror() {
    let (s, a, _m) = chosen().await;
    let woken = async || {
        let wait = s.state.mirror_wake.notified();
        tokio::time::timeout(std::time::Duration::from_millis(200), wait)
            .await
            .is_ok()
    };
    while woken().await {}
    modes::set_game_mode(&s.state, None, GAME, None).await.unwrap();
    assert!(woken().await);
    modes::set_prefix_choice(&s.state, &a.device_id, OTHER, "/p")
        .await
        .unwrap();
    assert!(woken().await);
}

async fn effective(s: &TestServer) -> SaveMode {
    modes::mode_of(&s.state, GAME).await.unwrap().0
}

async fn remove(s: &TestServer, a: &TestAgent) {
    let res = s
        .admin(Method::DELETE, &format!("/api/devices/{}", a.device_id))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
}

/// The backup has the game on Synchronize; since then it was made to follow the default,
/// Back up only.
#[tokio::test]
async fn a_game_that_followed_a_backup_only_default_is_not_synced_after_a_restore() {
    let (s, _a, m, _, _) = mirrored().await;
    let st = &s.state;
    modes::set_game_mode(st, None, GAME, Some(SaveMode::Sync))
        .await
        .unwrap();
    let old = backup_of(&s).await;
    modes::set_default_mode(st, SaveMode::Backup).await.unwrap();
    modes::set_game_mode(st, None, GAME, None).await.unwrap();
    m.sync(&s).await.unwrap();
    assert_eq!(effective(&s).await, SaveMode::Backup);

    m.restore(&old).await.unwrap();
    assert_eq!(effective(&old).await, SaveMode::Backup);
}

/// The other way round: here the game follows the default, Back up only; the mirror says Synchronize.
#[tokio::test]
async fn a_game_only_backed_up_here_by_the_default_stays_so_after_a_restore() {
    let (s, _a, m, _, _) = mirrored().await;
    let st = &s.state;
    modes::set_game_mode(st, None, GAME, Some(SaveMode::Sync))
        .await
        .unwrap();
    m.sync(&s).await.unwrap();
    modes::set_game_mode(st, None, GAME, None).await.unwrap();
    modes::set_default_mode(st, SaveMode::Backup).await.unwrap();
    let old = backup_of(&s).await;
    assert_eq!(effective(&old).await, SaveMode::Backup);

    m.restore(&old).await.unwrap();
    assert_eq!(effective(&old).await, SaveMode::Backup);
}

#[tokio::test]
async fn a_pc_removed_since_the_backup_has_no_access_after_a_restore() {
    let (s, a, m, _, _) = mirrored().await;
    let old = backup_of(&s).await;
    remove(&s, &a).await;
    m.sync(&s).await.unwrap();

    m.restore(&old).await.unwrap();
    let res = old.agent(&a, Method::GET, paths::SETTINGS).send().await.unwrap();
    assert_eq!(res.status(), 401);
}

/// As docs/recovery.md says: put an earlier copy back and run the restore again.
#[tokio::test]
async fn a_removed_pc_stays_removed_when_the_settings_come_with_the_second_restore() {
    let (s, a, m, _, _) = mirrored().await;
    remove(&s, &a).await;
    m.sync(&s).await.unwrap();
    let good = std::fs::read(m.path(SETTINGS)).unwrap();
    std::fs::write(m.path(SETTINGS), "{").unwrap();
    let fresh = start().await;
    m.restore(&fresh).await.unwrap_err();
    std::fs::write(m.path(SETTINGS), good).unwrap();
    m.restore(&fresh).await.unwrap();

    let previous = PreviousPairing {
        device_id: a.device_id.clone(),
        token: a.token.clone(),
        keep_name: true,
    };
    let again = fresh.pair_again("desktop", Some(previous)).await;
    assert_ne!(again.device_id, a.device_id);
}

/// Nobody can tell which choice is newer, so both stay, and a restore names the earlier one.
#[tokio::test]
async fn choices_a_server_from_an_old_backup_does_not_know_are_kept_before_it_replaces_them() {
    let (s, _a, m, _, _) = mirrored().await;
    let old = backup_of(&s).await;
    let st = &s.state;
    modes::set_game_mode(st, None, GAME, Some(SaveMode::Backup))
        .await
        .unwrap();
    m.sync(&s).await.unwrap();
    let newer = std::fs::read_to_string(m.path(SETTINGS)).unwrap();
    let kept = async || mirror::earlier_settings(m.remote.as_ref()).await.unwrap();
    assert!(kept().await.is_empty(), "a server's own changes are no news");

    m.sync(&old).await.unwrap();
    modes::set_default_mode(&old.state, SaveMode::Backup)
        .await
        .unwrap();
    m.sync(&old).await.unwrap();
    let names = kept().await;
    assert_eq!(names.len(), 1, "{names:?}");
    assert_eq!(std::fs::read_to_string(m.path(&names[0])).unwrap(), newer);
}

#[tokio::test]
async fn settings_that_were_restored_are_no_news_to_the_server() {
    let (_s, _, m) = chosen().await;
    let fresh = start().await;
    m.restore(&fresh).await.unwrap();
    modes::set_game_mode(&fresh.state, None, GAME, None)
        .await
        .unwrap();
    m.sync(&fresh).await.unwrap();
    let kept = mirror::earlier_settings(m.remote.as_ref()).await.unwrap();
    assert!(kept.is_empty(), "{kept:?}");
}

#[tokio::test]
async fn no_pc_becomes_the_servers_own_device() {
    let s = start().await;
    sqlx::query(
        "INSERT INTO devices (id, name, created_at) VALUES (?, 'Spielstand', '2020-01-01T00:00:00Z')",
    )
    .bind(keep_both::DEVICE)
    .execute(&s.state.db)
    .await
    .unwrap();
    let own = PreviousPairing {
        device_id: keep_both::DEVICE.into(),
        token: "x".into(),
        keep_name: true,
    };
    let pc = s.pair_again("deck", Some(own)).await;
    assert_ne!(pc.device_id, keep_both::DEVICE);
}
