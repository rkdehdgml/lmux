//! Codex 계정 전환: 로그인 파일(`<CODEX_HOME>/auth.json`, 로그인 정보만 담긴 파일)을 계정별로 이 PC에만 보관하고,
//! 그 범위(Windows 또는 WSL 배포판)의 Codex가 모두 쉬는 때 바꿔 끼운 뒤 같은 대화로 다시 연다(`codex resume`).
//! 구조는 Claude 전환(`acct_switch`·`claude_switch`)과 같다. 토큰 값은 한 덩어리로 옮기기만 하고 출력하지 않는다.
//! 로그인을 운영체제 보관함(keyring)에 두는 설정이면 파일을 바꿔도 전환되지 않으므로 거절한다.
//! 계정은 내부 키(계정 ID·API 키의 SHA-256 지문)로 보관하고, 화면에는 가린 이름(`ab***@x.com`, `API 키 …1234`)만 보인다.
use crate::acct_switch::{self, read_json, sanitize, write_json};
use crate::claude_switch::{
    AutoPlan, Flag, Guard, Pending, Stopped, VaultDir, auto_notice, auto_plan, auto_settings, auto_still_valid, baseline, drop_auto_plan, g,
    insert_auto_plan, paused_key, remove_plan, remove_plan_if, cancel_plan, claim, restore, reopen, states_of, stop_all, unclear_panes, wait_for_starts,
};
use crate::{Shared, account::AccountRegistry, agent::Agent, lock, rates};
use base64::Engine;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

/// 등록·전환이 같은 파일을 동시에 쓰지 않게 한다.
static VAULT_LOCK: Mutex<()> = Mutex::new(());

/// Codex 전환의 예약·실행 상태(Claude와 따로).
static PENDING: LazyLock<Pending> = LazyLock::new(Pending::default);

const KEY_NAME: &str = "cli_auth_credentials_store";

/// 화면·알림에 쓰는 위치 이름.
pub fn place(scope: &str) -> String {
    scope.strip_prefix("wsl:").map_or_else(|| "Windows".into(), |d| format!("WSL {d}"))
}

/// `config.toml`에서 로그인 저장 방식이 파일이 아닐 수 있으면 그 이유. 설정이 없으면 파일(기본)이다.
/// TOML 파서로 읽고, 읽지 못하면 막는다. 어느 표에든(프로필 등) 이 설정이 `"file"`이 아닌 값으로 있으면 막는다
/// (`keyring`·`auto`·문자열이 아닌 값). `auto`는 운영체제 보관함을 쓸 수 있으면 그쪽에 저장한다.
fn store_mode_in(text: &str) -> Option<String> {
    fn find(t: &toml::Table) -> Option<String> {
        t.iter().find_map(|(k, v)| match v {
            toml::Value::String(m) if k == KEY_NAME => (m != "file").then(|| m.clone()),
            _ if k == KEY_NAME => Some("알 수 없음".into()),
            toml::Value::Table(inner) => find(inner),
            _ => None,
        })
    }
    match text.parse::<toml::Table>() {
        Ok(t) => find(&t),
        Err(_) => Some("설정 파일을 해석하지 못함".into()),
    }
}

pub fn store_mode_problem(home: &Path) -> Option<String> {
    let text = match std::fs::read_to_string(home.join("config.toml")) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => return Some(format!("Codex 설정(config.toml)을 읽지 못했어요: {e}")),
    };
    store_mode_in(&text).map(|mode| {
        format!(
            "Codex가 로그인을 파일이 아닌 곳({mode})에 저장하도록 설정돼 있거나 설정을 확실히 읽지 못해 계정을 전환할 수 없어요. \
             config.toml의 {KEY_NAME}를 최상위에 \"file\"로 두고 다시 로그인하면 쓸 수 있어요"
        )
    })
}

fn jwt_claims(token: &str) -> Option<Value> {
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// 로그인 하나: 보관 키(지문)와 화면용 이름(가림).
#[derive(Debug, PartialEq)]
struct Ident {
    key: String,
    label: String,
}

fn fingerprint(parts: &[&str]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p.as_bytes());
        h.update([0]);
    }
    h.finalize().iter().take(12).map(|b| format!("{b:02x}")).collect()
}

/// 로그인을 식별한다. `auth_mode`가 있으면 그 방식에 필요한 값만 본다(방식과 값이 어긋나면 쓸 수 없다).
/// ChatGPT 로그인은 이메일과 계정 ID, API 키 로그인은 키로 지문을 만든다. 토큰·키가 비었거나 알 수 없는 방식은 거절한다.
fn identify(auth: &Value) -> Result<Ident, String> {
    let filled = |v: &Value| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let t = &auth["tokens"];
    let chatgpt = || -> Option<Ident> {
        let (id_token, _, _) = (filled(&t["id_token"])?, filled(&t["access_token"])?, filled(&t["refresh_token"])?);
        let claims = jwt_claims(&id_token)?;
        let email = [&claims["email"], &claims["https://api.openai.com/profile"]["email"]].into_iter().find_map(filled)?.to_lowercase();
        let account = filled(&t["account_id"]).or_else(|| filled(&claims["https://api.openai.com/auth"]["chatgpt_account_id"])).unwrap_or_default();
        Some(Ident { key: fingerprint(&["chatgpt", &email, &account]), label: acct_switch::mask_email(&email) })
    };
    let api_key = || -> Option<Ident> {
        let key = filled(&auth["OPENAI_API_KEY"]).filter(|k| k.chars().count() >= 8)?;
        let tail: String = key.chars().skip(key.chars().count() - 4).collect();
        Some(Ident { key: fingerprint(&["apikey", &key]), label: format!("API 키 …{tail}") })
    };
    let found = match auth.get("auth_mode") {
        None => chatgpt().or_else(api_key), // 옛 형식(방식 표시 없음)
        Some(Value::String(m)) if m == "apikey" => api_key(),
        Some(Value::String(m)) if m == "chatgpt" => chatgpt(),
        Some(_) => return Err("지원하지 않는 Codex 로그인 방식이에요".into()), // 다른 방식·문자열이 아닌 값
    };
    found.ok_or_else(|| "지금 Codex에 로그인돼 있지 않거나 로그인 정보가 온전하지 않아요. 먼저 codex login으로 로그인해 주세요".into())
}

