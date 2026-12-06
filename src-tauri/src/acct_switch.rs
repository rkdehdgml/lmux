//! Claude 계정 전환: 로그인 정보(`claudeAiOauth`·`oauthAccount`)를 계정별로 이 PC에만 보관하고 현재 로그인과 바꿔 끼운다.
//! 토큰 값은 한 덩어리로 옮기기만 하고 읽거나 출력하지 않는다. 바꾸기 전에 원본을 백업한다.
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

const KEEP_BACKUPS: usize = 3;

/// 등록·전환이 같은 파일을 동시에 쓰지 않게 한다.
static VAULT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn exclusive() -> std::sync::MutexGuard<'static, ()> {
    VAULT_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 세션 하나의 Claude 상태(전환 가능 여부 판단용).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Idle {
    /// 응답이 끝났다.
    Done,
    /// 막 시작했고 아직 아무 일도 하지 않았다(훅이 시작은 알렸지만 상태는 없다).
    Fresh,
    /// 일하는 중이거나 승인을 기다리는 중.
    Busy,
    /// 아직 훅을 받지 못해 알 수 없다.
    Unknown,
}

/// 모든 대화가 끝났을 때만 전환한다(알 수 없는 세션도 기다린다).
pub fn all_idle(states: &[Idle]) -> bool {
    states.iter().all(|s| matches!(s, Idle::Done | Idle::Fresh))
}

/// 파일·폴더 이름: 바이트를 16진수로 쓴다(서로 다른 이메일·범위가 같은 이름이 되거나 `..`가 통과하는 일이 없다).
fn sanitize(s: &str) -> String {
    s.to_lowercase().bytes().map(|b| format!("{b:02x}")).collect()
}

fn read_json(path: &Path) -> Result<Value, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{} 읽기 실패: {e}", file_name(path)))?;
    serde_json::from_slice(&bytes).map_err(|_| format!("{} 형식 오류", file_name(path)))
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// 임시 파일에 쓴 뒤 바꿔 끼운다(쓰다 끊겨도 원본이 깨지지 않게).
fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("lmux-tmp-{}-{seq}", std::process::id()));
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, bytes).map_err(|e| {
        let _ = std::fs::remove_file(&tmp); // 토큰이 든 임시 파일을 남기지 않는다
        format!("{} 쓰기 실패: {e}", file_name(path))
    })?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{} 바꾸기 실패: {e}", file_name(path))
    })
}

/// 로그인 이메일이 들어 있는 `.claude.json`(설정 폴더 안, 또는 폴더 옆).
fn claude_json_path(config_dir: &Path) -> Result<PathBuf, String> {
    let mut candidates = vec![config_dir.join(".claude.json")];
    candidates.extend(config_dir.parent().map(|p| p.join(".claude.json")));
    candidates
        .into_iter()
        .find(|p| read_json(p).is_ok_and(|j| j["oauthAccount"]["emailAddress"].as_str().is_some_and(|e| !e.is_empty())))
        .ok_or_else(|| "로그인 정보를 찾지 못했어요".to_string())
}

/// 토큰이 둘 다 비어 있지 않은 로그인만 쓸 수 있다(로그아웃 뒤 남은 빈 껍데기는 등록·전환 대상이 아니다).
fn usable(oauth: &Value) -> bool {
    ["accessToken", "refreshToken"].iter().all(|k| oauth[*k].as_str().is_some_and(|t| !t.is_empty()))
}

struct Login {
    email: String,
    oauth: Value,
    account: Value,
}

fn current_login(config_dir: &Path) -> Result<Login, String> {
    let creds = read_json(&config_dir.join(".credentials.json"))?;
    let oauth = creds["claudeAiOauth"].clone();
    if !oauth.is_object() || !usable(&oauth) {
        return Err("지금 로그인돼 있지 않아요(인증 토큰이 비어 있어요). 먼저 로그인해 주세요".into());
    }
    let account = read_json(&claude_json_path(config_dir)?)?["oauthAccount"].clone();
    let email = account["emailAddress"].as_str().unwrap_or_default().to_lowercase();
    if email.is_empty() {
        return Err("로그인 이메일을 읽지 못했어요".into());
    }
    Ok(Login { email, oauth, account })
}

