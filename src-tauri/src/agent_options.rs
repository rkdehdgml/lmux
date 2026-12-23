//! 워크플로 단계에서 고를 모델·스킬·계정 목록(읽기 전용). 토큰·자격 정보는 읽지도 반환하지도 않는다.
//! WSL은 `account::ClaudeDirs`가 이미 아는 `\\wsl$` 경로의 홈을 그대로 읽는다(wsl.exe를 부르지 않는다).

use crate::account::ClaudeDirs;
use crate::acct_switch::Vault;
use crate::claude_switch::VaultDir;
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static BUSY: AtomicBool = AtomicBool::new(false);
use tauri::State;

const MAX_ITEMS: usize = 500;
const MAX_FILE: u64 = 64 * 1024;
const MAX_JSON: u64 = 4 * 1024 * 1024;
const MAX_SCAN: usize = 2000;
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Model {
    pub id: String,
    pub label: String,
    pub note: String,
}
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Skill {
    pub name: String,
    pub desc: String,
}
#[derive(Serialize, Default, Debug)]
pub struct ClaudeOpts {
    pub models: Vec<Model>,
    pub skills: Vec<Skill>,
    pub accounts: Vec<String>,
}
#[derive(Serialize, Default, Debug)]
pub struct CodexOpts {
    pub models: Vec<Model>,
    pub skills: Vec<Skill>,
}
#[derive(Serialize, Default, Debug)]
pub struct AgentOptions {
    pub claude: ClaudeOpts,
    pub codex: CodexOpts,
    pub warnings: Vec<String>,
}

use crate::workflow::valid_skill_name;

/// 모델 id: 기존 `agent::check_model` 규칙(빈 값 제외).
fn valid_model(id: &str) -> bool {
    !id.is_empty() && crate::agent::check_model(id).is_ok_and(|m| m.is_some_and(|m| m == id))
}

/// front matter의 description 첫 줄(최대 120자). `>`·`|` 블록 표기면 다음 들여쓴 첫 줄.
fn description(text: &str) -> String {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    if lines.next().map(str::trim) != Some("---") {
        return String::new();
    }
    let mut found = false;
    for l in lines {
        if l.trim() == "---" {
            break;
        }
        let t = if found { l.trim() } else { l.strip_prefix("description:").map(str::trim).unwrap_or("\0") };
        if !found && t == "\0" {
            continue;
        }
        found = true;
        let t = t.trim_matches(|c| c == '"' || c == '\'');
        if !t.is_empty() && !matches!(t, ">" | "|" | ">-" | "|-") {
            return t.chars().take(120).collect();
        }
    }
    String::new()
}