struct Login {
    id: Ident,
    auth: Value,
}

fn current_login(home: &Path) -> Result<Login, String> {
    if let Some(p) = store_mode_problem(home) {
        return Err(p);
    }
    let auth = read_json(&home.join("auth.json")).map_err(|_| "Codex 로그인 파일(auth.json)을 읽지 못했어요. 먼저 codex login으로 로그인해 주세요".to_string())?;
    Ok(Login { id: identify(&auth)?, auth })
}

/// 지금 로그인한 계정(로그인돼 있지 않으면 None).
fn current_ident(home: &Path) -> Option<Ident> {
    current_login(home).ok().map(|l| l.id)
}

/// Codex 계정 보관소(`<데이터 폴더>/codex-accounts`).
pub struct CodexVault(pub PathBuf);

impl CodexVault {
    fn scope_dir(&self, scope: &str) -> PathBuf {
        self.0.join(sanitize(scope))
    }

    fn file(&self, scope: &str, key: &str) -> PathBuf {
        self.scope_dir(scope).join(format!("acct-{}.json", sanitize(key)))
    }

    fn save(&self, scope: &str, login: &Login) -> Result<(), String> {
        std::fs::create_dir_all(self.scope_dir(scope)).map_err(|e| format!("보관 폴더를 만들지 못했어요: {e}"))?;
        let path = self.file(scope, &login.id.key);
        let registered = read_json(&path).ok().and_then(|e| e["registeredMs"].as_u64()).unwrap_or_else(acct_switch::now_ms);
        let mut m = Map::new();
        m.insert("id".into(), login.id.key.clone().into());
        m.insert("label".into(), login.id.label.clone().into());
        m.insert("auth".into(), login.auth.clone());
        m.insert("registeredMs".into(), registered.into());
        write_json(&path, &Value::Object(m))
    }

    /// 지금 로그인한 계정을 보관한다. 돌려주는 값은 화면용 이름.
    pub fn register_current(&self, scope: &str, home: &Path) -> Result<String, String> {
        let _one = VAULT_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let login = current_login(home)?;
        self.save(scope, &login)?;
        Ok(login.id.label)
    }

    /// 이 범위에 보관된 계정: (키, 화면용 이름), 이름 순.
    pub fn list(&self, scope: &str) -> Vec<(String, String)> {
        let Ok(rd) = std::fs::read_dir(self.scope_dir(scope)) else { return Vec::new() };
        let mut all: Vec<(String, String)> = rd
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("acct-"))
            .filter_map(|e| {
                let v = read_json(&e.path()).ok()?;
                Some((v["id"].as_str()?.to_string(), v["label"].as_str().unwrap_or("?").to_string()))
            })
            .collect();
        all.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        all
    }

    /// 자동 전환 후보 판단·실행 전 확인용: (보관 로그인을 쓸 수 있는가, 등록 시각 ms).
    pub fn candidate_info(&self, scope: &str, key: &str) -> Option<(bool, u64)> {
        let e = read_json(&self.file(scope, key)).ok()?;
        Some((identify(&e["auth"]).is_ok_and(|i| i.key == key), e["registeredMs"].as_u64().unwrap_or(0)))
    }

    fn backup(&self, scope: &str, auth_path: &Path) -> Result<PathBuf, String> {
        let root = self.0.join("backup").join(sanitize(scope));
        let dir = root.join(acct_switch::now_ms().to_string());
        std::fs::create_dir_all(&dir).map_err(|e| format!("백업 폴더를 만들지 못했어요: {e}"))?;
        std::fs::copy(auth_path, dir.join("auth.json")).map_err(|e| format!("백업 실패: {e}"))?;
        Ok(dir)
    }

    /// 바꿀 수 있는지 미리 확인한다(세션을 멈추기 전에 부른다). 저장 방식·대상 항목·현재 로그인 형식을 본다.
    /// 현재 파일이 있는데 형식을 알 수 없으면(지원하지 않는 방식·일부 손상) 바꾸지 않는다: 다시 보관할 수 없어 백업이 밀려나면 잃는다.
    /// 파일이 없을 때만 로그아웃으로 본다.
    fn check(&self, scope: &str, home: &Path, target: &str) -> Result<(Value, Option<Login>), String> {
        if let Some(p) = store_mode_problem(home) {
            return Err(p);
        }
        let saved = read_json(&self.file(scope, target))
            .map_err(|_| "보관된 계정이 아니에요. 먼저 그 계정으로 로그인해 '현재 계정 등록'을 해 주세요".to_string())?;
        let auth = saved["auth"].clone();
        if identify(&auth).ok().is_none_or(|i| i.key != target) {
            return Err("보관된 계정 정보가 손상됐어요. 다시 등록해 주세요".into());
        }
        let path = home.join("auth.json");
        let exists = path.try_exists().map_err(|e| format!("auth.json 확인 실패: {e}"))?;
        let cur = if exists {
            let v = read_json(&path)?;
            let id = identify(&v).map_err(|_| "지금 로그인 정보의 형식을 알 수 없어 바꾸지 않았어요(바꾸면 되돌릴 수 없어요). codex logout 뒤 다시 시도해 주세요".to_string())?;
            Some(Login { id, auth: v })
        } else {
            None
        };
        Ok((auth, cur))
    }

    /// 보관한 `target`(키) 계정으로 현재 로그인을 바꾼다. 바꾸기 전에 현재 로그인을 다시 보관하고(토큰 갱신 반영) 원본을 백업한다.
    /// 쓰기는 새로 만든 임시 파일을 바꿔 끼우는 방식이라 실패하면 원본이 그대로 남는다. 이미 그 계정이면 아무것도 하지 않는다.
    /// **이 폴더를 쓰는 Codex가 모두 멈춘 뒤에만 부를 것.**
    pub fn switch_to(&self, scope: &str, home: &Path, target: &str) -> Result<(), String> {
        let _one = VAULT_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (auth, cur) = self.check(scope, home, target)?;
        if cur.as_ref().is_some_and(|c| c.id.key == target) {
            return Ok(());
        }
        let path = home.join("auth.json");
        let backup = match &cur {
            Some(cur) => {
                let b = self.backup(scope, &path)?;
                self.save(scope, cur)?;
                Some(b)
            }
            None => None,
        };
        write_json(&path, &auth)?;
        // 정리는 교체가 성공한 뒤에만, 이번 백업은 빼고.
        if let Some(b) = backup
            && let Some(root) = b.parent()
        {
            acct_switch::prune_backups(root, &b);
        }
        Ok(())
    }
}