/// 계정 보관소(`<데이터 폴더>/claude-accounts`).
pub struct Vault(pub PathBuf);

impl Vault {
    fn scope_dir(&self, scope: &str) -> PathBuf {
        self.0.join(sanitize(scope))
    }

    fn file(&self, scope: &str, email: &str) -> PathBuf {
        self.scope_dir(scope).join(format!("acct-{}.json", sanitize(email)))
    }

    fn save(&self, scope: &str, login: &Login) -> Result<(), String> {
        let dir = self.scope_dir(scope);
        std::fs::create_dir_all(&dir).map_err(|e| format!("보관 폴더를 만들지 못했어요: {e}"))?;
        let mut m = Map::new();
        m.insert("email".into(), login.email.clone().into());
        m.insert("oauth".into(), login.oauth.clone());
        m.insert("account".into(), login.account.clone());
        write_json(&self.file(scope, &login.email), &Value::Object(m))
    }

    /// 지금 로그인한 계정을 보관한다. 돌려주는 값은 이메일.
    pub fn register_current(&self, scope: &str, config_dir: &Path) -> Result<String, String> {
        let _one_at_a_time = exclusive();
        let login = current_login(config_dir)?;
        self.save(scope, &login)?;
        Ok(login.email)
    }

    /// 이 범위(Windows 또는 WSL 배포판)에 보관된 계정 이메일.
    pub fn list(&self, scope: &str) -> Vec<String> {
        let Ok(rd) = std::fs::read_dir(self.scope_dir(scope)) else { return Vec::new() };
        let mut emails: Vec<String> = rd
            .flatten()
            .filter(|e| file_name(&e.path()).starts_with("acct-"))
            .filter_map(|e| read_json(&e.path()).ok()?["email"].as_str().map(str::to_string))
            .collect();
        emails.sort();
        emails
    }

