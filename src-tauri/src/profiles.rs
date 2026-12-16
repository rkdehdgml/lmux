//! 세션별 Claude 계정: 계정마다 설정 폴더(프로필)를 따로 둔다.
//! 로그인만 분리하고 설정·스킬·플러그인은 기본 설정 폴더에서 가져온다(설계: docs/superpowers/specs/2026-12-06-session-accounts-design.md).
//! - `settings.json`은 기본 폴더의 복사본(시작할 때마다 덮어쓴다). 파일 링크는 Windows에서 권한이 필요해 쓰지 않는다.
//! - `CLAUDE.md`는 기본 폴더의 것을 `@` 가져오기로 가리킨다(슬래시 경로만 동작한다).
//! - `skills`·`plugins`·`agents`·`commands` 폴더만 링크한다(Windows는 정션, WSL은 심볼릭 링크).
//! - 대화 기록(`projects`)은 링크하지 않는다: 사용량 집계가 폴더 단위라 공유하면 계정별로 갈라지지 않는다.
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// 같은 폴더를 두 눈으로 본다: Lmux(Windows)가 파일을 다루는 경로와 Claude가 보는 경로(WSL은 `/home/…`).
#[derive(Clone, Debug, PartialEq)]
pub struct Loc {
    pub host: PathBuf,
    pub claude: String,
}

impl Loc {
    /// Windows 폴더: 두 경로가 같다.
    pub fn windows(dir: impl Into<PathBuf>) -> Self {
        let host = dir.into();
        Self { claude: host.to_string_lossy().into_owned(), host }
    }

    pub fn join(&self, name: &str) -> Loc {
        let sep = if self.claude.contains('\\') { '\\' } else { '/' };
        Loc { host: self.host.join(name), claude: format!("{}{sep}{name}", self.claude.trim_end_matches(['/', '\\'])) }
    }
}

/// 폴더 링크를 만드는 방법(Windows 정션, WSL 심볼릭 링크). 바꿔 끼울 수 있게 둔다.
pub trait Linker {
    fn link_dir(&self, target: &Loc, link: &Loc) -> Result<(), String>;
}

/// Windows 폴더 정션(권한 없이 된다). 지원하지 않는 문자가 든 경로는 거절한다.
pub struct Junction;

impl Linker for Junction {
    #[cfg(windows)]
    fn link_dir(&self, target: &Loc, link: &Loc) -> Result<(), String> {
        use std::os::windows::process::CommandExt;
        let unsafe_char = |p: &Path| p.to_string_lossy().contains(['&', '|', '<', '>', '^', '%', '"']);
        if unsafe_char(&target.host) || unsafe_char(&link.host) {
            return Err("경로에 쓸 수 없는 문자가 있어요".into());
        }
        let out = std::process::Command::new("cmd")
            .arg("/C")
            .arg("mklink")
            .arg("/J")
            .arg(&link.host)
            .arg(&target.host)
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| format!("cmd를 실행하지 못했어요: {e}"))?;
        if out.status.success() { Ok(()) } else { Err("정션을 만들지 못했어요".into()) }
    }

    #[cfg(not(windows))]
    fn link_dir(&self, _target: &Loc, _link: &Loc) -> Result<(), String> {
        Err("Windows에서만 쓸 수 있어요".into())
    }
}

/// WSL 배포판 안의 심볼릭 링크(`ln -sfn`, 경로는 Claude가 보는 형태).
pub struct WslSymlink<'a>(pub &'a str);

impl Linker for WslSymlink<'_> {
    fn link_dir(&self, target: &Loc, link: &Loc) -> Result<(), String> {
        let args = ["-sfn".to_string(), target.claude.clone(), link.claude.clone()];
        crate::wsl_tmux::exec(self.0, "ln", &args, None).map(|_| ())
    }
}

/// 링크로 공유하는 폴더. 대화 기록(`projects`)은 일부러 뺀다.
pub const LINKED: [&str; 4] = ["skills", "plugins", "agents", "commands"];

/// 새 프로필의 `.claude.json`에 옮겨 심는, 계정과 무관한 키. `oauthAccount`·`userID`·캐시는 심지 않는다.
const SEED_KEYS: [&str; 4] = ["hasCompletedOnboarding", "theme", "lastOnboardingVersion", "mcpServers"];

/// `prepare`가 돌려주는 알림(링크를 못 만든 폴더 등). 실패가 아니라 "일부 공유가 안 됐다"는 뜻이다.
#[derive(Debug, Default, PartialEq)]
pub struct Prepared {
    pub warnings: Vec<String>,
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let tmp = path.with_extension(format!("lmux-tmp-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&tmp, bytes).map_err(|e| format!("{} 쓰기 실패: {e}", path.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{} 바꾸기 실패: {e}", path.display())
    })
}

