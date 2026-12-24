//! 자동 업데이트(D169). 뒤에서 내려받아 두고 다음에 켤 때 창이 뜨기 전에 설치한다.
//! 서명 확인과 설치 파일 실행은 `tauri-plugin-updater`가 한다.

mod staged;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use staged::{OnStart, Shelf, on_start};
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Emitter, Manager, Wry};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

/// 창과 세션 복원이 먼저다. 켰을 때 묻는 업데이트 창이 늦지 않게 짧게 둔다.
const FIRST_CHECK: Duration = Duration::from_secs(3);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// 확인하지 못했을 때(인터넷이 아직 안 붙은 부팅 직후 등) 다시 해 보는 간격.
const RETRY_EVERY: Duration = Duration::from_secs(10 * 60);
const TICK: Duration = Duration::from_secs(3);
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const CHANGED: &str = "update-status";

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Status {
    /// 설치 파일로 설치한 앱이 아니다(개발용 빌드 등).
    Unsupported,
    Idle,
    Checking,
    Latest { checked_at: u64 },
    /// 새 버전이 있지만 아직 내려받지 않았다(자동 업데이트를 껐을 때).
    Available { version: String },
    Downloading { version: String, percent: Option<u8> },
    /// 내려받았다. `waiting`이면 일하는 에이전트가 없어지는 대로 설치한다. `failed`면 설치가 한 번 실패했다.
    Ready { version: String, waiting: bool, failed: bool },
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    status: Status,
    /// 이번에 켜면서 바뀐 버전.
    updated: Option<String>,
}

pub struct Updates {
    shelf: Shelf,
    status: Mutex<Status>,
    updated: Option<String>,
    checking: AtomicBool,
}

impl Updates {
    fn status(&self) -> Status {
        lock(&self.status).clone()
    }

    fn set(&self, app: &AppHandle, next: Status) {
        *lock(&self.status) = next.clone();
        let _ = app.emit(CHANGED, next);
    }
}

fn lock(status: &Mutex<Status>) -> MutexGuard<'_, Status> {
    status.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 뒤에서 새 버전을 찾아볼 때인지. 이미 내려받아 둔 것이 있으면 그것부터 설치한다.
fn should_check(status: &Status, enabled: bool, since_last: Option<Duration>, last_ok: bool) -> bool {
    let free = matches!(status, Status::Idle | Status::Latest { .. } | Status::Available { .. } | Status::Ready { failed: true, waiting: false, .. });
    let every = if last_ok { CHECK_EVERY } else { RETRY_EVERY };
    enabled && free && since_last.is_none_or(|t| t >= every)
}

fn percent(done: u64, total: Option<u64>) -> Option<u8> {
    let total = total.filter(|t| *t > 0)?;
    Some((done.min(total) * 100 / total) as u8)
}

fn explain(error: &Error) -> String {
    match error {
        Error::ReleaseNotFound => "업데이트 정보를 찾지 못했어요. 아직 배포된 버전이 없거나 GitHub가 응답하지 않아요.".into(),
        Error::Reqwest(_) | Error::Network(_) => "업데이트 서버에 연결하지 못했어요. 인터넷 연결을 확인해 주세요.".into(),
        Error::Minisign(_) | Error::Base64(_) | Error::SignatureUtf8(_) | Error::SignedVersionMismatch { .. } | Error::MissingSignedVersion => {
            "내려받은 파일의 서명이 맞지 않아 설치하지 않았어요.".into()
        }
        Error::TargetNotFound(_) | Error::TargetsNotFound(_) => "이 PC에 맞는 설치 파일이 없어요.".into(),
        other => format!("업데이트하지 못했어요: {other}"),
    }
}

/// 설치 파일로 설치한 앱만 스스로 바꿀 수 있다.
fn installed() -> bool {
    use tauri::utils::{config::BundleType, platform::bundle_type};
    matches!(bundle_type(), Some(BundleType::Nsis))
}