/// Windows Codex 폴더: Lmux가 띄우는 Codex와 같은 규칙(`CODEX_HOME`, 없으면 `%USERPROFILE%\.codex`).
pub(crate) fn windows_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|p| Path::new(&p).join(".codex")))
}

/// 범위 → Codex 폴더. WSL은 계정 목록(60초마다 갱신)에서 사용자가 하나인 배포판만.
fn homes(app: &AppHandle) -> Vec<(String, PathBuf)> {
    let mut all: Vec<(String, PathBuf)> = windows_home().filter(|h| h.is_dir()).map(|h| ("default".to_string(), h)).into_iter().collect();
    let registry: State<'_, Mutex<AccountRegistry>> = app.state();
    all.extend(g(&registry).wsl_codex_dirs());
    all
}

fn home(app: &AppHandle, scope: &str) -> Option<PathBuf> {
    homes(app).into_iter().find(|(k, _)| k == scope).map(|(_, h)| h)
}

/// WSL 폴더가 그 배포판 기본 사용자의 Codex 폴더(`${CODEX_HOME:-$HOME/.codex}`)와 같은지 확인한다.
/// 다른 사용자의 폴더이거나 확인하지 못하면 막는다(다른 사람의 로그인을 바꾸지 않게). Windows 폴더는 그대로 통과.
fn same_wsl_user(home: &Path) -> Result<(), String> {
    let Some((distro, linux)) = acct_switch::wsl_linux_path(home) else { return Ok(()) };
    let script = r#"printf %s "${CODEX_HOME:-$HOME/.codex}""#.to_string();
    let actual = crate::wsl_tmux::exec(&distro, "sh", &["-c".to_string(), script], None).map_err(|e| format!("WSL 사용자를 확인하지 못했어요: {e}"))?;
    if actual.trim().trim_end_matches('/') == linux.trim_end_matches('/') {
        Ok(())
    } else {
        Err("이 WSL의 기본 사용자가 쓰는 Codex 폴더가 Lmux가 찾은 폴더와 달라 전환할 수 없어요".into())
    }
}

fn data_dir(app: &AppHandle) -> PathBuf {
    app.state::<VaultDir>().0.with_file_name("codex-accounts")
}

fn vault(app: &AppHandle) -> CodexVault {
    CodexVault(data_dir(app))
}

/// 범위의 Codex 세션 ID(돌고 있지 않은 것도 포함).
fn scope_sessions(app: &AppHandle, scope: &str) -> Vec<String> {
    let workspace: Shared<'_> = app.state();
    let Ok(ws) = lock(&workspace) else { return Vec::new() };
    ws.store
        .state()
        .sessions
        .iter()
        .filter(|s| s.agent == Agent::Codex && rates::key_for_shell(&s.shell) == scope)
        .map(|s| s.id.clone())
        .collect()
}

/// 이 Codex 세션이 지금 확실히 쉬는가. 돌고 있지 않으면 true(pane은 `unclear_panes`가 본다). 셋을 모두 요구한다:
/// 화면이 명시적으로 입력 대기(Idle), 최근 `QUIET_MS` 동안 출력 없음(방금 제출한 지시가 작업 표시 전이라 이전 화면이 남은 경우),
/// 입력줄에 사람이 쓰다 만 글 없음. 화면을 읽지 못하거나 작업 중·승인 대기·판단 불가면 false.
fn codex_idle(app: &AppHandle, id: &str) -> bool {
    use crate::control::state::{AgentState, codex_screen_state};
    let sessions: State<'_, crate::session::Sessions> = app.state();
    let Some(run) = sessions.running(id) else { return true };
    let quiet = sessions.activity(id).is_ok_and(|a| a.run == run && a.idle_ms >= crate::claude_switch::QUIET_MS);
    quiet
        && sessions.snapshot(id).is_ok_and(|snap| {
            snap.run == run
                && codex_screen_state(&crate::control::screen::render(&snap.bytes, snap.cols, snap.rows, 60)) == AgentState::Idle
                && !has_draft(&snap.bytes, snap.cols, snap.rows)
        })
}

/// 맨 아래 입력줄(`›`)에 사람이 쓴 글이 있는가. Codex는 빈 입력줄의 안내 문구(`Ask Codex to do anything` 등)를
/// 흐리게(dim) 그리므로, 표식 뒤에 흐리지 않은 글자가 하나라도 있으면 쓰다 만 글로 본다. 입력줄을 못 찾으면 true(안전 쪽).
fn has_draft(bytes: &[u8], cols: u16, rows: u16) -> bool {
    let (rows, cols) = (rows.max(1), cols.max(2));
    let nz = |n: u16| std::num::NonZeroU16::new(n).unwrap_or(std::num::NonZeroU16::MIN);
    let mut parser = vt100::Parser::new(nz(rows), nz(cols), 0);
    parser.process(bytes);
    let screen = parser.screen();
    for row in (0..rows).rev() {
        let cells: Vec<vt100::Cell> = (0..cols).filter_map(|c| screen.cell(row, c).cloned()).collect();
        let Some(mark) = cells.iter().position(|c| c.contents() == "›") else { continue };
        if cells[..mark].iter().any(|c| !c.contents().trim().is_empty()) {
            continue; // 줄 머리가 아닌 `›`(본문 속 글자)
        }
        let rest: Vec<&vt100::Cell> = cells[mark + 1..].iter().filter(|c| !c.contents().trim().is_empty()).collect();
        // 번호 선택 메뉴(`› 1. Yes`)는 입력줄이 아니다(그 화면은 Idle이 아니어서 여기 오지 않는다).
        return rest.iter().any(|c| !c.dim());
    }
    true
}

