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
pub(crate) fn sanitize(s: &str) -> String {
    s.to_lowercase().bytes().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn read_json(path: &Path) -> Result<Value, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{} 읽기 실패: {e}", file_name(path)))?;
    serde_json::from_slice(&bytes).map_err(|_| format!("{} 형식 오류", file_name(path)))
}

/// 토큰 사본이 쌓이지 않게 오래된 백업을 지운다. 이 코드가 만든 형식(숫자 이름의 폴더)만 대상이고(다른 폴더·파일은 그대로),
/// 이번 교체의 백업(`keep`)은 어떤 경우에도 남긴다. 교체가 성공한 **뒤에만** 부른다(실패하면 그 백업으로 되돌린다).
pub(crate) fn prune_backups(root: &Path, keep: &Path) {
    let Ok(rd) = std::fs::read_dir(root) else { return };
    let mut ours: Vec<(u128, PathBuf)> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && e.path() != keep)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            (!name.is_empty() && name.bytes().all(|b| b.is_ascii_digit())).then(|| Some((name.parse().ok()?, e.path())))?
        })
        .collect();
    ours.sort();
    let extra = ours.len().saturating_sub(KEEP_BACKUPS - 1); // 이번 것(`keep`) 하나를 더해 모두 KEEP_BACKUPS개
    ours.into_iter().take(extra).for_each(|(_, p)| drop(std::fs::remove_dir_all(p)));
}

/// 알림·화면에 보이는 이메일은 가린다(`ab***@x.com`). 이메일이 아니면 그대로.
pub fn mask_email(s: &str) -> String {
    match s.split_once('@') {
        Some((local, domain)) => format!("{}***@{domain}", local.chars().take(2).collect::<String>()),
        None => s.to_string(),
    }
}

/// `\\wsl$\<배포판>\<경로>`(또는 `\\wsl.localhost\…`)를 (배포판, 리눅스 경로)로. WSL 경로가 아니면 None.
pub fn wsl_linux_path(path: &Path) -> Option<(String, String)> {
    let s = path.to_string_lossy().replace('/', "\\");
    let rest = s.strip_prefix("\\\\wsl$\\").or_else(|| s.strip_prefix("\\\\wsl.localhost\\"))?;
    let (distro, tail) = rest.split_once('\\')?;
    (!distro.is_empty()).then(|| (distro.to_string(), format!("/{}", tail.replace('\\', "/"))))
}

/// WSL 안의 로그인 파일은 소유자만 읽게 한다(Windows에서 `\\wsl$`로 쓰면 기본 권한으로 만들어진다).
pub fn wsl_owner_only(files: &[PathBuf]) -> Result<(), String> {
    for f in files {
        if let Some((distro, linux)) = wsl_linux_path(f) {
            crate::wsl_tmux::exec(&distro, "chmod", &["600".to_string(), linux], None).map_err(|e| format!("로그인 파일 권한을 좁히지 못했어요: {e}"))?;
        }
    }
    Ok(())
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// 임시 파일에 쓴 뒤 바꿔 끼운다(쓰다 끊겨도 원본이 깨지지 않게).
pub(crate) fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("lmux-tmp-{}-{seq}", std::process::id()));
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    // 임시 파일은 새로 만들 때만 쓴다(같은 이름의 파일·링크가 이미 있으면 따라가 덮어쓰지 않고 멈춘다).
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| format!("{} 쓰기 실패: {e}", file_name(path)))?;
    std::io::Write::write_all(&mut file, &bytes).and_then(|()| file.sync_all()).map_err(|e| {
        drop(std::fs::remove_file(&tmp)); // 토큰이 든 임시 파일을 남기지 않는다
        format!("{} 쓰기 실패: {e}", file_name(path))
    })?;
    drop(file);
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

/// 교체 때 `oauthAccount`를 쓸 `.claude.json`. 로그아웃돼 이메일이 없는 상태에서도 바꿀 수 있어야 한다.
fn switch_json_path(config_dir: &Path) -> Result<PathBuf, String> {
    claude_json_path(config_dir).or_else(|e| {
        let alt = config_dir.join(".claude.json");
        if alt.is_file() { Ok(alt) } else { config_dir.parent().map(|p| p.join(".claude.json")).filter(|p| p.is_file()).ok_or(e) }
    })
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

/// 계정 로그인을 최신으로 쥔 곳.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Holder {
    Vault,
    Profile,
}

/// 개별 세션으로 옮긴 뒤 회수하지 못한 보관 사본(토큰이 낡았을 수 있다).
pub const STALE: &str = "이 계정의 보관된 로그인이 오래돼 쓸 수 없어요. 그 계정으로 다시 로그인해 '현재 계정 등록'을 해 주세요";

/// 낡았을 수 있는 보관 사본인가. 이전 버전이 프로필로 옮긴 항목(`holder = profile`인데 `stale` 없음)도 낡은 것으로 본다
/// (회수 도중 멈춘 경우는 회수가 `stale = false`를 먼저 남긴다).
fn is_stale(entry: &Value) -> bool {
    entry["stale"].as_bool().unwrap_or(entry["holder"].as_str() == Some("profile"))
}

/// 이 프로필에 지정한 계정의 쓸 수 있는 로그인이 있는가(자동 전환 후보 판단용, 읽지 못하면 없음).
pub fn profile_has_login(profile_dir: &Path, email: &str) -> bool {
    let creds = read_json(&profile_dir.join(".credentials.json")).ok();
    let cj = read_json(&profile_dir.join(".claude.json")).ok();
    creds.is_some_and(|c| usable(&c["claudeAiOauth"]))
        && cj.is_some_and(|j| j["oauthAccount"]["emailAddress"].as_str().is_some_and(|e| e.eq_ignore_ascii_case(email)))
}