/// 창을 만들기 전에 도는 플러그인. 여기서 설치하면 화면과 세션이 떴다가 꺼지는 일이 없다.
/// 단일 실행 플러그인 뒤에 등록해야 한다(두 번째 실행이 켜져 있는 앱을 끄고 설치하지 않게).
pub fn before_window() -> TauriPlugin<Wry> {
    Builder::new("lmux-update")
        .setup(|app, _| {
            let updates = open(app)?;
            app.manage(updates);
            Ok(())
        })
        .build()
}

fn open(app: &AppHandle) -> tauri::Result<Updates> {
    let shelf = Shelf::new(&crate::data_dir(app)?);
    let (status, updated) = if !installed() {
        (Status::Unsupported, None)
    } else {
        match on_start(shelf.load().as_ref(), &app.package_info().version) {
            OnStart::Nothing => (Status::Idle, None),
            OnStart::Install => {
                // 성공하면 돌아오지 않는다.
                if let Err(e) = install(app, &shelf, |_| {}) {
                    eprintln!("내려받은 업데이트를 설치하지 못했어요: {e}");
                }
                (kept(&shelf), None)
            }
            OnStart::Failed(_) => (kept(&shelf), None),
            OnStart::Updated(version) => {
                shelf.clear();
                (Status::Idle, Some(version.to_string()))
            }
            OnStart::Outdated => {
                shelf.clear();
                (Status::Idle, None)
            }
        }
    };
    Ok(Updates { shelf, status: Mutex::new(status), updated, checking: AtomicBool::new(false) })
}

/// 내려받아 둔 것이 있으면 `Ready`, 없으면 `Idle`.
fn kept(shelf: &Shelf) -> Status {
    shelf.load().map_or(Status::Idle, |s| Status::Ready { version: s.version.to_string(), waiting: false, failed: s.tried })
}

/// 내려받아 둔 설치 파일을 실행하고 앱을 끝낸다. 성공하면 돌아오지 않는다.
/// `before_exit`은 서명이 맞은 뒤, 설치 파일을 실행하기 직전에 부른다.
fn install(app: &AppHandle, shelf: &Shelf, before_exit: fn(&AppHandle)) -> Result<(), String> {
    let missing = "내려받은 업데이트를 찾지 못했어요. 다시 확인해 주세요.";
    let staged = shelf.load().ok_or(missing)?;
    let installer = shelf.installer().map_err(|_| missing)?;
    let closing = app.clone();
    let ready = app
        .updater_builder()
        .on_before_exit(move || {
            before_exit(&closing);
            closing.cleanup_before_exit();
        })
        .build()
        .and_then(|updater| updater.restore_update(staged.release))
        .and_then(|update| {
            let update = update.ok_or(Error::ReleaseNotFound)?;
            update.verify(&installer)?;
            Ok(update)
        });
    let update = ready.map_err(|e| {
        shelf.clear();
        explain(&e)
    })?;
    // 표시를 남기지 못하면 실패했을 때 켤 때마다 되풀이하므로 설치하지 않는다.
    shelf.mark_tried().map_err(|e| format!("업데이트를 준비하지 못했어요: {e}"))?;
    update.install(installer).map_err(|e| explain(&e))
}

/// 새 버전을 찾고, `download`면 내려받아 둔다. 도는 중이면 아무것도 하지 않는다.
async fn check(app: &AppHandle, download: bool) -> Result<(), String> {
    let updates = app.state::<Updates>();
    if updates.checking.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let before = updates.status();
    let result = match before {
        Status::Unsupported => Err("설치 파일로 설치한 Lmux에서만 업데이트할 수 있어요.".into()),
        // 내려받아 둔 것이 있으면 그것부터 설치한다.
        Status::Ready { failed: false, .. } => Ok(before.clone()),
        _ => {
            updates.set(app, Status::Checking);
            find(app, &updates, download).await.map_err(|e| explain(&e))
        }
    };
    let next = match &result {
        Ok(next) => next.clone(),
        Err(_) if before == Status::Unsupported => before,
        // 실패했으면 내려받아 둔 것이 있는지만 다시 본다.
        Err(_) => match kept(&updates.shelf) {
            Status::Idle if !matches!(before, Status::Ready { .. }) => before,
            kept => kept,
        },
    };
    updates.set(app, next);
    updates.checking.store(false, Ordering::SeqCst);
    result.map(|_| ())
}