/// 기본 폴더의 `.claude.json`(폴더 안, 없으면 폴더 옆).
fn default_claude_json(default: &Path) -> Option<Value> {
    let mut candidates = vec![default.join(".claude.json")];
    candidates.extend(default.parent().map(|p| p.join(".claude.json")));
    candidates.into_iter().find_map(|p| crate::acct_switch::read_json(&p).ok())
}

/// 기본 설정에서 새 프로필에 심을 값만 고른다(폴더 신뢰 표시는 `hasTrustDialogAccepted`만).
fn seed_from(default: &Value) -> Value {
    let mut out = Map::new();
    for key in SEED_KEYS {
        if let Some(v) = default.get(key) {
            out.insert(key.into(), v.clone());
        }
    }
    let trusted: Map<String, Value> = default["projects"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, v)| v["hasTrustDialogAccepted"] == Value::Bool(true))
        .map(|(k, _)| (k.clone(), serde_json::json!({ "hasTrustDialogAccepted": true })))
        .collect();
    if !trusted.is_empty() {
        out.insert("projects".into(), Value::Object(trusted));
    }
    Value::Object(out)
}

fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// 프로필 폴더를 만들거나 갱신한다(여러 번 불러도 같다). 로그인 파일은 건드리지 않는다.
/// 설정 복사·가져오기 줄·`.claude.json` 심기에 실패하면 오류, 폴더 링크가 안 되면 `warnings`에 담는다.
pub fn prepare(profile: &Loc, default: &Loc, linker: &dyn Linker) -> Result<Prepared, String> {
    std::fs::create_dir_all(&profile.host).map_err(|e| format!("프로필 폴더를 만들지 못했어요: {e}"))?;

    // 설정: 기본 폴더의 복사본. 기본에 없으면 빈 설정.
    let settings = std::fs::read(default.host.join("settings.json")).unwrap_or_else(|_| b"{}".to_vec());
    write_atomic(&profile.host.join("settings.json"), &settings)?;

    // 메모리: 기본 CLAUDE.md를 가리킨다(역슬래시 경로는 가져오기가 안 된다).
    let memory = profile.host.join("CLAUDE.md");
    if default.host.join("CLAUDE.md").is_file() {
        let line = format!("@{}/CLAUDE.md\n", default.claude.trim_end_matches(['/', '\\']).replace('\\', "/"));
        write_atomic(&memory, line.as_bytes())?;
    } else if memory.is_file() {
        let _ = std::fs::remove_file(&memory);
    }

    // `.claude.json`: 처음 만들 때만 심는다(그 뒤는 Claude가 관리한다).
    let json = profile.host.join(".claude.json");
    if !json.exists() {
        let seed = default_claude_json(&default.host).map_or_else(|| Value::Object(Map::new()), |d| seed_from(&d));
        let bytes = serde_json::to_vec_pretty(&seed).map_err(|e| e.to_string())?;
        write_atomic(&json, &bytes)?;
    }

    let mut warnings = Vec::new();
    for name in LINKED {
        if !default.host.join(name).is_dir() {
            continue;
        }
        let link = profile.join(name);
        if is_link(&link.host) {
            continue;
        }
        if link.host.exists() {
            warnings.push(format!("프로필에 {name} 폴더가 이미 있어 기본 폴더와 공유하지 못했어요"));
            continue;
        }
        if let Err(e) = linker.link_dir(&default.join(name), &link) {
            warnings.push(format!("{name} 폴더를 공유하지 못했어요: {e}"));
        }
    }
    Ok(Prepared { warnings })
}

/// 프로필 폴더 이름: 이메일을 16진수로 쓴다(서로 다른 이메일이 같은 이름이 되거나 `..`가 통과하는 일이 없다).
pub fn dir_name(email: &str) -> String {
    crate::acct_switch::sanitize(email)
}