    fn backup(&self, scope: &str, config_dir: &Path, json: &Path) -> Result<PathBuf, String> {
        let root = self.0.join("backup").join(sanitize(scope));
        let dir = root.join(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis()).to_string());
        std::fs::create_dir_all(&dir).map_err(|e| format!("백업 폴더를 만들지 못했어요: {e}"))?;
        // 로그아웃으로 인증 파일이 없을 수 있다(없으면 백업도 없다).
        if config_dir.join(".credentials.json").is_file() {
            std::fs::copy(config_dir.join(".credentials.json"), dir.join("credentials.json")).map_err(|e| format!("백업 실패: {e}"))?;
        }
        std::fs::copy(json, dir.join("claude.json")).map_err(|e| format!("백업 실패: {e}"))?;
        // 토큰 사본이 쌓이지 않게 오래된 백업은 지운다.
        if let Ok(rd) = std::fs::read_dir(&root) {
            let mut all: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            all.sort_by_key(|p| file_name(p).parse::<u128>().unwrap_or(0));
            let extra = all.len().saturating_sub(KEEP_BACKUPS);
            all.into_iter().take(extra).for_each(|p| { let _ = std::fs::remove_dir_all(p); });
        }
        Ok(dir)
    }

    /// 보관한 `target` 계정으로 현재 로그인을 바꾼다. 바꾸기 전에 현재 로그인을 다시 보관하고(토큰 갱신 반영),
    /// 원본을 백업하며, 중간에 실패하면 되돌린다. 이미 그 계정이면 아무것도 하지 않는다.
    /// **이 설정 폴더를 쓰는 Claude가 모두 멈춘 뒤에만 부를 것.**
    pub fn switch_to(&self, scope: &str, config_dir: &Path, target: &str) -> Result<(), String> {
        let _one_at_a_time = exclusive();
        let target = target.to_lowercase();
        let saved = read_json(&self.file(scope, &target)).map_err(|_| "보관된 계정이 아니에요. 먼저 그 계정으로 로그인해 '현재 계정 등록'을 해 주세요".to_string())?;
        let (oauth, account) = (saved["oauth"].clone(), saved["account"].clone());
        if !usable(&oauth) || !account.is_object() {
            return Err("보관된 계정 정보가 손상됐어요. 다시 등록해 주세요".into());
        }
        let json_path = claude_json_path(config_dir).or_else(|e| {
            // 로그아웃돼 이메일이 없는 상태에서도 바꿀 수 있어야 한다.
            let alt = config_dir.join(".claude.json");
            if alt.is_file() { Ok(alt) } else { config_dir.parent().map(|p| p.join(".claude.json")).filter(|p| p.is_file()).ok_or(e) }
        })?;
        let creds_path = config_dir.join(".credentials.json");
        let cur = current_login(config_dir).ok();
        if cur.as_ref().is_some_and(|c| c.email == target) {
            return Ok(());
        }
        // 파일이 있는데 읽지 못하면(쓰는 도중·손상·연결 오류) 로그아웃 상태로 단정하지 않고 멈춘다.
        // 없는 파일만 로그아웃으로 본다.
        let creds_exist = creds_path.try_exists().map_err(|e| format!(".credentials.json 확인 실패: {e}"))?;
        if creds_exist {
            read_json(&creds_path)?;
        }
        let backup = self.backup(scope, config_dir, &json_path)?;
        if let Some(cur) = &cur {
            self.save(scope, cur)?;
        }
        let apply = || -> Result<(), String> {
            let mut creds = if creds_exist { read_json(&creds_path)? } else { Value::Object(Map::new()) };
            let obj = creds.as_object_mut().ok_or("인증 파일 형식 오류")?;
            obj.insert("claudeAiOauth".into(), oauth.clone()); // mcpOAuth 등 다른 항목은 그대로 둔다
            write_json(&creds_path, &creds)?;
            let mut cj = read_json(&json_path)?;
            cj.as_object_mut().ok_or(".claude.json 형식 오류")?.insert("oauthAccount".into(), account.clone());
            write_json(&json_path, &cj)
        };
        apply().map_err(|e| {
            let a = if backup.join("credentials.json").is_file() {
                std::fs::copy(backup.join("credentials.json"), &creds_path).map(|_| ())
            } else {
                std::fs::remove_file(&creds_path).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
            };
            let b = std::fs::copy(backup.join("claude.json"), &json_path);
            if a.is_err() || b.is_err() {
                format!("{e} (되돌리기도 실패했어요. 원본 백업: {})", backup.display())
            } else {
                e
            }
        })
    }
}