async fn find(app: &AppHandle, updates: &Updates, download: bool) -> Result<Status, Error> {
    let found = app.updater_builder().timeout(CHECK_TIMEOUT).build()?.check().await?;
    let Some(mut update) = found else {
        updates.shelf.clear();
        return Ok(Status::Latest { checked_at: now_ms() });
    };
    let version = update.version.clone();
    if let same @ Status::Ready { .. } = kept(&updates.shelf)
        && matches!(&same, Status::Ready { version: v, .. } if *v == version)
    {
        return Ok(same);
    }
    if !download {
        return Ok(Status::Available { version });
    }
    update.timeout = Some(DOWNLOAD_TIMEOUT);
    let installer = fetch(app, updates, &update).await?;
    let parsed = semver::Version::parse(&version)?;
    updates.shelf.save(&parsed, &update.raw_json, &installer)?;
    Ok(Status::Ready { version, waiting: false, failed: false })
}

async fn fetch(app: &AppHandle, updates: &Updates, update: &Update) -> Result<Vec<u8>, Error> {
    let version = update.version.clone();
    updates.set(app, Status::Downloading { version: version.clone(), percent: None });
    let (mut done, mut shown) = (0u64, None);
    let on_chunk = |len: usize, total: Option<u64>| {
        done += len as u64;
        let now = percent(done, total);
        if now != shown {
            shown = now;
            updates.set(app, Status::Downloading { version: version.clone(), percent: now });
        }
    };
    update.download(on_chunk, || {}).await
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// 정해진 때마다 새 버전을 찾고, 기다리던 설치를 시작한다.
pub fn watch(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        let mut last: Option<Instant> = None;
        let mut last_ok = true;
        loop {
            let status = app.state::<Updates>().status();
            if matches!(status, Status::Ready { waiting: true, .. }) && !crate::agents_busy(&app) {
                install_now(&app);
            }
            if should_check(&status, auto_update(&app), last.map(|t| t.elapsed()), last_ok) {
                last_ok = tauri::async_runtime::block_on(check(&app, true)).is_ok();
                last = Some(Instant::now());
                if !auto_update(&app) {
                    forget(&app); // 내려받는 동안 껐다
                }
            }
            std::thread::sleep(TICK);
        }
    });
}

fn auto_update(app: &AppHandle) -> bool {
    crate::saved_settings(app).is_some_and(|s| s.auto_update)
}

/// 자동 업데이트를 끄면 내려받아 둔 것을 버린다(다음에 켤 때 설치되지 않게).
pub fn forget(app: &AppHandle) {
    let updates = app.state::<Updates>();
    if matches!(updates.status(), Status::Ready { waiting: false, .. }) {
        updates.shelf.clear();
        updates.set(app, Status::Idle);
    }
}

/// 세션을 정리하고 설치한다. 실패하면 화면에 알린다.
fn install_now(app: &AppHandle) {
    let updates = app.state::<Updates>();
    let Err(error) = install(app, &updates.shelf, crate::shut_down) else { return };
    // 세션을 이미 정리했으면 쓸 수 있는 상태가 아니므로 다시 켠다. 켜면서 설치 실패로 보인다.
    if crate::closing() {
        app.restart();
    }
    updates.set(app, kept(&updates.shelf));
    let _ = app.emit("update-failed", error);
}

#[tauri::command]
pub fn update_state(updates: tauri::State<'_, Updates>) -> Info {
    Info { status: updates.status(), updated: updates.updated.clone() }
}

#[tauri::command]
pub async fn update_check(app: AppHandle, download: bool) -> Result<(), String> {
    check(&app, download).await
}

/// 지금 설치한다. 일하는 에이전트가 있고 미루기를 켰으면 끝날 때까지 기다린다.
#[tauri::command(async)]
pub fn update_install(app: AppHandle) -> Result<(), String> {
    let updates = app.state::<Updates>();
    let Status::Ready { version, failed, .. } = updates.status() else {
        return Err("설치할 업데이트가 없어요.".into());
    };
    let defer = crate::saved_settings(&app).is_none_or(|s| s.defer_update);
    if defer && crate::agents_busy(&app) {
        updates.set(&app, Status::Ready { version, waiting: true, failed });
        return Ok(());
    }
    install_now(&app);
    Ok(())
}