/// 프로필 위치(Windows 쪽): `<기본 폴더>/<이메일 해시>`.
#[cfg(test)]
pub fn profile_dir(base: &Path, email: &str) -> PathBuf {
    base.join(dir_name(email))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// 링크를 만들지 않고 요청만 기록한다.
    struct Fake(RefCell<Vec<String>>, bool);
    impl Linker for Fake {
        fn link_dir(&self, target: &Loc, link: &Loc) -> Result<(), String> {
            self.0.borrow_mut().push(format!("{} -> {}", link.claude, target.claude));
            if self.1 { Err("막힘".into()) } else { Ok(()) }
        }
    }

    fn default_dir(root: &Path) -> Loc {
        let dir = root.join("기본 폴더 a b").join(".claude");
        std::fs::create_dir_all(dir.join("skills")).unwrap();
        std::fs::create_dir_all(dir.join("plugins")).unwrap();
        std::fs::write(dir.join("settings.json"), r#"{"model":"x","hooks":{"a":1}}"#).unwrap();
        std::fs::write(dir.join("CLAUDE.md"), "규칙").unwrap();
        // 기본 `.claude.json`은 폴더 옆에 있다(Windows 기본 구조).
        std::fs::write(
            dir.parent().unwrap().join(".claude.json"),
            r#"{"hasCompletedOnboarding":true,"theme":"dark","mcpServers":{"m":{"command":"c"}},"oauthAccount":{"emailAddress":"a@x.com"},"userID":"u","cachedFeatureFlags":{"f":1},
               "projects":{"/p1":{"hasTrustDialogAccepted":true,"allowedTools":["x"]},"/p2":{"hasTrustDialogAccepted":false}}}"#,
        )
        .unwrap();
        Loc::windows(dir)
    }

    #[test]
    fn prepares_settings_memory_seed_and_links_in_a_path_with_spaces_and_korean() {
        let t = tempfile::tempdir().unwrap();
        let default = default_dir(t.path());
        let profile = Loc::windows(t.path().join("프로필 폴더").join("p1"));
        let fake = Fake(RefCell::new(Vec::new()), false);
        let done = prepare(&profile, &default, &fake).unwrap();
        assert_eq!(done, Prepared::default());
        // 설정은 복사본.
        assert_eq!(std::fs::read_to_string(profile.host.join("settings.json")).unwrap(), r#"{"model":"x","hooks":{"a":1}}"#);
        // CLAUDE.md는 슬래시 경로 가져오기 한 줄.
        let memory = std::fs::read_to_string(profile.host.join("CLAUDE.md")).unwrap();
        assert!(memory.starts_with('@') && memory.ends_with("/CLAUDE.md\n") && !memory.contains('\\'), "{memory}");
        // 심기: 계정과 무관한 키만, 신뢰는 허용된 폴더만.
        let seeded: Value = serde_json::from_str(&std::fs::read_to_string(profile.host.join(".claude.json")).unwrap()).unwrap();
        assert_eq!(seeded["theme"], "dark");
        assert_eq!(seeded["hasCompletedOnboarding"], true);
        assert!(seeded["mcpServers"]["m"].is_object());
        assert_eq!(seeded["projects"]["/p1"], serde_json::json!({ "hasTrustDialogAccepted": true }));
        assert!(seeded["projects"].get("/p2").is_none());
        for secret in ["oauthAccount", "userID", "cachedFeatureFlags"] {
            assert!(seeded.get(secret).is_none(), "{secret}");
        }
        // 링크는 있는 폴더만(skills, plugins). 대화 기록은 링크 대상이 아니다.
        let links = fake.0.borrow();
        assert_eq!(links.len(), 2, "{links:?}");
        assert!(links.iter().all(|l| !l.contains("projects")));
    }

    #[test]
    fn running_it_again_refreshes_settings_but_keeps_the_claude_json() {
        let t = tempfile::tempdir().unwrap();
        let default = default_dir(t.path());
        let profile = Loc::windows(t.path().join("p"));
        let fake = Fake(RefCell::new(Vec::new()), false);
        prepare(&profile, &default, &fake).unwrap();
        std::fs::write(profile.host.join(".claude.json"), r#"{"mine":1}"#).unwrap();
        std::fs::write(default.host.join("settings.json"), r#"{"model":"new"}"#).unwrap();
        prepare(&profile, &default, &fake).unwrap();
        assert_eq!(std::fs::read_to_string(profile.host.join("settings.json")).unwrap(), r#"{"model":"new"}"#);
        assert_eq!(std::fs::read_to_string(profile.host.join(".claude.json")).unwrap(), r#"{"mine":1}"#);
    }

    #[test]
    fn it_never_touches_the_login_files() {
        let t = tempfile::tempdir().unwrap();
        let default = default_dir(t.path());
        let profile = Loc::windows(t.path().join("p"));
        std::fs::create_dir_all(&profile.host).unwrap();
        std::fs::write(profile.host.join(".credentials.json"), "TOKEN").unwrap();
        prepare(&profile, &default, &Fake(RefCell::new(Vec::new()), false)).unwrap();
        assert_eq!(std::fs::read_to_string(profile.host.join(".credentials.json")).unwrap(), "TOKEN");
    }

    #[test]
    fn a_failed_link_is_a_warning_not_an_error() {
        let t = tempfile::tempdir().unwrap();
        let default = default_dir(t.path());
        let done = prepare(&Loc::windows(t.path().join("p")), &default, &Fake(RefCell::new(Vec::new()), true)).unwrap();
        assert_eq!(done.warnings.len(), 2, "{done:?}");
        assert!(done.warnings[0].contains("공유하지 못했어요"));
    }

    #[test]
    fn a_real_folder_in_the_profile_is_left_alone_with_a_warning() {
        let t = tempfile::tempdir().unwrap();
        let default = default_dir(t.path());
        let profile = Loc::windows(t.path().join("p"));
        std::fs::create_dir_all(profile.host.join("skills")).unwrap();
        let done = prepare(&profile, &default, &Fake(RefCell::new(Vec::new()), false)).unwrap();
        assert_eq!(done.warnings.len(), 1, "{done:?}");
        assert!(done.warnings[0].contains("skills"));
    }

    #[test]
    fn missing_pieces_in_the_default_folder_are_fine() {
        let t = tempfile::tempdir().unwrap();
        let empty = Loc::windows(t.path().join("empty"));
        std::fs::create_dir_all(&empty.host).unwrap();
        let profile = Loc::windows(t.path().join("p"));
        prepare(&profile, &empty, &Fake(RefCell::new(Vec::new()), false)).unwrap();
        assert_eq!(std::fs::read_to_string(profile.host.join("settings.json")).unwrap(), "{}");
        assert!(!profile.host.join("CLAUDE.md").exists());
        assert_eq!(std::fs::read_to_string(profile.host.join(".claude.json")).unwrap().trim(), "{}");
    }

    #[test]
    fn a_stale_memory_line_is_removed_when_the_default_has_none() {
        let t = tempfile::tempdir().unwrap();
        let default = default_dir(t.path());
        let profile = Loc::windows(t.path().join("p"));
        let fake = Fake(RefCell::new(Vec::new()), false);
        prepare(&profile, &default, &fake).unwrap();
        std::fs::remove_file(default.host.join("CLAUDE.md")).unwrap();
        prepare(&profile, &default, &fake).unwrap();
        assert!(!profile.host.join("CLAUDE.md").exists());
    }

    /// 실제 Windows 정션: 권한 없이 만들어지고 링크 너머로 읽힌다. 두 번째 준비는 다시 만들지 않는다.
    #[cfg(windows)]
    #[test]
    fn junctions_really_link_the_shared_folders_and_survive_a_second_prepare() {
        let t = tempfile::tempdir().unwrap();
        let default = default_dir(t.path());
        std::fs::write(default.host.join("skills").join("s.txt"), "hello").unwrap();
        let profile = Loc::windows(t.path().join("프로필 p"));
        let done = prepare(&profile, &default, &Junction).unwrap();
        assert_eq!(done.warnings, Vec::<String>::new());
        assert_eq!(std::fs::read_to_string(profile.host.join("skills").join("s.txt")).unwrap(), "hello");
        assert!(is_link(&profile.host.join("plugins")));
        assert!(prepare(&profile, &default, &Junction).unwrap().warnings.is_empty());
        // 링크를 지워도 기본 폴더의 내용은 남는다(정션은 폴더 안을 지우지 않는다).
        std::fs::remove_dir(profile.host.join("skills")).unwrap();
        assert!(default.host.join("skills").join("s.txt").is_file());
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_refuses_paths_that_cmd_would_misread() {
        let t = tempfile::tempdir().unwrap();
        let bad = Loc::windows(t.path().join("a&b"));
        let ok = Loc::windows(t.path().join("ok"));
        assert!(Junction.link_dir(&ok, &bad).unwrap_err().contains("쓸 수 없는 문자"));
    }

    #[test]
    fn profile_dirs_are_hex_of_the_email() {
        assert_eq!(dir_name("A@x.com"), dir_name("a@x.com"));
        assert_ne!(dir_name("a@x.com"), dir_name("b@x.com"));
        assert!(!dir_name("../x").contains(['.', '/']));
        assert_eq!(profile_dir(Path::new("base"), "a@x.com"), Path::new("base").join(dir_name("a@x.com")));
    }

    #[test]
    fn loc_join_keeps_the_claude_side_separator() {
        let win = Loc { host: PathBuf::from("C:/x"), claude: r"C:\x".into() };
        assert_eq!(win.join("a").claude, r"C:\x\a");
        let wsl = Loc { host: PathBuf::from(r"\\wsl$\U\home\u"), claude: "/home/u/".into() };
        assert_eq!(wsl.join("a").claude, "/home/u/a");
    }
}