/// `<root>/*/SKILL.md`를 읽는다. 심볼릭 링크·폴더 밖을 가리키는 항목·큰 파일은 건너뛴다.
fn read_skills(root: &Path, warnings: &mut Vec<String>, label: &str) -> Vec<Skill> {
    let Ok(rd) = std::fs::read_dir(root) else { return Vec::new() };
    let real_root = std::fs::canonicalize(root).ok();
    let mut out = Vec::new();
    for (scanned, e) in rd.flatten().enumerate() {
        if scanned >= MAX_SCAN {
            warnings.push(format!("{label} 스킬 폴더 항목이 {MAX_SCAN}개를 넘어 검사를 중단했어요"));
            break;
        }
        if out.len() >= MAX_ITEMS {
            warnings.push(format!("{label} 스킬이 {MAX_ITEMS}개를 넘어 나머지는 생략했어요"));
            break;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(ft) = e.file_type() else { continue };
        if !ft.is_dir() || ft.is_symlink() || !valid_skill_name(&name) {
            continue;
        }
        let file = e.path().join("SKILL.md");
        let Ok(meta) = std::fs::symlink_metadata(&file) else { continue };
        if !meta.is_file() || meta.len() > MAX_FILE {
            continue;
        }
        // 정규화한 경로가 스킬 폴더 밖이면 건너뛴다.
        let inside = match (std::fs::canonicalize(&file), &real_root) {
            (Ok(f), Some(r)) => f.starts_with(r),
            _ => false,
        };
        if !inside {
            continue;
        }
        let mut buf = String::new();
        let Ok(f) = std::fs::File::open(&file) else { continue };
        if std::io::Read::read_to_string(&mut std::io::Read::take(f, MAX_FILE), &mut buf).is_err() {
            continue;
        }
        let text = buf;
        out.push(Skill { name, desc: description(&text) });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn read_json(path: &Path) -> Option<Value> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_JSON {
        return None;
    }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn codex_models(home: &Path) -> Vec<Model> {
    let Some(v) = read_json(&home.join(".codex").join("models_cache.json")) else { return Vec::new() };
    let mut out: Vec<Model> = Vec::new();
    for m in v["models"].as_array().into_iter().flatten().take(MAX_ITEMS) {
        let Some(slug) = m["slug"].as_str() else { continue };
        if !valid_model(slug) || out.iter().any(|x| x.id == slug) {
            continue;
        }
        if matches!(m["visibility"].as_str(), Some(v) if v != "list" && v != "visible" && v != "public") {
            continue;
        }
        let text = |k: &str| m[k].as_str().unwrap_or("").chars().take(200).collect::<String>();
        let label = text("display_name");
        out.push(Model { id: slug.into(), label: if label.is_empty() { slug.into() } else { label }, note: text("description") });
    }
    out
}

fn alias_models() -> Vec<Model> {
    let alias = "별칭 — 설치된 Claude Code가 최신 모델로 해석";
    ["opus", "sonnet", "haiku"].iter().map(|a| Model { id: (*a).into(), label: (*a).into(), note: alias.into() }).collect()
}

fn claude_models(home: &Path) -> Vec<Model> {
    let mut out = alias_models();
    let cur = read_json(&home.join(".claude").join("settings.json")).and_then(|v| v["model"].as_str().map(str::to_string));
    if let Some(m) = cur
        && valid_model(&m)
        && !out.iter().any(|x| x.id == m)
    {
        out.push(Model { label: m.clone(), id: m, note: "현재 설정값".into() });
    }
    out
}

/// 홈 폴더 하나에서 목록을 만든다(`accounts`는 호출자가 채운다).
pub(crate) fn collect(home: &Path, warnings: &mut Vec<String>) -> (ClaudeOpts, CodexOpts) {
    let c = ClaudeOpts { models: claude_models(home), skills: read_skills(&home.join(".claude").join("skills"), warnings, "Claude"), accounts: Vec::new() };
    let x = CodexOpts { models: codex_models(home), skills: read_skills(&home.join(".codex").join("skills"), warnings, "Codex") };
    (c, x)
}

/// 환경에 맞는 홈: Windows는 `default` 키, WSL은 첫 `wsl:` 키(.claude의 부모).
fn home_for(env: &str, dirs: &ClaudeDirs) -> Result<PathBuf, String> {
    let keys = dirs.keys();
    let key = match env {
        "Windows" => keys.iter().find(|k| !k.starts_with("wsl:")),
        "WSL" => keys.iter().find(|k| k.starts_with("wsl:")),
        _ => return Err("env는 WSL 또는 Windows여야 해요".into()),
    };
    let key = key.ok_or_else(|| format!("{env}에서 Claude 설정 폴더(.claude)를 찾지 못했어요{}", if env == "WSL" { "(WSL이 꺼져 있거나 설치되지 않았을 수 있어요)" } else { "" }))?;
    let dir = dirs.dir(key).ok_or("이 위치의 Claude 설정 폴더를 하나로 정할 수 없어요")?;
    dir.parent().map(Path::to_path_buf).ok_or_else(|| "홈 폴더를 알 수 없어요".to_string())
}

#[tauri::command(async)]
pub fn agent_options(env: String, dirs: State<'_, ClaudeDirs>, vault_dir: State<'_, VaultDir>) -> AgentOptions {
    let mut res = AgentOptions::default();
    if env == "WSL" {
        dirs.wait_scan();
    }
    match home_for(&env, &dirs) {
        Ok(home) => {
            // `\\wsl$` 읽기가 멈출 수 있어 별도 스레드에서 5초만 기다린다. 이전 조회가 안 끝났으면 새로 만들지 않는다.
            let (tx, rx) = std::sync::mpsc::channel();
            if BUSY.swap(true, Ordering::AcqRel) {
                res.warnings.push("이전 조회가 아직 끝나지 않았어요".into());
                return finish(res, &dirs, &vault_dir);
            }
            std::thread::spawn(move || {
                let mut w = Vec::new();
                let (c, x) = collect(&home, &mut w);
                BUSY.store(false, Ordering::Release);
                let _ = tx.send((c, x, w));
            });
            match rx.recv_timeout(TIMEOUT) {
                Ok((c, x, w)) => {
                    res.claude = c;
                    res.codex = x;
                    res.warnings = w;
                }
                Err(_) => res.warnings.push(format!("{env} 폴더 조회가 5초 안에 끝나지 않아 목록을 비웠어요")),
            }
        }
        Err(e) => {
            res.warnings.push(e);
            // 홈을 못 찾아도 고정 별칭은 보여 준다.
            res.claude.models = alias_models();
        }
    }
    finish(res, &dirs, &vault_dir)
}

fn finish(mut res: AgentOptions, dirs: &ClaudeDirs, vault_dir: &VaultDir) -> AgentOptions {
    let vault = Vault(vault_dir.0.clone());
    let mut accounts: Vec<String> = dirs.keys().iter().flat_map(|s| vault.list(s)).collect();
    accounts.sort();
    accounts.dedup();
    res.claude.accounts = accounts;
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(root: &Path, name: &str, body: &str) {
        let d = root.join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("SKILL.md"), body).unwrap();
    }

    #[test]
    fn skills_rules() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join(".claude").join("skills");
        skill(&root, "good", "---\nname: good\ndescription: 첫 줄 설명\n둘째\n---\nbody");
        skill(&root, "folded", "---\ndescription: >\n  접힌 설명\n  뒷줄\n---\n");
        skill(&root, "bad name", "---\ndescription: x\n---");
        skill(&root, "evil;rm", "---\ndescription: x\n---");
        skill(&root, ".hidden", "---\ndescription: x\n---");
        skill(&root, "huge", &"a".repeat(65 * 1024));
        skill(&root, "long", &format!("---\ndescription: {}\n---", "가".repeat(300)));
        #[cfg(unix)]
        {
            let outside = t.path().join("outside");
            skill(&outside, "x", "---\ndescription: out\n---");
            std::os::unix::fs::symlink(outside.join("x"), root.join("linked")).unwrap();
        }
        let mut w = Vec::new();
        let s = read_skills(&root, &mut w, "Claude");
        let names: Vec<_> = s.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["folded", "good", "long"]);
        assert_eq!(s[0].desc, "접힌 설명");
        assert_eq!(s[1].desc, "첫 줄 설명");
        assert_eq!(s[2].desc.chars().count(), 120);
    }

    #[test]
    fn skill_cap() {
        let t = tempfile::tempdir().unwrap();
        for i in 0..505 {
            skill(t.path(), &format!("s{i}"), "---\ndescription: d\n---");
        }
        let mut w = Vec::new();
        assert_eq!(read_skills(t.path(), &mut w, "Codex").len(), MAX_ITEMS);
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn models() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(t.path().join(".codex")).unwrap();
        std::fs::create_dir_all(t.path().join(".claude")).unwrap();
        std::fs::write(
            t.path().join(".codex/models_cache.json"),
            r#"{"models":[{"slug":"gpt-5","display_name":"GPT 5","description":"d"},{"slug":"hid","visibility":"hide"},{"slug":"-bad"},{"slug":"a b"},{"slug":"plain"},{"x":1}]}"#,
        )
        .unwrap();
        let m = codex_models(t.path());
        assert_eq!(m.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["gpt-5", "plain"]);
        assert_eq!(m[0].label, "GPT 5");
        assert_eq!(m[1].label, "plain");
        std::fs::write(t.path().join(".claude/settings.json"), r#"{"model":"claude-x-1"}"#).unwrap();
        let c = claude_models(t.path());
        assert_eq!(c.len(), 4);
        assert_eq!(c[3].note, "현재 설정값");
        std::fs::write(t.path().join(".claude/settings.json"), r#"{"model":"opus"}"#).unwrap();
        assert_eq!(claude_models(t.path()).len(), 3);
    }

    #[test]
    fn broken_json_ignored() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(t.path().join(".codex")).unwrap();
        std::fs::create_dir_all(t.path().join(".claude")).unwrap();
        std::fs::write(t.path().join(".codex/models_cache.json"), "{not json").unwrap();
        std::fs::write(t.path().join(".claude/settings.json"), "][").unwrap();
        let mut w = Vec::new();
        let (c, x) = collect(t.path(), &mut w);
        assert!(x.models.is_empty());
        assert_eq!(c.models.len(), 3);
    }
}