pub const IN_USE: &str = "이 계정은 개별 세션이 쓰고 있어요. 그 세션을 닫거나 기본 계정으로 옮긴 뒤 다시 시도해 주세요";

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
        m.insert("holder".into(), "vault".into());
        // 등록 시각은 처음 등록 때 정하고 다시 저장해도 그대로 둔다(자동 전환 후보의 "등록 순").
        let path = self.file(scope, &login.email);
        let registered = read_json(&path).ok().and_then(|e| e["registeredMs"].as_u64()).unwrap_or_else(now_ms);
        m.insert("registeredMs".into(), registered.into());
        write_json(&path, &Value::Object(m))
    }

    /// 자동 전환 후보 판단용: (보관 로그인을 쓸 수 있는가, 등록 시각 ms). 항목이 없으면 None.
    /// 개별 세션(프로필)이 쥔 계정은 기본 로그인으로 바꿀 수 없으니 쓸 수 없다고 본다.
    pub fn candidate_info(&self, scope: &str, email: &str) -> Option<(bool, u64)> {
        let e = read_json(&self.file(scope, &email.to_lowercase())).ok()?;
        let usable = usable(&e["oauth"]) && e["account"].is_object() && e["holder"].as_str() != Some("profile") && !is_stale(&e);
        Some((usable, e["registeredMs"].as_u64().unwrap_or(0)))
    }

    /// 보관 사본이 낡았을 수 있는가(프로필로 옮긴 뒤 회수하지 못함).
    pub fn is_stale_entry(&self, scope: &str, email: &str) -> bool {
        read_json(&self.file(scope, &email.to_lowercase())).is_ok_and(|e| is_stale(&e))
    }

    /// 보관함 항목의 보관 위치(항목이 없으면 None, `holder`가 없으면 보관함).
    pub fn holder(&self, scope: &str, email: &str) -> Option<Holder> {
        let e = read_json(&self.file(scope, &email.to_lowercase())).ok()?;
        Some(if e["holder"].as_str() == Some("profile") { Holder::Profile } else { Holder::Vault })
    }

    /// 이 범위에서 프로필이 로그인을 쥐고 있는 계정 이메일(정렬).
    #[cfg(test)]
    pub fn profile_holds(&self, scope: &str) -> Vec<String> {
        self.list(scope).into_iter().filter(|e| self.holder(scope, e) == Some(Holder::Profile)).collect()
    }

    fn set_holder(&self, scope: &str, email: &str, h: &str) -> Result<(), String> {
        self.set_fields(scope, email, &[("holder", h.into())])
    }

    fn set_fields(&self, scope: &str, email: &str, fields: &[(&str, Value)]) -> Result<(), String> {
        let path = self.file(scope, email);
        let mut e = read_json(&path)?;
        let o = e.as_object_mut().ok_or("보관 항목 형식 오류")?;
        for (k, v) in fields {
            o.insert((*k).into(), v.clone());
        }
        write_json(&path, &e)
    }

    /// 보관함 로그인을 프로필 폴더로 옮기고 `holder = profile`, `stale = true`로 표시한다(이미 profile이면 그대로 둔다).
    /// 옮긴 뒤 보관함 사본은 낡을 수 있어(프로필에서 토큰이 갱신된다) 회수로 최신이 되기 전에는 다시 쓰지 않는다.
    /// 프로필에 넣을 로그인이 없으면(낡은 사본뿐) 넣지 않고 안내를 돌려준다(그 세션에서 `/login`).
    /// 실패하면 프로필 쪽을 이전 상태로 되돌린다.
    pub fn move_to_profile(&self, scope: &str, email: &str, profile_dir: &Path) -> Result<Option<String>, String> {
        let _one_at_a_time = exclusive();
        let email = email.to_lowercase();
        let entry = read_json(&self.file(scope, &email)).map_err(|_| "보관된 계정이 아니에요".to_string())?;
        let was_profile = entry["holder"].as_str() == Some("profile");
        let (oauth, account) = (entry["oauth"].clone(), entry["account"].clone());
        std::fs::create_dir_all(profile_dir).map_err(|e| format!("프로필 폴더를 만들지 못했어요: {e}"))?;
        let (cp, jp) = (profile_dir.join(".credentials.json"), profile_dir.join(".claude.json"));
        // 쓰기 전에 읽어 둔다: 원본 바이트(되돌리기용)와 파싱 결과(없으면 새로 만듦, 깨졌으면 멈춤).
        let load = |p: &Path| -> Result<(Option<Vec<u8>>, Value), String> {
            if !p.try_exists().map_err(|e| format!("{} 확인 실패: {e}", file_name(p)))? {
                return Ok((None, Value::Object(Map::new())));
            }
            let raw = std::fs::read(p).map_err(|e| format!("{} 읽기 실패: {e}", file_name(p)))?;
            let v = serde_json::from_slice(&raw).map_err(|_| format!("{} 형식 오류", file_name(p)))?;
            Ok((Some(raw), v))
        };
        let ((craw, mut creds), (jraw, mut cj)) = (load(&cp)?, load(&jp)?);
        // 이미 프로필이 쥐고 있으면 그 로그인이 최신이다(방금 읽은 값으로 한 번만 판단한다). 읽기·해석이 실패했으면 위 `load`가 이미 멈췄다.
        // 프로필에 쓸 수 있는 로그인이 없을 때만(회수 도중 멈춤 등) 보관함 사본으로 다시 채운다.
        let has_login = usable(&creds["claudeAiOauth"]);
        if has_login {
            // 프로필에 로그인이 있으면 그 계정이 지정 계정으로 확인될 때만 쓴다. 다른 계정이거나 알 수 없으면
            // 그 계정으로 열지도, 보관 사본으로 덮지도 않는다(소유 표시와 관계없이).
            let found = cj["oauthAccount"]["emailAddress"].as_str();
            if !found.is_some_and(|f| f.eq_ignore_ascii_case(&email)) {
                let who = found.map_or_else(|| "확인할 수 없는 계정".to_string(), mask_email);
                return Err(format!(
                    "이 세션의 개별 프로필에 다른 계정({who})이 로그인돼 있어요({} 지정). 그 프로필에서 지정 계정({})으로 다시 로그인하거나 '계정 바꿔 다시 시작'에서 계정을 다시 골라 주세요",
                    mask_email(&email),
                    mask_email(&email)
                ));
            }
            // 지정 계정의 로그인이 이미 있으면(다시 로그인했거나 소유가 보관함으로 돌아갔던 경우) 그것을 쓰고 소유를 되돌린다.
            // 보관 사본은 그대로 낡은 것으로 둔다(회수가 프로필의 최신 로그인으로 갱신한다).
            // 회수 도중 멈춘 항목(`profile`인데 `stale = false`)도 다시 낡은 것으로 표시한다.
            if !was_profile || !is_stale(&entry) {
                self.set_fields(scope, &email, &[("holder", "profile".into()), ("stale", true.into())])?;
            }
            return Ok(None);
        }
        // 낡았을 수 있는 사본은 소유 표시와 관계없이 다시 넣지 않는다.
        if is_stale(&entry) {
            return Ok(Some(format!("{} 계정의 개별 로그인이 없어요. 이 세션에서 /login으로 다시 로그인해 주세요", mask_email(&email))));
        }
        if !usable(&oauth) || !account.is_object() {
            return Err("보관된 계정 정보가 손상됐어요. 다시 등록해 주세요".into());
        }
        creds.as_object_mut().ok_or("프로필 인증 파일 형식 오류")?.insert("claudeAiOauth".into(), oauth);
        cj.as_object_mut().ok_or("프로필 .claude.json 형식 오류")?.insert("oauthAccount".into(), account);
        let restore = |p: &Path, raw: &Option<Vec<u8>>| match raw {
            Some(b) => { let _ = std::fs::write(p, b); }
            None => { let _ = std::fs::remove_file(p); }
        };
        let r = write_json(&cp, &creds)
            .and_then(|()| write_json(&jp, &cj))
            .and_then(|()| self.set_fields(scope, &email, &[("holder", "profile".into()), ("stale", true.into())]));
        if r.is_err() {
            restore(&cp, &craw);
            restore(&jp, &jraw);
        }
        r.map(|()| None)
    }

    /// 프로필의 로그인을 보관함으로 되돌리고 프로필에서 지운다(같은 로그인이 두 곳에 남지 않게).
    /// 프로필 로그인이 없거나 다른 계정이면 보관함 복사본을 그대로 쓰고 `holder`만 vault로 한다(성공).
    pub fn reclaim_from_profile(&self, scope: &str, email: &str, profile_dir: &Path) -> Result<(), String> {
        let _one_at_a_time = exclusive();
        let email = email.to_lowercase();
        let path = self.file(scope, &email);
        let mut entry = read_json(&path).map_err(|_| "보관된 계정이 아니에요".to_string())?;
        let was_profile = entry["holder"].as_str() == Some("profile");
        let (cp, jp) = (profile_dir.join(".credentials.json"), profile_dir.join(".claude.json"));
        // 파일이 없을 때만 "로그인 없음". 읽기가 실패하거나 JSON이 온전하지 않으면(UNC 일시 오류·쓰는 도중 등) 보관함의 낡은 사본으로
        // 덮지 않도록 멈춘다.
        let load = |p: &Path| -> Result<Value, String> {
            match std::fs::read(p) {
                Ok(raw) => serde_json::from_slice(&raw).map_err(|_| format!("프로필의 로그인 파일({})을 해석하지 못했어요. 잠시 뒤 다시 시도해 주세요", file_name(p))),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::Null),
                Err(e) => Err(format!("프로필의 로그인을 읽지 못했어요({}): {e}. 잠시 뒤 다시 시도해 주세요", file_name(p))),
            }
        };
        let oauth = load(&cp)?["claudeAiOauth"].clone();
        let account = load(&jp)?["oauthAccount"].clone();
        let same = account["emailAddress"].as_str().is_some_and(|e| e.to_lowercase() == email);
        if !(oauth.is_object() && usable(&oauth) && same) {
            // 회수할 로그인이 없다: 보관 사본이 낡았는지는 그대로 남긴다(이전 버전 항목도 명시한다).
            let stale = is_stale(&entry);
            return if was_profile { self.set_fields(scope, &email, &[("holder", "vault".into()), ("stale", stale.into())]) } else { Ok(()) };
        }
        // 보관함 사본을 최신으로 만들되 소유권(`holder`)은 프로필에서 지운 **뒤에** 넘긴다: 중간에 멈춰도 "프로필이 쥠"으로 남아
        // 재시도가 이어서 되고, 같은 로그인이 두 곳에서 서로 다른 소유로 보이는 일이 없다.
        let o = entry.as_object_mut().ok_or("보관 항목 형식 오류")?;
        o.insert("oauth".into(), oauth);
        o.insert("account".into(), account);
        o.insert("stale".into(), false.into()); // 프로필의 최신 로그인이라 다시 쓸 수 있다
        // 보관함 소유였더라도(낡은 사본 뒤 프로필에서 다시 로그인) 지우기 전까지는 프로필이 쥔 것으로 둔다:
        // 지우다 멈추면 "회수 도중"으로 남아 같은 로그인이 두 곳에서 따로 쓰이지 않는다.
        o.insert("holder".into(), "profile".into());
        write_json(&path, &entry)?;
        let cleared = (|| -> Result<(), String> {
            let mut creds = read_json(&cp)?;
            creds.as_object_mut().ok_or("프로필 인증 파일 형식 오류")?.remove("claudeAiOauth");
            if creds.as_object().is_some_and(Map::is_empty) {
                std::fs::remove_file(&cp).map_err(|e| format!("프로필 인증 파일 삭제 실패: {e}"))?;
            } else {
                write_json(&cp, &creds)?;
            }
            let mut cj = read_json(&jp)?;
            cj.as_object_mut().ok_or("프로필 .claude.json 형식 오류")?.remove("oauthAccount");
            write_json(&jp, &cj)
        })();
        cleared?;
        self.set_holder(scope, &email, "vault")
    }

    /// 지금 로그인한 계정을 보관한다. 돌려주는 값은 이메일.
    pub fn register_current(&self, scope: &str, config_dir: &Path) -> Result<String, String> {
        let _one_at_a_time = exclusive();
        let login = current_login(config_dir)?;
        if self.holder(scope, &login.email) == Some(Holder::Profile) {
            return Err(IN_USE.into());
        }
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

    /// `had_creds`: 원본 인증 파일이 있었는가(이미 확인한 값). 있었으면 복사하지 못할 때 실패한다(없는 것으로 넘기지 않는다).
    /// 되돌릴 때 판단을 다시 하지 않게 `meta.json`에도 남긴다.
    fn backup(&self, scope: &str, config_dir: &Path, json: &Path, had_creds: bool) -> Result<PathBuf, String> {
        let root = self.0.join("backup").join(sanitize(scope));
        let dir = root.join(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis()).to_string());
        std::fs::create_dir_all(&dir).map_err(|e| format!("백업 폴더를 만들지 못했어요: {e}"))?;
        write_json(&dir.join("meta.json"), &serde_json::json!({ "hadCredentials": had_creds }))?;
        // 로그아웃으로 인증 파일이 없을 수 있다(없으면 백업도 없다).
        if had_creds {
            std::fs::copy(config_dir.join(".credentials.json"), dir.join("credentials.json")).map_err(|e| format!("백업 실패: {e}"))?;
        }
        std::fs::copy(json, dir.join("claude.json")).map_err(|e| format!("백업 실패: {e}"))?;
        Ok(dir)
    }

    /// 세션을 멈추기 전에 부른다: 교체 때 실제로 쓸 두 파일(인증 JSON이 있으면 그것, 고를 `.claude.json`)을 읽어
    /// 객체인지 본다. 읽을 수 없거나(쓰는 도중·손상) 형식이 다르면 그 이유.
    pub fn precheck(&self, config_dir: &Path) -> Result<(), String> {
        let creds = config_dir.join(".credentials.json");
        if creds.try_exists().map_err(|e| format!(".credentials.json 확인 실패: {e}"))? && !read_json(&creds)?.is_object() {
            return Err("인증 파일 형식 오류".into());
        }
        if !read_json(&switch_json_path(config_dir)?)?.is_object() {
            return Err(".claude.json 형식 오류".into());
        }
        Ok(())
    }

    /// 보관한 `target` 계정으로 현재 로그인을 바꾼다. 바꾸기 전에 현재 로그인을 다시 보관하고(토큰 갱신 반영),
    /// 원본을 백업하며, 중간에 실패하면 되돌린다. 이미 그 계정이면 아무것도 하지 않는다.
    /// **이 설정 폴더를 쓰는 Claude가 모두 멈춘 뒤에만 부를 것.**
    pub fn switch_to(&self, scope: &str, config_dir: &Path, target: &str) -> Result<(), String> {
        let _one_at_a_time = exclusive();
        let target = target.to_lowercase();
        if self.holder(scope, &target) == Some(Holder::Profile) {
            return Err(IN_USE.into());
        }
        let saved = read_json(&self.file(scope, &target)).map_err(|_| "보관된 계정이 아니에요. 먼저 그 계정으로 로그인해 '현재 계정 등록'을 해 주세요".to_string())?;
        let (oauth, account) = (saved["oauth"].clone(), saved["account"].clone());
        if !usable(&oauth) || !account.is_object() {
            return Err("보관된 계정 정보가 손상됐어요. 다시 등록해 주세요".into());
        }
        if is_stale(&saved) {
            return Err(STALE.into());
        }
        let json_path = switch_json_path(config_dir)?;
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
        let backup = self.backup(scope, config_dir, &json_path, creds_exist)?;
        if let Some(cur) = cur.as_ref().filter(|c| self.holder(scope, &c.email) != Some(Holder::Profile)) {
            self.save(scope, cur)?; // profile이 쥔 계정은 프로필이 더 최신이라 덮어쓰지 않는다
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
        apply().map(|()| {
            if let Some(root) = backup.parent() {
                prune_backups(root, &backup);
            }
        }).map_err(|e| {
            // 원본이 있었으면 백업에서 되살리고, 원본이 없던 것이 확실할 때만 새로 쓴 파일을 지운다.
            let a = if creds_exist {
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
    let file = format!("{conversation}.jsonl");
    for entry in rd {
        // 항목을 읽지 못하면 있는지 알 수 없다: 지우지 않는 쪽으로 본다.
        let Ok(entry) = entry else { return true };
        match std::fs::metadata(entry.path().join(&file)) {
            Ok(m) if m.is_file() => return true,
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return true,
        }
    }
    false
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
    fn registration_time_survives_re_saving_and_unusable_entries_are_not_candidates() {
        let (tmp, cfg) = setup("a@x.com", "ta");
        let v = Vault(tmp.path().join("vault"));
        v.register_current("s", &cfg).unwrap();
        let (ok, first) = v.candidate_info("s", "A@x.com").unwrap();
        assert!(ok && first > 0);
        std::thread::sleep(std::time::Duration::from_millis(5));
        set(&cfg, "a@x.com", "newer");
        v.register_current("s", &cfg).unwrap();
        assert_eq!(v.candidate_info("s", "a@x.com").unwrap().1, first, "다시 저장해도 등록 시각은 그대로");
        hold_profile_in(&v, "s", "a@x.com");
        assert!(!v.candidate_info("s", "a@x.com").unwrap().0, "개별 세션이 쥔 계정");
        assert!(v.candidate_info("s", "none@x.com").is_none());
    }

    fn hold_profile_in(v: &Vault, scope: &str, email: &str) {
        let p = v.file(scope, email);
        let mut e = read_json(&p).unwrap();
        e["holder"] = "profile".into();
        write_json(&p, &e).unwrap();
    }

    #[test]
    fn backup_pruning_keeps_foreign_folders_and_temp_files_are_created_fresh() {
        let tmp = tempfile::tempdir().unwrap();
        for n in ["1", "2", "3", "4", "restore-me", "12x"] {
            std::fs::create_dir_all(tmp.path().join(n)).unwrap();
        }
        // 이번 백업("1")은 가장 오래된 이름이어도(시계가 뒤로 간 경우) 남는다.
        prune_backups(tmp.path(), &tmp.path().join("1"));
        let mut left: Vec<String> = std::fs::read_dir(tmp.path()).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["1", "12x", "3", "4", "restore-me"]);
        // 임시 파일 자리에 이미 무엇이 있으면 덮어쓰지 않는다.
        let target = tmp.path().join("auth.json");
        // 다른 시험도 같은 순번을 쓰므로 앞으로 쓸 순번 여럿을 미리 차지해 둔다.
        let seq = TMP_SEQ.load(std::sync::atomic::Ordering::Relaxed);
        let squats: Vec<PathBuf> = (seq..seq + 500).map(|n| target.with_extension(format!("lmux-tmp-{}-{n}", std::process::id()))).collect();
        squats.iter().for_each(|q| std::fs::write(q, "keep").unwrap());
        assert!(write_json(&target, &json!({"a": 1})).is_err());
        assert!(squats.iter().all(|q| std::fs::read_to_string(q).unwrap() == "keep"));
        assert!(!target.exists());
    }

    #[test]
    fn precheck_stops_on_an_unreadable_login_before_any_session_is_stopped() {
        let (tmp, cfg) = setup("a@x.com", "ta");
        let v = Vault(tmp.path().join("vault"));
        assert!(v.precheck(&cfg).is_ok());
        std::fs::write(cfg.join(".credentials.json"), b"{ half").unwrap();
        assert!(v.precheck(&cfg).unwrap_err().contains(".credentials.json"));
        std::fs::write(cfg.join(".credentials.json"), b"[1]").unwrap();
        assert!(v.precheck(&cfg).is_err(), "객체가 아닌 인증");
        std::fs::remove_file(cfg.join(".credentials.json")).unwrap();
        assert!(v.precheck(&cfg).is_ok(), "로그아웃(파일 없음)은 괜찮다");
    }

    #[test]
    fn emails_are_masked_and_wsl_paths_map_to_linux() {
        assert_eq!(mask_email("abcdef@x.com"), "ab***@x.com");
        assert_eq!(mask_email("a@x.com"), "a***@x.com");
        assert_eq!(mask_email("API 키 …1234"), "API 키 …1234");
        assert_eq!(wsl_linux_path(Path::new(r"\\wsl$\Ubuntu\home\me\.codex\auth.json")), Some(("Ubuntu".into(), "/home/me/.codex/auth.json".into())));
        assert_eq!(wsl_linux_path(Path::new(r"\\wsl.localhost\U\root")), Some(("U".into(), "/root".into())));
        assert_eq!(wsl_linux_path(Path::new(r"C:\Users\me")), None);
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

    const TOK: &str = "SECRET-TOK-xyz";

    fn vault_with(email: &str) -> (tempfile::TempDir, Vault, PathBuf) {
        let (tmp, cfg) = setup(email, TOK);
        let v = Vault(tmp.path().join("vault"));
        v.register_current("win", &cfg).unwrap();
        let prof = tmp.path().join("프로 필");
        (tmp, v, prof)
    }

    fn hold_profile(v: &Vault, email: &str) {
        let p = v.file("win", email);
        let mut e = read_json(&p).unwrap();
        e["holder"] = "profile".into();
        write_json(&p, &e).unwrap();
    }

    #[test]
    fn move_then_reclaim_round_trip_keeps_other_keys() {
        let (_t, v, prof) = vault_with("a@x.com");
        std::fs::create_dir_all(&prof).unwrap();
        std::fs::write(prof.join(".credentials.json"), json!({"mcpOAuth": {"s": 1}}).to_string()).unwrap();
        std::fs::write(prof.join(".claude.json"), json!({"theme": "dark"}).to_string()).unwrap();
        assert_eq!(v.holder("win", "A@x.com"), Some(Holder::Vault));
        v.move_to_profile("win", "a@x.com", &prof).unwrap();
        assert_eq!(v.holder("win", "a@x.com"), Some(Holder::Profile));
        assert_eq!(v.profile_holds("win"), vec!["a@x.com"]);
        assert_eq!(v.list("win"), vec!["a@x.com"]);
        let c = read_json(&prof.join(".credentials.json")).unwrap();
        assert_eq!(c["claudeAiOauth"]["accessToken"], TOK);
        assert_eq!(c["mcpOAuth"]["s"], 1);
        let j = read_json(&prof.join(".claude.json")).unwrap();
        assert_eq!(j["oauthAccount"]["emailAddress"], "a@x.com");
        assert_eq!(j["theme"], "dark");
        // 프로필에서 토큰이 갱신됐다고 가정
        let mut c = c;
        c["claudeAiOauth"]["accessToken"] = "NEW".into();
        write_json(&prof.join(".credentials.json"), &c).unwrap();
        v.reclaim_from_profile("win", "a@x.com", &prof).unwrap();
        assert_eq!(v.holder("win", "a@x.com"), Some(Holder::Vault));
        assert_eq!(read_json(&v.file("win", "a@x.com")).unwrap()["oauth"]["accessToken"], "NEW");
        let c = read_json(&prof.join(".credentials.json")).unwrap();
        assert!(c.get("claudeAiOauth").is_none());
        assert_eq!(c["mcpOAuth"]["s"], 1);
        let j = read_json(&prof.join(".claude.json")).unwrap();
        assert!(j.get("oauthAccount").is_none());
        assert_eq!(j["theme"], "dark");
    }

    #[test]
    fn reclaim_deletes_credentials_file_when_nothing_else_is_in_it() {
        let (_t, v, prof) = vault_with("a@x.com");
        v.move_to_profile("win", "a@x.com", &prof).unwrap();
        v.reclaim_from_profile("win", "a@x.com", &prof).unwrap();
        assert!(!prof.join(".credentials.json").exists());
    }

    #[test]
    fn move_is_idempotent_when_profile_already_holds() {
        let (_t, v, prof) = vault_with("a@x.com");
        v.move_to_profile("win", "a@x.com", &prof).unwrap();
        let mut c = read_json(&prof.join(".credentials.json")).unwrap();
        c["claudeAiOauth"]["accessToken"] = "NEWER".into();
        write_json(&prof.join(".credentials.json"), &c).unwrap();
        v.move_to_profile("win", "a@x.com", &prof).unwrap();
        assert_eq!(read_json(&prof.join(".credentials.json")).unwrap()["claudeAiOauth"]["accessToken"], "NEWER");
    }

    #[test]
    fn move_refuses_empty_vault_oauth_and_unknown_account() {
        let (_t, v, prof) = vault_with("a@x.com");
        let p = v.file("win", "a@x.com");
        let mut e = read_json(&p).unwrap();
        e["oauth"] = json!({"accessToken": "", "refreshToken": ""});
        write_json(&p, &e).unwrap();
        assert!(v.move_to_profile("win", "a@x.com", &prof).is_err());
        assert!(!prof.join(".credentials.json").exists());
        assert!(v.move_to_profile("win", "none@x.com", &prof).is_err());
        assert_eq!(v.holder("win", "none@x.com"), None);
    }

    #[test]
    fn failed_move_leaves_profile_and_holder_untouched_and_hides_token() {
        let (_t, v, prof) = vault_with("a@x.com");
        std::fs::create_dir_all(&prof).unwrap();
        std::fs::write(prof.join(".claude.json"), "{not json").unwrap();
        let err = v.move_to_profile("win", "a@x.com", &prof).unwrap_err();
        assert!(!err.contains(TOK));
        assert!(!prof.join(".credentials.json").exists());
        assert_eq!(std::fs::read_to_string(prof.join(".claude.json")).unwrap(), "{not json");
        assert_eq!(v.holder("win", "a@x.com"), Some(Holder::Vault));
    }

    #[test]
    fn switch_and_register_refuse_accounts_held_by_a_profile() {
        let (_t, v, _prof) = vault_with("a@x.com");
        let (_t2, cfg2) = setup("b@x.com", "tb");
        v.register_current("win", &cfg2).unwrap();
        hold_profile(&v, "a@x.com");
        let err = v.switch_to("win", &cfg2, "a@x.com").unwrap_err();
        assert!(err.starts_with("이 계정은 개별 세션이 쓰고 있어요."));
        assert_eq!(read_json(&cfg2.join(".credentials.json")).unwrap()["claudeAiOauth"]["accessToken"], "tb");
        let (_t3, cfg3) = setup("a@x.com", "other");
        let err = v.register_current("win", &cfg3).unwrap_err();
        assert!(err.contains("개별 세션이 쓰고 있어요"));
        assert_eq!(read_json(&v.file("win", "a@x.com")).unwrap()["oauth"]["accessToken"], TOK);
        assert_eq!(v.holder("win", "a@x.com"), Some(Holder::Profile));
    }

    #[test]
    fn leaving_account_held_by_a_profile_is_not_overwritten_on_switch() {
        let (_t, v, _p) = vault_with("a@x.com");
        let (_t2, cfg2) = setup("b@x.com", "tb");
        v.register_current("win", &cfg2).unwrap();
        // 방어: 기본 로그인(b)이 profile로 표시된 비정상 상태에서 a로 전환해도 b 항목은 그대로
        hold_profile(&v, "b@x.com");
        set(&cfg2, "b@x.com", "tb-newer");
        v.switch_to("win", &cfg2, "a@x.com").unwrap();
        let e = read_json(&v.file("win", "b@x.com")).unwrap();
        assert_eq!(e["oauth"]["accessToken"], "tb");
        assert_eq!(e["holder"], "profile");
    }

    #[test]
    fn reclaim_keeps_vault_copy_when_profile_login_is_missing_or_other_account() {
        let (_t, v, prof) = vault_with("a@x.com");
        // 프로필 비어 있음, vault 상태: 변화 없음
        assert!(v.reclaim_from_profile("win", "a@x.com", &prof).is_ok());
        assert_eq!(v.holder("win", "a@x.com"), Some(Holder::Vault));
        // profile 상태인데 프로필 로그인이 로그아웃(빈 토큰)
        hold_profile(&v, "a@x.com");
        std::fs::create_dir_all(&prof).unwrap();
        std::fs::write(prof.join(".credentials.json"), json!({"claudeAiOauth": {"accessToken": "", "refreshToken": ""}}).to_string()).unwrap();
        std::fs::write(prof.join(".claude.json"), json!({"oauthAccount": {"emailAddress": "a@x.com"}}).to_string()).unwrap();
        v.reclaim_from_profile("win", "a@x.com", &prof).unwrap();
        assert_eq!(v.holder("win", "a@x.com"), Some(Holder::Vault));
        assert_eq!(read_json(&v.file("win", "a@x.com")).unwrap()["oauth"]["accessToken"], TOK);
        assert!(read_json(&prof.join(".credentials.json")).unwrap().get("claudeAiOauth").is_some());
        // 다른 이메일의 로그인
        hold_profile(&v, "a@x.com");
        std::fs::write(prof.join(".credentials.json"), json!({"claudeAiOauth": {"accessToken": "o", "refreshToken": "o"}}).to_string()).unwrap();
        std::fs::write(prof.join(".claude.json"), json!({"oauthAccount": {"emailAddress": "z@x.com"}}).to_string()).unwrap();
        v.reclaim_from_profile("win", "a@x.com", &prof).unwrap();
        assert_eq!(v.holder("win", "a@x.com"), Some(Holder::Vault));
        assert_eq!(read_json(&v.file("win", "a@x.com")).unwrap()["oauth"]["accessToken"], TOK);
        assert_eq!(read_json(&prof.join(".claude.json")).unwrap()["oauthAccount"]["emailAddress"], "z@x.com");
    }

    /// 프로필 파일을 일시적으로 읽지 못하면(여기서는 파일 자리에 폴더) 보관함의 낡은 사본으로 돌아가지 않고 멈춘다.
    #[test]
    fn reclaim_stops_and_keeps_the_profile_as_holder_when_the_profile_cannot_be_read() {
        let (_t, v, prof) = vault_with("a@x.com");
        hold_profile(&v, "a@x.com");
        std::fs::create_dir_all(prof.join(".credentials.json")).unwrap();
        let err = v.reclaim_from_profile("win", "a@x.com", &prof).unwrap_err();
        assert!(err.contains("읽지 못했어요") && !err.contains(TOK), "{err}");
        assert_eq!(v.holder("win", "a@x.com"), Some(Holder::Profile));
    }

    /// 파일은 읽혔지만 JSON이 온전하지 않으면(쓰는 도중 등) "로그인 없음"으로 보지 않고 멈춘다.
    #[test]
    fn reclaim_stops_on_an_unparsable_profile_login_file() {
        let (_t, v, prof) = vault_with("a@x.com");
        hold_profile(&v, "a@x.com");
        std::fs::create_dir_all(&prof).unwrap();
        std::fs::write(prof.join(".credentials.json"), "{\"claudeAiOauth\": {").unwrap();
        let err = v.reclaim_from_profile("win", "a@x.com", &prof).unwrap_err();
        assert!(err.contains("해석하지 못했어요") && !err.contains(TOK), "{err}");
        assert_eq!(v.holder("win", "a@x.com"), Some(Holder::Profile));
    }

    /// 회수 도중 멈춰(보관함 사본은 최신으로 썼고 프로필 로그인만 지워짐) holder가 profile이면, 다음 시작은 보관함 사본으로 프로필을 다시 채운다.
    #[test]
    fn move_refills_a_profile_that_lost_its_login_even_when_marked_as_holder() {
        let (_t, v, prof) = vault_with("a@x.com");
        v.move_to_profile("win", "a@x.com", &prof).unwrap();
        // 회수가 보관함을 최신으로 쓴 뒤(stale 아님) 프로필 로그인만 지운 상태를 흉내 낸다.
        let p = v.file("win", "a@x.com");
        let mut e = read_json(&p).unwrap();
        e["stale"] = false.into();
        write_json(&p, &e).unwrap();
        std::fs::remove_file(prof.join(".credentials.json")).unwrap();
        assert_eq!(v.holder("win", "a@x.com"), Some(Holder::Profile));
        v.move_to_profile("win", "a@x.com", &prof).unwrap();
        assert_eq!(read_json(&prof.join(".credentials.json")).unwrap()["claudeAiOauth"]["accessToken"], TOK);
        // 로그인이 있으면 프로필의 것을 그대로 둔다(최신 토큰 보호).
        let mut c = read_json(&prof.join(".credentials.json")).unwrap();
        c["claudeAiOauth"]["accessToken"] = "NEWER".into();
        write_json(&prof.join(".credentials.json"), &c).unwrap();
        v.move_to_profile("win", "a@x.com", &prof).unwrap();
        assert_eq!(read_json(&prof.join(".credentials.json")).unwrap()["claudeAiOauth"]["accessToken"], "NEWER");
    }

    /// 프로필로 옮긴 뒤의 보관함 사본은 낡을 수 있다(프로필에서 토큰이 갱신된다). 프로필 로그인이 사라지면 그 사본을 다시 넣지 않고,
    /// 회수해도 쓸 수 없는 항목으로 남겨 다시 등록하게 한다.
    #[test]
    fn a_stale_vault_copy_is_never_put_back_after_the_profile_lost_its_login() {
        let (_t, v, prof) = vault_with("a@x.com");
        v.move_to_profile("win", "a@x.com", &prof).unwrap();
        std::fs::remove_file(prof.join(".credentials.json")).unwrap(); // 프로필에서 로그아웃
        let note = v.move_to_profile("win", "a@x.com", &prof).unwrap();
        assert!(note.is_some_and(|n| n.contains("/login")));
        assert!(!prof.join(".credentials.json").exists(), "낡은 사본을 넣지 않는다");
        v.reclaim_from_profile("win", "a@x.com", &prof).unwrap();
        assert_eq!(v.holder("win", "a@x.com"), Some(Holder::Vault));
        assert!(!v.candidate_info("win", "a@x.com").unwrap().0, "낡은 사본은 후보가 아니다");
        let (_t2, cfg) = setup("b@x.com", "tb");
        let err = v.switch_to("win", &cfg, "a@x.com").unwrap_err();
        assert!(err.contains("다시 로그인"), "{err}");
        assert_eq!(read_json(&cfg.join(".credentials.json")).unwrap()["claudeAiOauth"]["accessToken"], "tb");
        // 그 계정으로 다시 로그인해 등록하면 다시 쓸 수 있다.
        let (_t3, cfg3) = setup("a@x.com", "fresh");
        v.register_current("win", &cfg3).unwrap();
        assert!(v.candidate_info("win", "a@x.com").unwrap().0);
    }

    /// 정상 회수는 프로필의 최신 로그인으로 보관함을 갱신하므로 다시 쓸 수 있다.
    #[test]
    fn a_reclaimed_login_is_fresh_again() {
        let (_t, v, prof) = vault_with("a@x.com");
        v.move_to_profile("win", "a@x.com", &prof).unwrap();
        v.reclaim_from_profile("win", "a@x.com", &prof).unwrap();
        assert!(v.candidate_info("win", "a@x.com").unwrap().0);
    }

    /// 회수할 로그인이 없어 보관함 소유로 돌아간 낡은 사본도 다시 넣지 않는다(소유 표시와 관계없이).
    #[test]
    fn a_stale_copy_returned_to_the_vault_is_still_not_put_back() {
        let (_t, v, prof) = vault_with("a@x.com");
        v.move_to_profile("win", "a@x.com", &prof).unwrap();
        std::fs::remove_file(prof.join(".credentials.json")).unwrap();
        v.reclaim_from_profile("win", "a@x.com", &prof).unwrap();
        assert_eq!(v.holder("win", "a@x.com"), Some(Holder::Vault));
        assert!(v.move_to_profile("win", "a@x.com", &prof).unwrap().is_some());
        assert!(!prof.join(".credentials.json").exists());
    }

    /// 낡은 사본만 남은 뒤 프로필에서 다시 로그인하면 그 로그인을 쓰고 소유를 프로필로 되돌린다(같은 안내를 되풀이하지 않는다).
    #[test]
    fn a_fresh_login_in_the_profile_is_adopted_after_a_stale_copy() {
        let (_t, v, prof) = vault_with("a@x.com");
        v.move_to_profile("win", "a@x.com", &prof).unwrap();
        std::fs::remove_file(prof.join(".credentials.json")).unwrap();
        v.reclaim_from_profile("win", "a@x.com", &prof).unwrap();
        std::fs::write(prof.join(".credentials.json"), json!({"claudeAiOauth": {"accessToken": "re", "refreshToken": "rr"}}).to_string()).unwrap();
        assert!(v.move_to_profile("win", "a@x.com", &prof).unwrap().is_none());
        assert_eq!(v.holder("win", "a@x.com"), Some(Holder::Profile));
        assert_eq!(read_json(&prof.join(".credentials.json")).unwrap()["claudeAiOauth"]["accessToken"], "re");
        // 회수 중단(profile·stale=false)으로 남은 항목도 다시 쓰면 낡은 것으로 표시한다.
        let p = v.file("win", "a@x.com");
        let mut e = read_json(&p).unwrap();
        e["stale"] = false.into();
        write_json(&p, &e).unwrap();
        v.move_to_profile("win", "a@x.com", &prof).unwrap();
        assert_eq!(read_json(&p).unwrap()["stale"], true);
        v.reclaim_from_profile("win", "a@x.com", &prof).unwrap();
        assert!(v.candidate_info("win", "a@x.com").unwrap().0, "회수하면 다시 쓸 수 있다");
    }

    /// 낡은 사본만 남아 보관함 소유가 된 뒤 프로필에서 다시 로그인했으면, 회수가 그 최신 로그인을 가져와 다시 쓸 수 있다.
    #[test]
    fn a_relogin_after_a_stale_copy_is_reclaimed_from_the_vault_side() {
        let (_t, v, prof) = vault_with("a@x.com");
        v.move_to_profile("win", "a@x.com", &prof).unwrap();
        std::fs::remove_file(prof.join(".credentials.json")).unwrap();
        v.reclaim_from_profile("win", "a@x.com", &prof).unwrap();
        assert!(v.is_stale_entry("win", "a@x.com") && v.holder("win", "a@x.com") == Some(Holder::Vault));
        std::fs::write(prof.join(".credentials.json"), json!({"claudeAiOauth": {"accessToken": "re", "refreshToken": "rr"}}).to_string()).unwrap();
        assert!(profile_has_login(&prof, "a@x.com"));
        v.reclaim_from_profile("win", "a@x.com", &prof).unwrap();
        assert!(!v.is_stale_entry("win", "a@x.com"));
        assert_eq!(read_json(&v.file("win", "a@x.com")).unwrap()["oauth"]["accessToken"], "re");
        assert!(v.candidate_info("win", "a@x.com").unwrap().0);
    }

    /// 계정을 알 수 없는 로그인이 있는 프로필도 덮어쓰지 않는다.
    #[test]
    fn a_profile_login_of_unknown_account_is_refused() {
        let (_t, v, prof) = vault_with("a@x.com");
        std::fs::create_dir_all(&prof).unwrap();
        std::fs::write(prof.join(".credentials.json"), json!({"claudeAiOauth": {"accessToken": "u", "refreshToken": "u"}}).to_string()).unwrap();
        let err = v.move_to_profile("win", "a@x.com", &prof).unwrap_err();
        assert!(err.contains("확인할 수 없는 계정"), "{err}");
        assert_eq!(read_json(&prof.join(".credentials.json")).unwrap()["claudeAiOauth"]["accessToken"], "u");
    }

    /// 이전 버전이 프로필로 옮긴 항목(stale 표시 없음)은 낡은 것으로 본다.
    #[test]
    fn a_profile_entry_from_an_older_version_counts_as_stale() {
        let (_t, v, prof) = vault_with("a@x.com");
        hold_profile(&v, "a@x.com");
        assert!(v.move_to_profile("win", "a@x.com", &prof).unwrap().is_some(), "로그인 없는 프로필에 넣지 않는다");
        v.reclaim_from_profile("win", "a@x.com", &prof).unwrap();
        assert!(!v.candidate_info("win", "a@x.com").unwrap().0);
        assert_eq!(read_json(&v.file("win", "a@x.com")).unwrap()["stale"], true);
    }

    /// 다른 계정 로그인이 있는 프로필은 보관함 소유로 돌아간 뒤에도 덮어쓰지 않는다.
    #[test]
    fn another_account_login_in_the_profile_is_never_overwritten() {
        let (_t, v, prof) = vault_with("a@x.com");
        std::fs::create_dir_all(&prof).unwrap();
        std::fs::write(prof.join(".credentials.json"), json!({"claudeAiOauth": {"accessToken": "zt", "refreshToken": "zr"}}).to_string()).unwrap();
        std::fs::write(prof.join(".claude.json"), json!({"oauthAccount": {"emailAddress": "zz@y.com"}}).to_string()).unwrap();
        assert_eq!(v.holder("win", "a@x.com"), Some(Holder::Vault));
        assert!(v.move_to_profile("win", "a@x.com", &prof).is_err());
        assert_eq!(read_json(&prof.join(".credentials.json")).unwrap()["claudeAiOauth"]["accessToken"], "zt");
        assert!(!profile_has_login(&prof, "a@x.com") && profile_has_login(&prof, "ZZ@y.com"));
    }

    /// 프로필 안에서 다른 계정으로 로그인했으면 지정한 계정으로 열지 않는다(화면의 계정과 실제 계정이 달라지지 않게).
    #[test]
    fn a_profile_logged_into_another_account_is_refused() {
        let (_t, v, prof) = vault_with("a@x.com");
        v.move_to_profile("win", "a@x.com", &prof).unwrap();
        let mut j = read_json(&prof.join(".claude.json")).unwrap();
        j["oauthAccount"]["emailAddress"] = "zz@y.com".into();
        write_json(&prof.join(".claude.json"), &j).unwrap();
        let err = v.move_to_profile("win", "a@x.com", &prof).unwrap_err();
        assert!(err.contains("zz***@y.com") && !err.contains("zz@y.com"), "{err}");
    }
}