/// 범위의 Codex가 모두 쉬는가: 화면 판독 상태(`live`)가 작업 중이 아니고, 지금 화면이 명시적으로 쉬는 중이다.
fn all_codex_idle(app: &AppHandle, ids: &[String]) -> bool {
    let states: Vec<acct_switch::Idle> = states_of(app, ids.to_vec()).into_iter().map(|(_, s)| s).collect();
    !states.contains(&acct_switch::Idle::Busy) && ids.iter().all(|id| codex_idle(app, id))
}

/// 계정을 바꾸는 사이에는 그 범위의 Codex 세션을 시작하지 않는다(`start_session`이 세션 잠금을 쥔 채 부른다).
pub fn blocks_start(workspace: &Shared<'_>, id: &str) -> bool {
    let shell = lock(workspace).ok().and_then(|ws| {
        ws.store.state().sessions.iter().find(|s| s.id == id && s.agent == Agent::Codex).map(|s| s.shell.clone())
    });
    shell.is_some_and(|sh| PENDING.is_swapping(&rates::key_for_shell(&sh)))
}

fn changed(app: &AppHandle) {
    let _ = app.emit("codex-switch-changed", ());
}

fn notify(app: &AppHandle, message: String) {
    let _ = app.emit("claude-switch-done", message);
    changed(app);
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexSwitchInfo {
    scope: String,
    /// 지금 계정의 키(보관 키와 같은 지문).
    current: Option<String>,
    saved: Vec<String>,
    /// 키 → 화면용 이름(가림).
    labels: HashMap<String, String>,
    pending: Option<String>,
    sessions: usize,
    switching: bool,
    waiting: usize,
    /// 이 위치에서는 전환할 수 없는 이유(로그인을 keyring에 저장하는 설정 등).
    blocked: Option<String>,
}

#[tauri::command(async)]
pub fn codex_switch_list(app: AppHandle) -> Vec<CodexSwitchInfo> {
    app.state::<crate::account::ClaudeDirs>().wait_scan();
    let plans = g(&PENDING.plans).clone();
    let v = vault(&app);
    homes(&app)
        .into_iter()
        .map(|(scope, home)| {
            let all = scope_sessions(&app, &scope);
            let unclear = if plans.contains_key(&scope) { unclear_panes(&app, &all) } else { 0 };
            let now = states_of(&app, all);
            let saved = v.list(&scope);
            let current = current_ident(&home);
            let mut labels: HashMap<String, String> = saved.iter().cloned().collect();
            if let Some(c) = &current {
                labels.insert(c.key.clone(), c.label.clone());
            }
            CodexSwitchInfo {
                current: current.map(|c| c.key),
                saved: saved.into_iter().map(|(k, _)| k).collect(),
                labels,
                pending: plans.get(&scope).cloned(),
                sessions: now.len(),
                switching: g(&PENDING.running).contains(&scope),
                waiting: now.iter().filter(|(_, s)| !matches!(s, acct_switch::Idle::Done | acct_switch::Idle::Fresh)).count() + unclear,
                blocked: store_mode_problem(&home),
                scope,
            }
        })
        .collect()
}

/// 지금 로그인한 Codex 계정을 이 PC에 보관한다.
#[tauri::command(async)]
pub fn codex_switch_register(app: AppHandle, scope: String) -> Result<String, String> {
    let home = home(&app, &scope).ok_or("이 위치의 Codex 폴더를 하나로 정할 수 없어요")?;
    same_wsl_user(&home)?;
    let label = vault(&app).register_current(&scope, &home)?;
    changed(&app);
    Ok(label)
}

/// 전환을 예약한다(`now`면 기다리지 않고 바로). `email`은 계정 키(Claude 전환과 같은 이름).
#[tauri::command(async)]
pub fn codex_switch_request(app: AppHandle, scope: String, email: String, now: Option<bool>) -> Result<(), String> {
    let home = home(&app, &scope).ok_or("알 수 없는 위치예요")?;
    if let Some(p) = store_mode_problem(&home) {
        return Err(p);
    }
    if current_ident(&home).is_some_and(|c| c.key == email) {
        return Err("이미 그 계정으로 로그인돼 있어요".into());
    }
    if !vault(&app).list(&scope).iter().any(|(k, _)| *k == email) {
        return Err("보관된 계정이 아니에요".into());
    }
    if g(&PENDING.running).contains(&scope) {
        return Err("지금 계정을 바꾸는 중이에요".into());
    }
    if now == Some(true) {
        let Some(running) = Flag::try_set(&PENDING.running, &scope) else {
            return Err("지금 계정을 바꾸는 중이에요".into());
        };
        // 실행 표시를 한 뒤에 본다. 그 뒤에 시작하는 봇은 전환이 끝나기를 기다린다.
        if bot_busy(&app, &scope) {
            return Err(crate::chat::BUSY.into());
        }
        remove_plan(&PENDING, "codex", &scope);
        changed(&app);
        let message = run(&app, &scope, &email, true);
        drop(running);
        if let Some(m) = message {
            notify(&app, m);
        }
        return Ok(());
    }
    {
        // 사용자 예약은 자동 예약 표시를 지우고 같은 잠금 안에서 넣는다(Claude와 같게).
        let mut plans = g(&PENDING.plans);
        crate::claude_switch::forget_auto_plan("codex", &scope);
        plans.insert(scope, email);
    }
    changed(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn codex_switch_cancel(app: AppHandle, scope: String) -> Result<(), String> {
    cancel_plan(&PENDING, "codex", &scope)?;
    changed(&app);
    Ok(())
}

/// 이 범위의 현재 Codex 계정 한도(계정이 바뀐 뒤 남은 이전 계정의 기록은 뺀다: `login_since`).
fn codex_limits(app: &AppHandle, scope: &str, home: &Path, current: &str) -> Option<rates::RateLimits> {
    let since = login_since(app, scope, current);
    crate::identity::codex_rate_limits(home).filter(|r| r.updated_ms > since).map(|r| rates::fresh(r, crate::usage::now_ms()))
}

/// 채팅의 Codex 봇이 이 로그인으로 답하고 있는지.
/// 전환을 실행하는 중인지(채팅의 봇이 시작하기 전에 본다).
pub fn is_running(scope: &str) -> bool {
    PENDING.is_running(scope)
}

fn bot_busy(app: &AppHandle, scope: &str) -> bool {
    crate::chat::busy(app, crate::chat::BotAgent::Codex, scope)
}

/// 예약된 전환 중 실행할 수 있는 것을 실행한다(`claude_switch::tick`이 2초마다 부른다).
/// Codex는 화면 글자로 상태를 읽으므로(판독이 늦거나 틀릴 수 있다) 출력이 모두 조용할 때만 바꾼다.
pub fn tick(app: &AppHandle) {
    let plans: Vec<(String, String)> = g(&PENDING.plans).iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    for (scope, key) in plans {
        if g(&PENDING.running).contains(&scope) {
            continue;
        }
        let Some(home) = home(app, &scope) else { continue };
        let current = current_ident(&home);
        // 예약 중에 직접 그 계정으로 로그인했으면 세션을 건드리지 않고 예약만 지운다.
        if current.as_ref().is_some_and(|c| c.key == key) {
            if remove_plan_if(&PENDING, "codex", &scope, &key) {
                notify(app, "그 Codex 계정으로 이미 로그인돼 있어 예약을 지웠어요".into());
            }
            continue;
        }
        let ids = scope_sessions(app, &scope);
        if !all_codex_idle(app, &ids) || bot_busy(app, &scope) {
            continue;
        }
        let auto = auto_plan("codex", &scope, &key);
        if let Some(plan) = &auto {
            let settings = auto_settings(app).unwrap_or_default();
            let usable = vault(app).candidate_info(&scope, &key).is_some_and(|i| i.0);
            let paused = settings.auto_switch_paused.contains(&paused_key("codex", &scope, &key));
            let cur = current.as_ref().map(|c| c.key.as_str());
            let limits = cur.and_then(|c| codex_limits(app, &scope, &home, c));
            let target_used = g(&SEEN).iter().find(|(k, _)| *k == key).and_then(|(_, r)| rates::peak(&rates::fresh(r.clone(), crate::usage::now_ms())));
            if let Err(why) = auto_still_valid(settings.auto_switch_codex, paused, usable, cur, plan, limits.as_ref(), target_used) {
                drop_auto_plan(app, &PENDING, "codex", &scope, &key, why);
                changed(app);
                continue;
            }
        }
        let Some(_running) = claim(&PENDING, &scope, &key) else { continue };
        if bot_busy(app, &scope) {
            continue; // 그 사이 봇이 답하기 시작했다. 다음에 다시 본다.
        }
        changed(app);
        let done = run(app, &scope, &key, false);
        if done.is_some() {
            remove_plan_if(&PENDING, "codex", &scope, &key);
        }
        drop(_running);
        if let Some(message) = done {
            if auto.is_some() {
                auto_notice(app, message); // 자동 전환은 결과도 PC 알림으로(이름은 이미 가려져 있다)
                changed(app);
            } else {
                notify(app, message);
            }
        }
    }
}

/// 범위마다 지금 로그인한 계정과 그 계정을 처음 본 시각(ms). 그 전의 사용량 기록은 이전 계정의 것일 수 있어 쓰지 않는다.
/// 앱을 다시 켜도 유지되게 `<codex-accounts>/login-since.json`에 둔다. 처음 보는 계정은 지금부터 센다(보수적).
fn login_since(app: &AppHandle, scope: &str, current: &str) -> u64 {
    static LOCK: Mutex<()> = Mutex::new(());
    let _one = g(&LOCK);
    let path = data_dir(app).join("login-since.json");
    let mut all = read_json(&path).unwrap_or_else(|_| json!({}));
    if let Some(since) = all[scope]["sinceMs"].as_u64().filter(|_| all[scope]["id"].as_str() == Some(current)) {
        return since;
    }
    let now = acct_switch::now_ms();
    if let Some(o) = all.as_object_mut() {
        o.insert(scope.to_string(), json!({"id": current, "sinceMs": now}));
        let _ = std::fs::create_dir_all(data_dir(app));
        let _ = write_json(&path, &all);
    }
    now
}

/// 대화가 모두 쉬는 범위에서 전환을 실행하고 결과 문구를 돌려준다. 아직 쉬지 않으면 None(예약은 그대로).
/// 예약 전환(`!force`)은 중계가 끊긴 채 살아 있거나 상태를 알 수 없는 pane이 있으면 기다리고,
/// 세션마다 멈추기 직전에 그 사이 새 일을 시작하지 않았는지 다시 본다(바뀌었으면 멈춘 것을 다시 열고 예약을 유지한다).
fn run(app: &AppHandle, scope: &str, key: &str, force: bool) -> Option<String> {
    let Some(home) = home(app, scope) else { return Some("Codex 폴더를 찾지 못해 계정을 바꾸지 못했어요".into()) };
    let v = vault(app);
    let label = v.list(scope).into_iter().find(|(k, _)| k == key).map_or_else(|| "?".into(), |(_, l)| l);
    // 멈추기 전에 바꿀 수 있는지 먼저 확인한다(손상·형식 불명·keyring·다른 WSL 사용자면 아무것도 멈추지 않는다).
    if let Err(e) = v.check(scope, &home, key).and_then(|_| same_wsl_user(&home)) {
        return Some(format!("Codex 계정을 바꾸지 못했어요: {e}"));
    }
    // 목록을 잡기 전에 그 범위의 Codex 세션 시작을 막고, 확인을 통과해 시작 중인 세션은 등록을 마치게 한다.
    let swap_flag = Flag::set(&PENDING.swapping, scope);
    let all = scope_sessions(app, scope);
    wait_for_starts(&all);
    // 쉬는지 판단하기 **전에** 기준을 잡는다(그 뒤 새 출력·실행 변경·중계 끊김은 멈추기 직전에 '바뀜'으로 걸린다).
    let base = baseline(app, &all);
    if !force && (!all_codex_idle(app, &all) || unclear_panes(app, &all) > 0) {
        return None;
    }
    let still_idle = |id: &str| codex_idle(app, id) && !states_of(app, vec![id.to_string()]).iter().any(|(_, s)| *s == acct_switch::Idle::Busy);
    let guard: Guard<'_> = (!force).then_some((&base, &still_idle));
    let (stopped, ids) = stop_all(app, &all, guard);
    let swapped = match stopped {
        Stopped::Done => v.switch_to(scope, &home, key),
        Stopped::Changed => {
            drop(swap_flag);
            if let Some(m) = restore(app, &ids, None) {
                notify(app, m);
            }
            return None; // 예약은 그대로
        }
        Stopped::Failed(e) => {
            drop(swap_flag);
            return restore(app, &ids, Some(&e));
        }
    };
    let perm_note = swapped.as_ref().ok().and_then(|()| acct_switch::wsl_owner_only(&[home.join("auth.json")]).err());
    if swapped.is_ok() {
        login_since(app, scope, key);
    }
    drop(swap_flag);
    // 기록이 없는 대화 ID는 `start_session`이 지우고 새 대화로 연다.
    let (failed, first_error) = reopen(app, &ids);
    let n = ids.len();
    let mut notes: Vec<String> = perm_note.into_iter().collect();
    if let Some(e) = first_error {
        notes.push(format!("다시 열지 못한 {failed}개는 사이드바에서 직접 열어 주세요: {e}"));
    }
    let tail = if notes.is_empty() { String::new() } else { format!(" ({})", notes.join(", ")) };
    Some(match swapped {
        Ok(()) => format!("Codex {label} 계정으로 전환했어요. 세션 {n}개 중 {}개를 다시 열었어요{tail}", n - failed),
        Err(e) => format!("Codex 계정을 바꾸지 못했어요(원래 계정 그대로 {}개를 다시 열었어요): {e}{tail}", n - failed),
    })
}

/// Codex 계정별로 마지막에 본 한도(현재 계정일 때 세션 기록에서 읽은 값). 다른 계정 후보의 순서를 정할 때 쓴다(메모리에만).
static SEEN: Mutex<Vec<(String, rates::RateLimits)>> = Mutex::new(Vec::new());

/// 켜져 있으면, 현재 Codex 계정이 한도(100%)에 닿은 범위마다 다음 계정으로 전환을 예약한다.
pub fn auto_tick(app: &AppHandle) {
    let Some(settings) = auto_settings(app).filter(|s| s.auto_switch_codex) else { return };
    let now = crate::usage::now_ms();
    let v = vault(app);
    for (scope, home) in homes(app) {
        if g(&PENDING.plans).contains_key(&scope) || g(&PENDING.running).contains(&scope) || store_mode_problem(&home).is_some() {
            continue;
        }
        let Some(current) = current_ident(&home) else { continue };
        let limits = codex_limits(app, &scope, &home, &current.key);
        if let Some(l) = &limits {
            let mut seen = g(&SEEN);
            seen.retain(|(id, _)| *id != current.key);
            seen.push((current.key.clone(), l.clone()));
        }
        let seen = g(&SEEN).clone();
        let saved = v.list(&scope);
        let cands: Vec<rates::Candidate> = saved
            .iter()
            .filter_map(|(id, _)| {
                let (usable, registered_ms) = v.candidate_info(&scope, id)?;
                let used = seen.iter().find(|(s, _)| s == id).map(|(_, r)| rates::fresh(r.clone(), now)).as_ref().and_then(rates::peak);
                let paused = settings.auto_switch_paused.contains(&paused_key("codex", &scope, id));
                Some(rates::Candidate { id: id.clone(), used, registered_ms, usable, paused })
            })
            .collect();
        let place = place(&scope);
        let label_of = |k: &str| saved.iter().find(|(id, _)| id == k).map_or("?", |(_, l)| l.as_str()).to_string();
        let who = &current.label;
        let Some(step) = crate::claude_switch::auto_step(app, &format!("codex|{scope}"), &current.key, limits.as_ref(), &cands) else { continue };
        match step {
            rates::AutoStep::Stay => {}
            rates::AutoStep::NoCandidate => {
                auto_notice(app, format!("{place} Codex {who} 계정이 한도에 닿았지만 바꿀 수 있는 보관 계정이 없어요"));
            }
            rates::AutoStep::Switch(next) => {
                if insert_auto_plan(&PENDING, "codex", &scope, AutoPlan { from: current.key.clone(), target: next.clone() }) {
                    changed(app);
                    let to = label_of(&next);
                    auto_notice(app, format!("{place} Codex {who} 계정이 한도에 닿아 {to} 계정으로 전환을 예약했어요. 대화가 모두 쉬면 바뀌어요"));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "SECRET-ACCESS-xyz";

    fn jwt(claims: &str) -> String {
        let b = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims);
        format!("h.{b}.sig")
    }

    fn chatgpt_with(email: &str, access: &str, account: &str) -> Value {
        json!({"auth_mode": "chatgpt", "OPENAI_API_KEY": null, "tokens": {"id_token": jwt(&format!(r#"{{"email":"{email}"}}"#)), "access_token": access, "refresh_token": format!("r-{access}"), "account_id": account}, "last_refresh": "2026-01-01T00:00:00Z"})
    }

    fn chatgpt(email: &str, access: &str) -> Value {
        chatgpt_with(email, access, "acc")
    }

    fn key_of(auth: &Value) -> String {
        identify(auth).unwrap().key
    }

    fn home_with(auth: &Value) -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join(".codex");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("auth.json"), auth.to_string()).unwrap();
        (tmp, home)
    }

    #[test]
    fn a_draft_in_the_input_line_is_told_apart_from_the_dim_placeholder() {
        // 실제 Codex(WSL tmux) 화면: 빈 입력줄의 안내 문구는 흐리게 그려져 쓰다 만 글이 아니다.
        let real = include_bytes!("control/testdata/codex-0174-tmux-attach.bin");
        assert!(!has_draft(real, 107, 40));
        // 같은 화면에서 사람이 글을 치면(흐리지 않은 글자) 쓰다 만 글이다.
        let mut typed = real.to_vec();
        typed.extend_from_slice("\x1b[2J\x1b[1;1H\u{203a} \x1b[m고쳐 줘\r\n  ? for shortcuts".as_bytes());
        assert!(has_draft(&typed, 107, 40));
        let placeholder = "\x1b[2J\x1b[1;1H\u{203a} \x1b[2mAsk Codex to do anything\x1b[m\r\n  ? for shortcuts".as_bytes();
        assert!(!has_draft(placeholder, 80, 10));
        assert!(has_draft(b"no prompt here", 80, 10), "입력줄을 못 찾으면 쓰다 만 글이 있는 것으로 본다");
    }

    #[test]
    fn logins_get_a_fingerprint_key_and_a_masked_label_and_mismatched_or_empty_ones_are_refused() {
        let a = identify(&chatgpt("Me@X.com", "a")).unwrap();
        assert_eq!(a.label, "me***@x.com");
        assert_eq!(a.key.len(), 24);
        assert!(!a.key.contains("me"));
        // 같은 이메일이라도 계정 ID가 다르면 다른 계정, 토큰이 갱신돼도 같은 계정.
        assert_ne!(a.key, key_of(&chatgpt_with("me@x.com", "a", "team")));
        assert_eq!(a.key, key_of(&chatgpt("me@x.com", "refreshed")));
        // 끝 4자리가 같은 서로 다른 API 키는 다른 키, 화면 이름은 같아도 된다.
        let k1 = identify(&json!({"auth_mode": "apikey", "OPENAI_API_KEY": "sk-proj-aaaa1234"})).unwrap();
        let k2 = identify(&json!({"auth_mode": "apikey", "OPENAI_API_KEY": "sk-proj-bbbb1234"})).unwrap();
        assert_eq!((k1.label.as_str(), k2.label.as_str()), ("API 키 …1234", "API 키 …1234"));
        assert_ne!(k1.key, k2.key);
        assert!(!k1.key.contains("aaaa"));
        // 옛 형식(방식 표시 없음)은 토큰 → 키 순서로 본다.
        assert_eq!(identify(&json!({"OPENAI_API_KEY": "sk-proj-aaaa1234"})).unwrap().key, k1.key);
        // 방식과 값이 어긋남·빈 값·알 수 없는 방식·이메일 없는 토큰은 거절.
        let mut stale_oauth = chatgpt("a@x.com", "t");
        stale_oauth["auth_mode"] = "apikey".into();
        stale_oauth["OPENAI_API_KEY"] = "".into();
        for bad in [
            json!({}),
            stale_oauth,
            json!({"auth_mode": "chatgpt", "OPENAI_API_KEY": "sk-proj-aaaa1234"}),
            json!({"auth_mode": "agentIdentity", "OPENAI_API_KEY": "sk-proj-aaaa1234"}),
            json!({"auth_mode": null, "OPENAI_API_KEY": "sk-proj-aaaa1234"}),
            json!({"auth_mode": 1, "OPENAI_API_KEY": "sk-proj-aaaa1234"}),
            json!({"tokens": {"id_token": jwt(r#"{"email":"a@x.com"}"#), "access_token": "", "refresh_token": "r"}}),
            json!({"tokens": {"id_token": "not-a-jwt", "access_token": "a", "refresh_token": "r"}}),
        ] {
            assert!(identify(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_store_setting_is_read_with_a_toml_parser_and_blocks_when_unsure() {
        let file = |t: &str| store_mode_in(t);
        assert_eq!(file(""), None);
        assert_eq!(file("model = \"x\"\ncli_auth_credentials_store = \"file\" # 기본\n[t]\nx=1"), None);
        assert_eq!(file("cli_auth_credentials_store = 'keyring'").as_deref(), Some("keyring"));
        assert_eq!(file("\"cli_auth_credentials_store\" = \"keyring\"").as_deref(), Some("keyring"), "따옴표 키");
        assert_eq!(file("\"cli_auth_\\u0063redentials_store\" = \"keyring\"").as_deref(), Some("keyring"), "이스케이프된 키");
        assert_eq!(file("[profiles.p]\ncli_auth_credentials_store = \"auto\"").as_deref(), Some("auto"), "표 안의 설정도 막는다");
        assert_eq!(file("[profiles.p]\ncli_auth_credentials_store = \"file\""), None);
        assert!(file("cli_auth_credentials_store = 1").is_some(), "문자열이 아닌 값");
        assert!(file("cli_auth_credentials_store = file").is_some(), "해석 실패");
        assert!(file("a = \"x\"\na = \"y\"").is_some(), "중복 키도 해석 실패");
    }

    #[test]
    fn a_keyring_store_blocks_register_and_switch() {
        let (_t, home) = home_with(&chatgpt("a@x.com", "ta"));
        assert_eq!(store_mode_problem(&home), None);
        let v = CodexVault(home.parent().unwrap().join("vault"));
        v.register_current("default", &home).unwrap();
        std::fs::write(home.join("auth.json"), chatgpt("b@x.com", "tb").to_string()).unwrap();
        std::fs::write(home.join("config.toml"), "\"cli_auth_credentials_store\" = \"keyring\"\n").unwrap();
        let p = store_mode_problem(&home).unwrap();
        assert!(p.contains("keyring") && p.contains("\"file\""), "{p}");
        assert!(v.register_current("default", &home).is_err());
        assert!(v.switch_to("default", &home, &key_of(&chatgpt("a@x.com", "x"))).unwrap_err().contains("keyring"));
        assert_eq!(read_json(&home.join("auth.json")).unwrap()["tokens"]["access_token"], "tb");
    }

    #[test]
    fn switching_swaps_auth_json_saves_the_latest_old_login_and_keeps_three_backups() {
        let (tmp, home) = home_with(&chatgpt("a@x.com", "ta"));
        let v = CodexVault(tmp.path().join("vault"));
        let (a, k) = (key_of(&chatgpt("a@x.com", "x")), key_of(&json!({"OPENAI_API_KEY": "sk-zzzz9999"})));
        assert_eq!(v.register_current("default", &home).unwrap(), "a***@x.com");
        std::fs::write(home.join("auth.json"), json!({"auth_mode": "apikey", "OPENAI_API_KEY": "sk-zzzz9999"}).to_string()).unwrap();
        assert_eq!(v.register_current("default", &home).unwrap(), "API 키 …9999");
        assert_eq!(v.list("default"), [(k.clone(), "API 키 …9999".to_string()), (a.clone(), "a***@x.com".to_string())]);
        assert!(v.list("wsl:U").is_empty());
        v.switch_to("default", &home, &a).unwrap();
        assert_eq!(read_json(&home.join("auth.json")).unwrap()["tokens"]["access_token"], "ta");
        std::fs::write(home.join("auth.json"), chatgpt("a@x.com", "refreshed").to_string()).unwrap();
        v.switch_to("default", &home, &k).unwrap();
        assert_eq!(read_json(&home.join("auth.json")).unwrap()["OPENAI_API_KEY"], "sk-zzzz9999");
        v.switch_to("default", &home, &a).unwrap();
        assert_eq!(read_json(&home.join("auth.json")).unwrap()["tokens"]["access_token"], "refreshed");
        v.switch_to("default", &home, &a).unwrap(); // 같은 계정이면 그대로
        std::fs::create_dir_all(tmp.path().join("vault/backup").join(sanitize("default")).join("my-restore")).unwrap();
        for _ in 0..3 {
            v.switch_to("default", &home, &k).unwrap();
            v.switch_to("default", &home, &a).unwrap();
        }
        let backups: Vec<String> = std::fs::read_dir(tmp.path().join("vault/backup").join(sanitize("default")))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        assert!(backups.contains(&"my-restore".to_string()), "직접 둔 폴더는 지우지 않는다");
        assert!(backups.len() <= 4, "{backups:?}");
        assert_eq!(std::fs::read_dir(&home).unwrap().count(), 1, "임시 파일이 남지 않는다");
    }

    #[test]
    fn an_unidentifiable_current_login_or_broken_target_stops_before_anything_changes() {
        let (tmp, home) = home_with(&chatgpt("a@x.com", "ta"));
        let v = CodexVault(tmp.path().join("vault"));
        v.register_current("default", &home).unwrap();
        std::fs::write(home.join("auth.json"), chatgpt("b@x.com", "tb").to_string()).unwrap();
        v.register_current("default", &home).unwrap();
        let (a, b) = (key_of(&chatgpt("a@x.com", "x")), key_of(&chatgpt("b@x.com", "x")));
        assert!(v.switch_to("default", &home, "nobody").is_err());
        // 읽을 수 없는 파일, 읽히지만 형식을 알 수 없는 로그인: 바꾸지 않는다(다시 보관할 수 없으니 잃게 된다).
        for odd in [b"{ not json".to_vec(), br#"{"auth_mode":"agentIdentity","agent":{"x":1}}"#.to_vec()] {
            std::fs::write(home.join("auth.json"), &odd).unwrap();
            let err = v.switch_to("default", &home, &a).unwrap_err();
            assert!(err.contains("auth.json") || err.contains("형식을 알 수 없어"), "{err}");
            assert_eq!(std::fs::read(home.join("auth.json")).unwrap(), odd);
        }
        // 손상된 보관 항목은 미리 확인에서 걸린다.
        let f = v.file("default", &b);
        let mut e = read_json(&f).unwrap();
        e["auth"]["tokens"]["access_token"] = "".into();
        write_json(&f, &e).unwrap();
        std::fs::write(home.join("auth.json"), chatgpt("a@x.com", "ta").to_string()).unwrap();
        assert!(v.check("default", &home, &b).err().unwrap().contains("손상"), "토큰이 든 값은 Debug로 찍지 않는다");
        assert_eq!(v.candidate_info("default", &b).map(|i| i.0), Some(false));
        assert_eq!(read_json(&home.join("auth.json")).unwrap()["tokens"]["access_token"], "ta");
    }

    #[test]
    fn a_logged_out_folder_can_be_switched_back() {
        let (tmp, home) = home_with(&chatgpt("a@x.com", SECRET));
        let v = CodexVault(tmp.path().join("vault"));
        v.register_current("..", &home).unwrap();
        let a = key_of(&chatgpt("a@x.com", "x"));
        let first = v.candidate_info("..", &a).unwrap();
        assert!(first.0 && first.1 > 0);
        std::fs::remove_file(home.join("auth.json")).unwrap(); // codex logout 뒤
        v.switch_to("..", &home, &a).unwrap();
        assert_eq!(read_json(&home.join("auth.json")).unwrap()["tokens"]["access_token"], SECRET);
        assert_eq!(v.candidate_info("..", &a).unwrap().1, first.1, "등록 시각 유지");
        assert!(v.scope_dir("..").starts_with(&v.0) && v.file("..", "../../x").starts_with(&v.0));
    }

    #[test]
    fn places_and_old_settings_files_without_auto_switch_fields() {
        assert_eq!(place("default"), "Windows");
        assert_eq!(place("wsl:Ubuntu"), "WSL Ubuntu");
        let mut value = serde_json::to_value(crate::store::Settings::default()).unwrap();
        let o = value.as_object_mut().unwrap();
        for k in ["autoSwitchClaude", "autoSwitchCodex", "autoSwitchPaused"] {
            assert!(o.remove(k).is_some(), "{k}");
        }
        let old: crate::store::Settings = serde_json::from_value(value).unwrap();
        assert!(!old.auto_switch_claude && !old.auto_switch_codex && old.auto_switch_paused.is_empty(), "기본은 꺼짐");
        assert_eq!(paused_key("codex", "wsl:U", "A@x.com"), "codex|wsl:U|a@x.com");
        assert!(same_wsl_user(Path::new(r"C:\Users\me\.codex")).is_ok(), "Windows 폴더는 확인하지 않는다");
    }
}