/// 이 대화의 기록 파일이 있는가(`<설정 폴더>/projects/*/<id>.jsonl`). 없으면 `--resume`이 실패한다.
pub fn transcript_exists(config_dir: &Path, conversation: &str) -> bool {
    let safe = !conversation.is_empty() && conversation.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !safe {
        return false;
    }
    let rd = match std::fs::read_dir(config_dir.join("projects")) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return false,
        // 읽지 못했을 뿐이면(WSL 연결 등) 없다고 단정하지 않는다: 대화 ID를 지우지 않고 이어받기를 시도한다.
        Err(_) => return true,
    };
    rd.flatten().any(|d| d.path().join(format!("{conversation}.jsonl")).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn setup(email: &str, token: &str) -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = tmp.path().join(".claude");
        std::fs::create_dir_all(&cfg).unwrap();
        login(&cfg, email, token);
        std::fs::write(
            cfg.join(".credentials.json"),
            json!({"claudeAiOauth": {"accessToken": token, "refreshToken": "r-".to_string() + token}, "mcpOAuth": {"srv": 1}}).to_string(),
        )
        .unwrap();
        (tmp, cfg)
    }

    fn login(cfg: &Path, email: &str, token: &str) {
        std::fs::write(
            cfg.join(".claude.json"),
            json!({"oauthAccount": {"emailAddress": email, "accountUuid": "u-".to_string() + token}, "other": 7}).to_string(),
        )
        .unwrap();
    }

    fn set(cfg: &Path, email: &str, token: &str) {
        login(cfg, email, token);
        let mut c = read_json(&cfg.join(".credentials.json")).unwrap();
        c["claudeAiOauth"] = json!({"accessToken": token, "refreshToken": "r-".to_string() + token});
        write_json(&cfg.join(".credentials.json"), &c).unwrap();
    }

    #[test]
    fn an_unreadable_credentials_file_stops_the_switch_and_is_left_untouched() {
        let (tmp, cfg) = setup("a@x.com", "ta");
        let vault = Vault(tmp.path().join("vault"));
        vault.register_current("default", &cfg).unwrap();
        set(&cfg, "b@x.com", "tb");
        vault.register_current("default", &cfg).unwrap();
        // 쓰는 도중이거나 손상돼 읽을 수 없는 파일을 "로그아웃 상태"로 보고 덮어쓰면 현재 계정의 갱신 토큰과 다른 항목을 잃는다.
        std::fs::write(cfg.join(".credentials.json"), b"{ not json").unwrap();
        let err = vault.switch_to("default", &cfg, "a@x.com").unwrap_err();
        assert!(err.contains(".credentials.json"), "{err}");
        assert_eq!(std::fs::read(cfg.join(".credentials.json")).unwrap(), b"{ not json");
        assert_eq!(read_json(&cfg.join(".claude.json")).unwrap()["oauthAccount"]["emailAddress"], "b@x.com");
    }

    #[test]
    fn an_empty_token_login_is_neither_registered_nor_switched_to() {
        let (d, cfg) = setup("a@x.com", "ta");
        let v = Vault(d.path().join("vault"));
        set(&cfg, "a@x.com", "");
        assert!(v.register_current("s", &cfg).is_err());
        assert!(v.list("s").is_empty());
    }

    #[test]
    fn only_finished_or_fresh_sessions_allow_the_switch() {
        assert!(all_idle(&[]));
        assert!(all_idle(&[Idle::Done, Idle::Fresh]));
        assert!(!all_idle(&[Idle::Done, Idle::Busy]));
        assert!(!all_idle(&[Idle::Unknown]));
    }

    #[test]
    fn switching_swaps_the_login_keeps_other_entries_and_saves_the_old_one() {
        let (tmp, cfg) = setup("A@x.com", "ta");
        let vault = Vault(tmp.path().join("vault"));
        assert_eq!(vault.register_current("default", &cfg).unwrap(), "a@x.com");
        set(&cfg, "b@x.com", "tb");
        vault.register_current("default", &cfg).unwrap();
        assert_eq!(vault.list("default"), ["a@x.com", "b@x.com"]);
        assert!(vault.list("wsl:Ubuntu").is_empty());
        // 현재(b)에서 a로
        vault.switch_to("default", &cfg, "A@x.com").unwrap();
        let creds = read_json(&cfg.join(".credentials.json")).unwrap();
        assert_eq!(creds["claudeAiOauth"]["accessToken"], "ta");
        assert_eq!(creds["mcpOAuth"]["srv"], 1);
        let cj = read_json(&cfg.join(".claude.json")).unwrap();
        assert_eq!(cj["oauthAccount"]["emailAddress"], "A@x.com");
        assert_eq!(cj["other"], 7);
        // 되돌아가도 b의 로그인이 남아 있다
        vault.switch_to("default", &cfg, "b@x.com").unwrap();
        assert_eq!(read_json(&cfg.join(".credentials.json")).unwrap()["claudeAiOauth"]["accessToken"], "tb");
        // 같은 계정이면 그대로, 백업은 3개까지
        vault.switch_to("default", &cfg, "b@x.com").unwrap();
        let backups = std::fs::read_dir(tmp.path().join("vault/backup").join(sanitize("default"))).unwrap().count();
        assert!((1..=KEEP_BACKUPS).contains(&backups));
    }

    #[test]
    fn the_latest_token_of_the_current_account_is_saved_before_swapping() {
        let (tmp, cfg) = setup("a@x.com", "old");
        let vault = Vault(tmp.path().join("vault"));
        vault.register_current("default", &cfg).unwrap();
        set(&cfg, "b@x.com", "tb");
        vault.register_current("default", &cfg).unwrap();
        set(&cfg, "a@x.com", "refreshed"); // a를 쓰다 토큰이 갱신됨
        vault.switch_to("default", &cfg, "b@x.com").unwrap();
        vault.switch_to("default", &cfg, "a@x.com").unwrap();
        assert_eq!(read_json(&cfg.join(".credentials.json")).unwrap()["claudeAiOauth"]["accessToken"], "refreshed");
    }

    #[test]
    fn an_unknown_target_or_logged_out_state_is_reported_and_changes_nothing() {
        let (tmp, cfg) = setup("a@x.com", "ta");
        let vault = Vault(tmp.path().join("vault"));
        assert!(vault.switch_to("default", &cfg, "nobody@x.com").is_err());
        assert_eq!(read_json(&cfg.join(".credentials.json")).unwrap()["claudeAiOauth"]["accessToken"], "ta");
        // 로그아웃 상태에서는 등록할 수 없다
        std::fs::write(cfg.join(".credentials.json"), "{}").unwrap();
        assert!(vault.register_current("default", &cfg).is_err());
    }

    #[test]
    fn a_logged_out_folder_can_be_switched_back_into_a_saved_account() {
        let (tmp, cfg) = setup("a@x.com", "ta");
        let vault = Vault(tmp.path().join("vault"));
        vault.register_current("default", &cfg).unwrap();
        std::fs::write(cfg.join(".credentials.json"), r#"{"mcpOAuth":{"srv":1}}"#).unwrap(); // /logout 뒤
        vault.switch_to("default", &cfg, "a@x.com").unwrap();
        let creds = read_json(&cfg.join(".credentials.json")).unwrap();
        assert_eq!(creds["claudeAiOauth"]["accessToken"], "ta");
        assert_eq!(creds["mcpOAuth"]["srv"], 1);
    }

    #[test]
    fn a_folder_without_a_credentials_file_can_still_be_switched_into_a_saved_account() {
        let (tmp, cfg) = setup("a@x.com", "ta");
        let vault = Vault(tmp.path().join("vault"));
        vault.register_current("default", &cfg).unwrap();
        std::fs::remove_file(cfg.join(".credentials.json")).unwrap();
        vault.switch_to("default", &cfg, "a@x.com").unwrap();
        assert_eq!(read_json(&cfg.join(".credentials.json")).unwrap()["claudeAiOauth"]["accessToken"], "ta");
    }

    #[test]
    fn finds_the_conversation_transcript() {
        let (_tmp, cfg) = setup("a@x.com", "ta");
        assert!(!transcript_exists(&cfg, "abc"));
        std::fs::create_dir_all(cfg.join("projects/p1")).unwrap();
        std::fs::write(cfg.join("projects/p1/abc.jsonl"), "{}").unwrap();
        assert!(transcript_exists(&cfg, "abc"));
        assert!(!transcript_exists(&cfg, "zzz"));
        assert!(!transcript_exists(&cfg, "../x"));
    }

    #[test]
    fn similar_emails_and_odd_scopes_never_share_a_file() {
        let (tmp, cfg) = setup("me+work@x.com", "t1");
        let vault = Vault(tmp.path().join("vault"));
        vault.register_current("default", &cfg).unwrap();
        set(&cfg, "me_work@x.com", "t2");
        vault.register_current("default", &cfg).unwrap();
        assert_eq!(vault.list("default"), ["me+work@x.com", "me_work@x.com"]);
        vault.switch_to("default", &cfg, "me+work@x.com").unwrap();
        assert_eq!(read_json(&cfg.join(".credentials.json")).unwrap()["claudeAiOauth"]["accessToken"], "t1");
        assert!(vault.list("..").is_empty());
        assert!(vault.scope_dir("..").starts_with(&vault.0));
    }
}