/// 기다리던 설치를 그만둔다. 내려받은 것은 남아 다음에 켤 때 설치된다.
#[tauri::command]
pub fn update_cancel(app: AppHandle) {
    let updates = app.state::<Updates>();
    if let Status::Ready { version, waiting: true, failed } = updates.status() {
        updates.set(&app, Status::Ready { version, waiting: false, failed });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(3600);

    fn ready(waiting: bool, failed: bool) -> Status {
        Status::Ready { version: "0.3.3".into(), waiting, failed }
    }

    #[test]
    fn checks_right_away_and_then_every_six_hours() {
        assert!(should_check(&Status::Idle, true, None, true));
        assert!(!should_check(&Status::Latest { checked_at: 0 }, true, Some(5 * HOUR), true));
        assert!(should_check(&Status::Latest { checked_at: 0 }, true, Some(6 * HOUR), true));
    }

    #[test]
    fn a_failed_check_is_retried_sooner() {
        assert!(should_check(&Status::Idle, true, Some(HOUR), false));
        assert!(!should_check(&Status::Idle, true, Some(Duration::from_secs(60)), false));
    }

    #[test]
    fn never_checks_when_turned_off_or_not_installed() {
        assert!(!should_check(&Status::Idle, false, None, true));
        assert!(!should_check(&Status::Unsupported, true, None, true));
    }

    #[test]
    fn a_waiting_download_is_left_alone_but_a_failed_one_may_be_replaced() {
        assert!(!should_check(&ready(false, false), true, None, true));
        assert!(!should_check(&ready(true, true), true, None, true));
        assert!(should_check(&ready(false, true), true, None, true));
        assert!(!should_check(&Status::Downloading { version: "1.0.0".into(), percent: None }, true, None, true));
    }

    #[test]
    fn percent_stays_in_range() {
        assert_eq!(percent(50, Some(200)), Some(25));
        assert_eq!(percent(300, Some(200)), Some(100));
        assert_eq!(percent(1, Some(0)), None);
        assert_eq!(percent(1, None), None);
    }

    #[test]
    fn errors_are_told_in_plain_words() {
        assert!(explain(&Error::ReleaseNotFound).contains("배포된 버전이 없거나"));
        assert!(explain(&Error::Network("500".into())).contains("인터넷"));
        assert!(explain(&Error::MissingSignedVersion).contains("서명"));
    }

    #[test]
    fn a_kept_download_shows_whether_it_failed() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = Shelf::new(dir.path());
        assert_eq!(kept(&shelf), Status::Idle);
        shelf.save(&semver::Version::new(0, 3, 3), &serde_json::json!({}), b"x").unwrap();
        assert_eq!(kept(&shelf), ready(false, false));
        shelf.mark_tried().unwrap();
        assert_eq!(kept(&shelf), ready(false, true));
    }

    #[test]
    fn status_is_sent_in_the_shape_the_screen_reads() {
        let json = |s: Status| serde_json::to_value(s).unwrap();
        assert_eq!(json(Status::Latest { checked_at: 7 }), serde_json::json!({"type": "latest", "checkedAt": 7}));
        assert_eq!(json(ready(true, false)), serde_json::json!({"type": "ready", "version": "0.3.3", "waiting": true, "failed": false}));
    }

    /// 설치 파일의 주소와 공개 키는 배포 설정과 같아야 한다. 평문 주소는 시험용 설정에서만 쓴다.
    #[test]
    fn the_shipped_config_is_safe() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        let updater = &conf["plugins"]["updater"];
        assert_eq!(updater["endpoints"], serde_json::json!(["https://github.com/rkdehdgml/lmux/releases/latest/download/latest.json"]));
        assert_eq!(updater["requireSignedVersion"], true);
        assert!(updater["pubkey"].as_str().is_some_and(|k| !k.is_empty()));
        assert!(updater["dangerousInsecureTransportProtocol"].is_null());
        // 개인 키가 없는 곳(CI의 일반 빌드, 다른 사람의 PC)에서도 빌드할 수 있어야 한다.
        assert!(conf["bundle"]["createUpdaterArtifacts"].is_null());
    }
}
