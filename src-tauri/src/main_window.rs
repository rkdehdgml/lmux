//! 첫 창을 만든다. 방금 끝난 앱(업데이트 설치 직후 등)의 화면 프로세스가 데이터 폴더를 놓기 전이면
//! WebView2가 "사용 중"으로 실패한다. 그대로 두면 앱이 뜨다가 죽으므로 풀릴 때까지 다시 만든다.

use std::time::{Duration, Instant};
use tauri::{App, Url, WebviewWindowBuilder, webview::NewWindowResponse};

/// `ERROR_BUSY`: 같은 데이터 폴더를 쓰는 화면 프로세스가 아직 끝나지 않았다.
const BUSY: &str = "0x800700AA";
const RETRY_FOR: Duration = Duration::from_secs(20);
const RETRY_EVERY: Duration = Duration::from_millis(300);

/// `tauri.conf.json`의 창을 만든다. 거기에는 `create: false`로 적어 Tauri가 먼저 만들지 않게 한다.
pub fn open(app: &App) -> tauri::Result<()> {
    for config in app.config().app.windows.iter().filter(|w| !w.create) {
        until_free(RETRY_FOR, RETRY_EVERY, || {
            WebviewWindowBuilder::from_config(app, config)?.on_new_window(|url, _| open_link(&url)).build()
        })?;
    }
    Ok(())
}

/// 화면의 링크(`target="_blank"`)를 기본 브라우저에서 연다. 이 처리를 달지 않으면 Tauri가 요청을 버려,
/// 눌러도 아무 일이 없다. 앱 안에는 새 창을 만들지 않는다.
fn open_link<R: tauri::Runtime>(url: &Url) -> NewWindowResponse<R> {
    if is_web_page(url) && let Err(code) = crate::shell::execute(url.as_str().as_ref(), "") {
        eprintln!("링크를 열지 못했어요(오류 {code})");
    }
    NewWindowResponse::Deny
}

/// 파일이나 다른 프로그램을 여는 주소는 넘기지 않는다.
fn is_web_page(url: &Url) -> bool {
    url.scheme() == "https"
}

fn until_free<T, E: std::fmt::Display>(limit: Duration, every: Duration, mut make: impl FnMut() -> Result<T, E>) -> Result<T, E> {
    let started = Instant::now();
    loop {
        match make() {
            Err(e) if started.elapsed() < limit && e.to_string().contains(BUSY) => std::thread::sleep(every),
            done => return done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUSY_ERROR: &str = "failed to create webview: WebView2 error: WindowsError(Error { code: HRESULT(0x800700AA), message: \"요청한 리소스가 사용 중입니다.\" })";
    const LIMIT: Duration = Duration::from_millis(60);
    const EVERY: Duration = Duration::from_millis(1);

    #[test]
    fn waits_until_the_previous_web_view_lets_go() {
        let mut tries = 0;
        let made = until_free(Duration::from_secs(5), EVERY, || {
            tries += 1;
            if tries < 4 { Err(BUSY_ERROR) } else { Ok(tries) }
        });
        assert_eq!(made, Ok(4));
    }

    #[test]
    fn gives_up_after_the_limit() {
        let mut tries = 0;
        let made: Result<(), _> = until_free(LIMIT, EVERY, || {
            tries += 1;
            Err(BUSY_ERROR)
        });
        assert_eq!(made, Err(BUSY_ERROR));
        assert!(tries > 1);
    }

    #[test]
    fn other_errors_are_not_retried() {
        let mut tries = 0;
        let made: Result<(), _> = until_free(LIMIT, EVERY, || {
            tries += 1;
            Err("WebView2 런타임이 없어요")
        });
        assert!(made.is_err());
        assert_eq!(tries, 1);
    }

    #[test]
    fn only_web_pages_go_to_the_browser() {
        let web = |url: &str| is_web_page(&Url::parse(url).unwrap());
        assert!(web("https://tortoisesvn.net/downloads.html"));
        for other in ["file:///C:/Windows/System32/calc.exe", "ms-settings:", "javascript:alert(1)", "http://tauri.localhost/"] {
            assert!(!web(other), "{other}");
        }
    }

    /// Tauri가 창을 먼저 만들면 다시 시도할 기회 없이 앱이 죽는다.
    #[test]
    fn the_shipped_windows_are_made_here() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let windows = conf["app"]["windows"].as_array().unwrap();
        assert!(!windows.is_empty());
        assert!(windows.iter().all(|w| w["create"] == false));
    }
}
