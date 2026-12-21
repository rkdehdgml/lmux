//! 옵시디언 보관함 접근과 실수 규칙. 노트 쓰기는 `write`(이미 있는 .md 덮어쓰기)만 한다.
//! 모든 경로는 루트 기준 상대 경로이며, 해석한 실제 경로(canonicalize)가 루트 안인지 다시 확인한다.

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const MAX_NOTE_BYTES: u64 = 256 * 1024;
pub const MAX_ENTRIES: usize = 500;
pub const MAX_DEPTH: usize = 8;
/// 링크 찾기·규칙 탐색에서 훑는 최대 항목 수(거대한 보관함에서 멈추지 않게).
const MAX_SCAN: usize = 20_000;
const LESSON_DIR: &str = "AI작업법/실수기록";
const VAULT_FILE: &str = "vault.json";
const APPROVALS_FILE: &str = "lesson-approvals.json";

// ---------- 경로 안전 ----------

/// 상대 경로 문자열을 검사해 구성 요소로 나눈다. `""`는 루트(빈 목록).
/// 거절: NUL, 절대 경로(`/`·`\` 시작, `\\?\`·UNC 포함), 드라이브·스트림(`:`), `..`, 깊이 초과.
pub fn check_rel(rel: &str) -> Result<Vec<String>, String> {
    let bad = || "허용되지 않는 경로예요".to_string();
    if rel.contains('\0') || rel.starts_with('/') || rel.starts_with('\\') || rel.contains(':') {
        return Err(bad());
    }
    let parts: Vec<String> = rel
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
        .map(str::to_string)
        .collect();
    if parts.iter().any(|p| p == ".." || p.chars().any(char::is_control)) {
        return Err(bad());
    }
    if parts.len() > MAX_DEPTH {
        return Err("폴더가 너무 깊어요".into());
    }
    Ok(parts)
}

/// 루트의 실제 경로. 폴더가 아니면 오류.
fn root_canonical(root: &Path) -> Result<PathBuf, String> {
    let c = std::fs::canonicalize(root).map_err(|_| "보관함 폴더를 찾을 수 없어요".to_string())?;
    if c.is_dir() { Ok(c) } else { Err("보관함 경로가 폴더가 아니에요".into()) }
}

/// `rel`을 루트 안의 실제 경로로 푼다. 정션·심볼릭 링크를 따라간 결과가 루트 밖이면 거절.
pub fn resolve_inside(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let parts = check_rel(rel)?;
    let root_c = root_canonical(root)?;
    let mut full = root_c.clone();
    full.extend(&parts);
    let real = std::fs::canonicalize(&full).map_err(|_| "없는 경로예요".to_string())?;
    if !real.starts_with(&root_c) {
        return Err("허용되지 않는 경로예요".into());
    }
    Ok(real)
}

fn rel_of(root_c: &Path, real: &Path) -> Option<String> {
    let r = real.strip_prefix(root_c).ok()?;
    Some(r.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"))
}

/// 폴더 한 개의 항목(이름, 실제 경로, 폴더 여부). `.`로 시작하는 것, 루트 밖으로 새는 링크는 뺀다.
fn read_dir_safe(root_c: &Path, dir_real: &Path) -> Vec<(String, PathBuf, bool)> {
    let Ok(rd) = std::fs::read_dir(dir_real) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(real) = std::fs::canonicalize(entry.path()) else { continue };
        if !real.starts_with(root_c) {
            continue;
        }
        let is_dir = real.is_dir();
        out.push((name, real, is_dir));
    }
    out
}

fn is_md(name: &str) -> bool {
    // 바이트 위치로 자르면 한글·이모지 이름에서 문자 경계 패닉이 난다. 확장자로 본다(`.md`만 있는 이름은 노트가 아니다).
    Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case("md"))
}

// ---------- 설정 ----------

pub fn get_root(dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(dir.join(VAULT_FILE)).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v.get("root")?.as_str().filter(|s| !s.is_empty()).map(PathBuf::from)
}

/// Windows의 `\\?\` 접두를 떼서 보여 준다(UNC `\\?\UNC\`는 그대로 둔다).
fn display(p: &Path) -> String {
    let s = p.to_string_lossy().into_owned();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => rest.to_string(),
        _ => s,
    }
}

/// 존재하는 폴더만 받아 정규화해 저장한다. 저장한 경로를 돌려준다.
pub fn set_root(dir: &Path, path: &str) -> Result<String, String> {
    let path = path.trim();
    if path.is_empty() || path.contains('\0') || path.chars().any(char::is_control) {
        return Err("보관함 경로를 입력해 주세요".into());
    }
    let c = std::fs::canonicalize(path).map_err(|_| "그 경로의 폴더를 찾을 수 없어요".to_string())?;
    if !c.is_dir() {
        return Err("폴더 경로를 입력해 주세요".into());
    }
    let shown = display(&c);
    std::fs::create_dir_all(dir).map_err(|_| "데이터 폴더를 만들지 못했어요".to_string())?;
    let text = serde_json::json!({ "root": shown }).to_string();
    crate::wf_store::atomic_write(&dir.join(VAULT_FILE), &text).map_err(|_| "설정을 저장하지 못했어요".to_string())?;
    Ok(shown)
}

/// Windows에 Obsidian이 설치돼 있는지. 알려진 설치 폴더에 `Obsidian.exe`가 있거나 `obsidian://` 프로토콜이 등록돼 있으면 설치로 본다.
pub fn installed() -> bool {
    installed_in(|k| std::env::var_os(k)) || protocol_registered()
}

/// 설치 폴더 후보 판정(환경 변수를 받아 시험할 수 있게 나눔).
/// 사용자 설치(`%LOCALAPPDATA%\Programs\Obsidian`)가 공식 기본, 나머지는 예전·전체 사용자 설치.
fn installed_in(env: impl Fn(&str) -> Option<std::ffi::OsString>) -> bool {
    [("LOCALAPPDATA", "Programs/Obsidian"), ("LOCALAPPDATA", "Obsidian"), ("ProgramFiles", "Obsidian"), ("ProgramFiles(x86)", "Obsidian")]
        .iter()
        .filter_map(|(var, sub)| env(var).map(|d| PathBuf::from(d).join(sub).join("Obsidian.exe")))
        .any(|exe| exe.is_file())
}

/// `HKCU\Software\Classes\obsidian`(설치 프로그램이 등록하는 obsidian:// 프로토콜)이 있는지.
#[cfg(windows)]
fn protocol_registered() -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    Command::new(crate::shell::system32("reg.exe"))
        .args(["query", r"HKCU\Software\Classes\obsidian"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(not(windows))]
fn protocol_registered() -> bool {
    false
}

// ---------- 목록·읽기 ----------

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub rel: String,
    pub is_dir: bool,
}

/// 폴더와 `.md`만, 폴더 먼저 이름순. 최대 500개.
pub fn list(root: &Path, dir_rel: &str) -> Result<Vec<Entry>, String> {
    let root_c = root_canonical(root)?;
    let real = resolve_inside(root, dir_rel)?;
    if !real.is_dir() {
        return Err("폴더가 아니에요".into());
    }
    let mut items: Vec<Entry> = read_dir_safe(&root_c, &real)
        .into_iter()
        .filter(|(name, _, is_dir)| *is_dir || is_md(name))
        .filter_map(|(name, p, is_dir)| rel_of(&root_c, &p).map(|rel| Entry { name, rel, is_dir }))
        .collect();
    items.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    items.truncate(MAX_ENTRIES);
    Ok(items)
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Note {
    pub rel: String,
    pub props: BTreeMap<String, String>,
    pub body: String,
    /// 프론트매터 포함 원문(편집용).
    pub raw: String,
    /// 원문 바이트 SHA-256의 앞 16자. 저장 때 충돌 확인에 쓴다.
    pub hash: String,
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    for q in ['"', '\''] {
        if v.len() >= 2 && v.starts_with(q) && v.ends_with(q) {
            return v[1..v.len() - 1].to_string();
        }
    }
    v.to_string()
}

/// front matter(`---` 사이의 간단한 `키: 값`, 목록은 `, `로 이은 문자열)와 본문을 나눈다.
pub fn parse_note(text: &str) -> (BTreeMap<String, String>, String) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut props = BTreeMap::new();
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return (props, text.to_string());
    }
    let mut yaml = Vec::new();
    let mut closed = false;
    for l in lines.by_ref() {
        if l.trim_end() == "---" {
            closed = true;
            break;
        }
        yaml.push(l);
    }
    if !closed {
        return (BTreeMap::new(), text.to_string());
    }
    let mut key: Option<String> = None;
    let mut list: Vec<String> = Vec::new();
    let flush = |props: &mut BTreeMap<String, String>, key: &mut Option<String>, list: &mut Vec<String>| {
        if let Some(k) = key.take()
            && !list.is_empty()
        {
            props.insert(k, list.join(", "));
        }
        list.clear();
    };
    for l in yaml {
        let t = l.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(item) = t.strip_prefix("- ").or_else(|| (t == "-").then_some("")) {
            if key.is_some() {
                list.push(unquote(item));
            }
            continue;
        }
        if l.starts_with(char::is_whitespace) {
            continue; // 중첩 구조는 지원하지 않는다
        }
        flush(&mut props, &mut key, &mut list);
        let Some((k, v)) = t.split_once(':') else { continue };
        let (k, v) = (k.trim().to_string(), v.trim());
        if v.is_empty() {
            key = Some(k.clone());
            props.entry(k).or_default();
        } else if let Some(inner) = v.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            props.insert(k, inner.split(',').map(unquote).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "));
        } else {
            props.insert(k, unquote(v));
        }
    }
    flush(&mut props, &mut key, &mut list);
    (props, lines.collect::<Vec<_>>().join("\n"))
}

/// 256KB 이하의 UTF-8 `.md`만 읽는다. 바이트도 함께(해시용).
fn read_note_bytes(root: &Path, rel: &str) -> Result<(String, Vec<u8>), String> {
    let root_c = root_canonical(root)?;
    let real = resolve_inside(root, rel)?;
    let name = real.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if !real.is_file() || !is_md(&name) {
        return Err("노트(.md) 파일이 아니에요".into());
    }
    let meta = std::fs::metadata(&real).map_err(|_| "노트를 읽지 못했어요".to_string())?;
    if meta.len() > MAX_NOTE_BYTES {
        return Err("노트가 너무 커요(256KB까지)".into());
    }
    let bytes = std::fs::read(&real).map_err(|_| "노트를 읽지 못했어요".to_string())?;
    if bytes.len() as u64 > MAX_NOTE_BYTES {
        return Err("노트가 너무 커요(256KB까지)".into());
    }
    let rel = rel_of(&root_c, &real).ok_or("허용되지 않는 경로예요")?;
    Ok((rel, bytes))
}

pub fn read(root: &Path, rel: &str) -> Result<Note, String> {
    let (rel, bytes) = read_note_bytes(root, rel)?;
    let text = String::from_utf8(bytes).map_err(|_| "UTF-8 노트가 아니라서 읽지 않았어요".to_string())?;
    let (props, body) = parse_note(&text);
    let hash = hash16(text.as_bytes());
    Ok(Note { rel, props, body, raw: text, hash })
}

/// 이미 있는 노트(.md)만 덮어쓴다. 읽기와 같은 경로 규칙에 더해 `.`으로 시작하는 폴더·파일(`.obsidian` 등)은 거절.
/// 읽은 때의 `expected_hash`와 지금 파일이 다르면 덮어쓰지 않는다. 원본이 CRLF면 CRLF로 저장. 새 hash를 돌려준다.
pub fn write(root: &Path, rel: &str, text: &str, expected_hash: &str, backup_dir: Option<&Path>) -> Result<String, String> {
    if text.contains('\0') {
        return Err("저장할 수 없는 문자가 있어요".into());
    }
    if check_rel(rel)?.iter().any(|p| p.starts_with('.')) {
        return Err("허용되지 않는 경로예요".into());
    }
    let _g = crate::wf_store::lock(); // 해시 확인과 쓰기 사이에 다른 저장이 끼지 않게
    let (real_rel, old) = read_note_bytes(root, rel)?; // 보관함 밖·링크·비 .md·크기 검사 포함
    if real_rel.split('/').any(|p| p.starts_with('.')) {
        return Err("허용되지 않는 경로예요".into());
    }
    if hash16(&old) != expected_hash {
        return Err("다른 곳에서 바뀌었어요. 다시 열어 주세요".into());
    }
    let lf = text.replace("\r\n", "\n");
    let out = if old.windows(2).any(|w| w == b"\r\n") { lf.replace('\n', "\r\n") } else { lf };
    if out.len() as u64 > MAX_NOTE_BYTES {
        return Err("노트가 너무 커요(256KB까지)".into());
    }
    let real = resolve_inside(root, rel)?;
    // 교체 직전에 한 번 더: 위 확인 뒤 외부에서 바뀌었으면 덮어쓰지 않는다.
    if std::fs::read(&real).map(|b| hash16(&b)).ok().as_deref() != Some(expected_hash) {
        return Err("다른 곳에서 바뀌었어요. 다시 열어 주세요".into());
    }
    if let Some(b) = backup_dir {
        let _ = backup(b, &real_rel, &old); // 실패해도 저장은 막지 않는다
    }
    crate::wf_store::atomic_write(&real, &out).map_err(|_| "노트를 저장하지 못했어요".to_string())?;
    Ok(hash16(out.as_bytes()))
}

const BACKUP_KEEP: usize = 20;

/// 덮어쓰기 직전 원본을 앱 데이터 폴더에 `<경로해시>-<나노초>.md`로 복사하고 최근 20개만 남긴다.
fn backup(dir: &Path, rel: &str, old: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let ns = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    std::fs::write(dir.join(format!("{}-{ns:040}.md", hash16(rel.as_bytes()))), old)?;
    let mut names: Vec<String> = std::fs::read_dir(dir)?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".md")).collect();
    names.sort_by_key(|n| n.rsplit_once('-').map(|x| x.1.to_string()).unwrap_or_default()); // 시각 순(고정 폭)
    for n in names.iter().take(names.len().saturating_sub(BACKUP_KEEP)) {
        let _ = std::fs::remove_file(dir.join(n));
    }
    Ok(())
}

/// 편집을 시작한 보관함(`expected_root`)이 지금 설정과 같을 때만 저장한다(보관함을 바꾼 뒤 다른 보관함 노트를 덮어쓰지 않게).
pub fn save(dir: &Path, expected_root: &str, rel: &str, text: &str, expected_hash: &str) -> Result<String, String> {
    let root = get_root(dir).ok_or_else(|| "보관함 경로를 먼저 지정해 주세요".to_string())?;
    if root.to_string_lossy() != expected_root {
        return Err("보관함이 바뀌었어요. 다시 열어 주세요".into());
    }
    write(&root, rel, text, expected_hash, Some(&dir.join("vault-backups")))
}

/// `[[링크]]`를 노트 이름으로 찾아 루트 기준 상대 경로를 돌려준다. 못 찾거나 위험한 링크면 `None`.
/// 같은 폴더의 것이 먼저, 그다음 경로가 짧은 것, 그다음 이름순.
pub fn resolve_link(root: &Path, from_rel: &str, link: &str) -> Result<Option<String>, String> {
    let from = check_rel(from_rel)?;
    let name = link.split('|').next().unwrap_or("");
    let name = name.split('#').next().unwrap_or("").trim();
    if name.is_empty() || name.starts_with('/') || name.starts_with('\\') || name.contains(':') || name.contains('\0') {
        return Ok(None);
    }
    let segs: Vec<&str> = name.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    if segs.contains(&"..") {
        return Ok(None);
    }
    let Some(last) = segs.last() else { return Ok(None) };
    let stem = last.strip_suffix(".md").or_else(|| last.strip_suffix(".MD")).unwrap_or(last).to_lowercase();
    let root_c = root_canonical(root)?;
    let mut found: Vec<String> = Vec::new();
    let mut scanned = 0usize;
    let mut stack = vec![(root_c.clone(), 0usize)];
    while let Some((d, depth)) = stack.pop() {
        for (n, real, is_dir) in read_dir_safe(&root_c, &d) {
            scanned += 1;
            if scanned > MAX_SCAN {
                break;
            }
            if is_dir {
                if depth < MAX_DEPTH {
                    stack.push((real, depth + 1));
                }
            } else if is_md(&n)
                && n[..n.len() - 3].to_lowercase() == stem
                && let Some(rel) = rel_of(&root_c, &real)
            {
                found.push(rel);
            }
        }
    }
    // 폴더가 지정된 링크(`폴더/노트`)면 그 경로로 끝나는 것만.
    if segs.len() > 1 {
        let tail = segs.join("/").to_lowercase();
        let tail_md = if tail.ends_with(".md") { tail } else { format!("{tail}.md") };
        found.retain(|r| r.to_lowercase().ends_with(&tail_md));
    }
    let from_dir = from[..from.len().saturating_sub(1)].join("/");
    found.sort_by_key(|r| {
        let dir = r.rsplit_once('/').map_or("", |(d, _)| d);
        (dir != from_dir, r.matches('/').count(), r.to_lowercase())
    });
    Ok(found.into_iter().next())
}

// ---------- 실수 규칙 ----------

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Lesson {
    pub id: String,
    pub title: String,
    /// `프로젝트` | `전체`
    pub scope: String,
    pub project: String,
    pub when: String,
    pub dont: String,
    pub instead: String,
    /// `초안` | `확인됨`(노트의 표시일 뿐, 전달 여부는 `approved`)
    pub status: String,
    pub recur: u32,
    /// 노트 전체 내용 SHA-256의 앞 16자.
    pub hash: String,
    pub approved: bool,
}

fn hash16(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))[..16].to_string()
}

/// 노트 한 개를 규칙으로 읽는다. `하지 말 것`이 없으면 규칙이 아니다(목차 노트).
fn lesson_from(rel: &str, bytes: &[u8]) -> Option<Lesson> {
    let text = std::str::from_utf8(bytes).ok()?;
    let (p, _) = parse_note(text);
    let dont = p.get("하지 말 것").map(|s| s.trim().to_string()).filter(|s| !s.is_empty())?;
    let get = |k: &str| p.get(k).cloned().unwrap_or_default();
    let title = rel.rsplit('/').next().unwrap_or(rel);
    Some(Lesson {
        id: rel.to_string(),
        title: title.strip_suffix(".md").or_else(|| title.strip_suffix(".MD")).unwrap_or(title).to_string(),
        scope: if get("범위").trim() == "전체" { "전체" } else { "프로젝트" }.to_string(),
        project: get("프로젝트"),
        when: get("언제"),
        dont,
        instead: get("대신"),
        status: if get("상태").trim() == "확인됨" { "확인됨" } else { "초안" }.to_string(),
        recur: get("재발").trim().parse().unwrap_or(0),
        hash: hash16(bytes),
        approved: false,
    })
}

/// 승인 기록: 규칙 id → 승인 때의 hash. 파일이 없을 때만 빈 기록이고, 읽지 못하거나 깨졌으면 오류(덮어쓰지 않게).
fn load_approvals(dir: &Path) -> Result<BTreeMap<String, String>, String> {
    match std::fs::read_to_string(dir.join(APPROVALS_FILE)) {
        Ok(t) => serde_json::from_str(&t).map_err(|_| format!("{APPROVALS_FILE}이 깨져 있어요. 파일은 그대로 두었어요")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(_) => Err(format!("{APPROVALS_FILE}을 읽지 못했어요")),
    }
}

fn save_approvals(dir: &Path, map: &BTreeMap<String, String>) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|_| "데이터 폴더를 만들지 못했어요".to_string())?;
    let text = serde_json::to_string_pretty(map).map_err(|_| "저장 형식을 만들지 못했어요".to_string())?;
    crate::wf_store::atomic_write(&dir.join(APPROVALS_FILE), &text).map_err(|_| "승인 기록을 저장하지 못했어요".to_string())
}

fn scope_matches(l: &Lesson, project: &str) -> bool {
    let project = project.trim();
    project.is_empty() || l.scope == "전체" || l.project.trim().to_lowercase() == project.to_lowercase()
}

/// `<root>/AI작업법/실수기록/**/*.md` 중 `하지 말 것`이 있는 노트. `project`가 비면 전체 목록.
pub fn lessons_list(dir: &Path, root: &Path, project: &str) -> Result<Vec<Lesson>, String> {
    let root_c = root_canonical(root)?;
    let Ok(base) = resolve_inside(root, LESSON_DIR) else { return Ok(Vec::new()) };
    let approvals = load_approvals(dir)?;
    let mut out = Vec::new();
    let mut scanned = 0usize;
    let mut stack = vec![(base, 0usize)];
    while let Some((d, depth)) = stack.pop() {
        for (name, real, is_dir) in read_dir_safe(&root_c, &d) {
            scanned += 1;
            if scanned > MAX_SCAN || out.len() >= 1000 {
                break;
            }
            if is_dir {
                if depth < MAX_DEPTH {
                    stack.push((real, depth + 1));
                }
                continue;
            }
            if !is_md(&name) || std::fs::metadata(&real).map_or(true, |m| m.len() > MAX_NOTE_BYTES) {
                continue;
            }
            let (Some(rel), Ok(bytes)) = (rel_of(&root_c, &real), std::fs::read(&real)) else { continue };
            if let Some(mut l) = lesson_from(&rel, &bytes) {
                l.approved = approvals.get(&l.id).is_some_and(|h| *h == l.hash);
                if scope_matches(&l, project) {
                    out.push(l);
                }
            }
        }
    }
    out.sort_by_key(|a| a.id.to_lowercase());
    Ok(out)
}

/// 승인되었고 범위가 맞는 규칙만(시작 지시 주입과 `lmuxctl lessons`가 함께 쓴다).
pub fn lessons_active(dir: &Path, root: &Path, project: &str) -> Result<Vec<Lesson>, String> {
    Ok(lessons_list(dir, root, project)?.into_iter().filter(|l| l.approved).collect())
}

/// 지금 파일 내용의 hash를 승인으로 기록한다. 노트는 건드리지 않는다.
/// `expected_hash`가 있으면 화면에서 본 내용(hash)과 지금 내용이 같을 때만 승인한다.
// 노트를 읽는 사이 보관함을 바꾸는 다른 프로세스(경로 검사와 읽기 사이의 경합)는 위협 모델 밖이다(로컬 단일 사용자).
pub fn lesson_approve(dir: &Path, root: &Path, id: &str, expected_hash: &str) -> Result<(), String> {
    approve_checked(dir, root, id, Some(expected_hash))
}

/// 시험·내부용: 해시 확인을 생략할 수 있다(Tauri 명령에서는 쓰지 않는다).
pub(crate) fn approve_checked(dir: &Path, root: &Path, id: &str, expected_hash: Option<&str>) -> Result<(), String> {
    if !id.starts_with(&format!("{LESSON_DIR}/")) {
        return Err("실수 기록 폴더의 노트가 아니에요".into());
    }
    let (rel, bytes) = read_note_bytes(root, id)?;
    let lesson = lesson_from(&rel, &bytes).ok_or("`하지 말 것`이 없는 노트라 규칙으로 쓸 수 없어요")?;
    if expected_hash.is_some_and(|h| h != lesson.hash) {
        return Err("노트가 바뀌었어요. 목록을 새로 열어 확인해 주세요".into());
    }
    let _g = crate::wf_store::lock(); // 읽기·변경·저장을 한 번에 하나씩
    let mut map = load_approvals(dir)?;
    map.insert(lesson.id, lesson.hash);
    save_approvals(dir, &map)
}

pub fn lesson_revoke(dir: &Path, id: &str) -> Result<(), String> {
    let _g = crate::wf_store::lock();
    let mut map = load_approvals(dir)?;
    if map.remove(id).is_some() {
        save_approvals(dir, &map)?;
    }
    Ok(())
}

/// 에이전트에게 전달할 프로젝트 범위. 프로젝트를 못 찾거나 이름이 비면 오류(전달 차단),
/// 표시 이름이 같은 프로젝트가 둘 이상이면 `None`(프로젝트 범위 규칙은 전달하지 않고 전체 범위만).
pub fn delivery_scope(projects: &[(String, String)], project_id: &str) -> Result<Option<String>, String> {
    let (_, name) = projects.iter().find(|(id, _)| id == project_id).ok_or("프로젝트를 찾을 수 없어요")?;
    let key = name.trim().to_lowercase();
    if key.is_empty() {
        return Err("프로젝트 이름이 비어 있어요".into());
    }
    let same = projects.iter().filter(|(_, n)| n.trim().to_lowercase() == key).count();
    Ok((same == 1).then(|| name.trim().to_string()))
}

/// 전달용 조회: 승인된 규칙 중 전체 범위, 그리고 `project`가 `Some`이면 그 프로젝트 규칙. 빈 이름은 "전체 조회"가 아니다.
/// (설정 화면의 `lessons_list`는 빈 이름을 전체 목록으로 쓴다. 전달에는 이 함수만 쓴다.)
pub fn lessons_for_delivery(dir: &Path, root: &Path, project: Option<&str>) -> Result<Vec<Lesson>, String> {
    let want = project.map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty());
    Ok(lessons_list(dir, root, "")?
        .into_iter()
        .filter(|l| l.approved && (l.scope == "전체" || want.as_deref().is_some_and(|w| l.project.trim().to_lowercase() == w)))
        .collect())
}

/// 지시문·`lmuxctl lessons`에 넣는 한 줄.
pub fn rule_line(l: &Lesson) -> String {
    let flat = |s: &str| s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>();
    let tag = if l.scope == "전체" { "전체" } else { "프로젝트" };
    if l.instead.trim().is_empty() {
        format!("[{tag}] {}", flat(&l.dont))
    } else {
        format!("[{tag}] {} → {}", flat(&l.dont), flat(&l.instead))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn installed_finds_each_known_install_folder() {
        let d = tempfile::tempdir().unwrap();
        let env = |k: &str| (k == "LOCALAPPDATA" || k == "ProgramFiles" || k == "ProgramFiles(x86)").then(|| d.path().join(k).into_os_string());
        assert!(!installed_in(env));
        assert!(!installed_in(|_| None));
        for (var, sub) in [("LOCALAPPDATA", "Programs/Obsidian"), ("LOCALAPPDATA", "Obsidian"), ("ProgramFiles", "Obsidian"), ("ProgramFiles(x86)", "Obsidian")] {
            let dir = d.path().join(var).join(sub);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("Obsidian.exe"), "x").unwrap();
            assert!(installed_in(env), "{var}/{sub}");
            fs::remove_dir_all(d.path().join(var)).unwrap();
            assert!(!installed_in(env));
        }
        // 이름만 같은 폴더는 설치가 아니다.
        fs::create_dir_all(d.path().join("LOCALAPPDATA/Programs/Obsidian/Obsidian.exe")).unwrap();
        assert!(!installed_in(env));
    }

    fn vault() -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("vault");
        fs::create_dir_all(root.join("AI작업법/실수기록/Lmux")).unwrap();
        fs::create_dir_all(root.join("업무일지")).unwrap();
        fs::create_dir_all(root.join(".obsidian")).unwrap();
        fs::write(root.join("00_시작.md"), "# 시작\n[[업무일지]]").unwrap();
        fs::write(root.join("업무일지/2026-12-17.md"), "---\n태그: a\n---\n본문").unwrap();
        fs::write(root.join("업무일지/업무일지.md"), "목차").unwrap();
        fs::write(root.join("업무일지/image.png"), "x").unwrap();
        fs::write(root.join(".obsidian/app.json"), "{}").unwrap();
        fs::write(root.join(".hidden.md"), "x").unwrap();
        (d, root)
    }

    const NOTE: &str = "---\n범위: 프로젝트\n프로젝트: \"Lmux\"\n언제: 시안을 만들 때\n하지 말 것: 한 줄 상태로 표현\n대신: 노드별 상태\n상태: 초안\n재발: 2\n---\n설명";

    fn lesson_note(root: &Path, name: &str, text: &str) {
        fs::write(root.join("AI작업법/실수기록/Lmux").join(name), text).unwrap();
    }

    #[test]
    fn check_rel_rejects_every_escape_form() {
        for bad in [
            "..", "../x", "a/../../x", "a/..", "..\\x", "a\\..\\..\\x", "/etc/passwd", "\\windows", "C:\\Windows", "C:/x", "c:", "\\\\server\\share\\x",
            "//server/share", "\\\\?\\C:\\x", "\\\\?\\UNC\\s\\x", "a\0b", "a/b:stream", "x\n/y",
        ] {
            assert!(check_rel(bad).is_err(), "{bad:?} 는 거절돼야 한다");
        }
        assert_eq!(check_rel("").unwrap(), Vec::<String>::new());
        assert_eq!(check_rel("a/./b\\c/").unwrap(), vec!["a", "b", "c"]);
        assert_eq!(check_rel("한글/노트.md").unwrap().len(), 2);
        assert!(check_rel(&"a/".repeat(9)).is_err(), "깊이 8 초과");
        assert!(check_rel(&"a/".repeat(8)).is_ok());
    }

    #[test]
    fn read_and_list_refuse_escapes_and_absolute_paths() {
        let (d, root) = vault();
        fs::write(d.path().join("secret.md"), "비밀").unwrap();
        for bad in ["../secret.md", "..\\secret.md", "업무일지/../../secret.md"] {
            assert!(read(&root, bad).is_err(), "{bad}");
        }
        let abs = d.path().join("secret.md").to_string_lossy().into_owned();
        assert!(read(&root, &abs).is_err(), "절대 경로: {abs}");
        assert!(list(&root, "..").is_err());
        assert!(list(&root, &d.path().to_string_lossy()).is_err());
        assert!(read(&root, "00_시작.md\0.png").is_err());
    }

    #[cfg(windows)]
    fn junction(link: &Path, target: &Path) -> bool {
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    #[cfg(windows)]
    #[test]
    fn junction_pointing_outside_the_root_is_refused_and_hidden() {
        let (d, root) = vault();
        let outside = d.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("leak.md"), "유출").unwrap();
        if !junction(&root.join("업무일지/escape"), &outside) {
            eprintln!("정션을 만들 수 없어 건너뜀");
            return;
        }
        assert!(read(&root, "업무일지/escape/leak.md").is_err(), "정션 통한 읽기 거절");
        assert!(list(&root, "업무일지/escape").is_err(), "정션 통한 목록 거절");
        assert!(list(&root, "업무일지").unwrap().iter().all(|e| e.name != "escape"), "목록에도 안 보인다");
        assert_eq!(resolve_link(&root, "00_시작.md", "leak").unwrap(), None);
        // 루트 안을 가리키는 정션은 허용된다
        if junction(&root.join("업무일지/inside"), &root.join("업무일지")) {
            assert!(read(&root, "업무일지/inside/2026-12-17.md").is_ok());
        }
    }

    #[cfg(windows)]
    #[test]
    fn symlink_pointing_outside_is_refused_when_the_platform_allows_creating_one() {
        let (d, root) = vault();
        let outside = d.path().join("o2.md");
        fs::write(&outside, "유출").unwrap();
        if std::os::windows::fs::symlink_file(&outside, root.join("업무일지/link.md")).is_err() {
            eprintln!("심볼릭 링크 생성 권한이 없어 건너뜀(Windows 개발자 모드·관리자 필요)");
            return;
        }
        assert!(read(&root, "업무일지/link.md").is_err());
        assert!(list(&root, "업무일지").unwrap().iter().all(|e| e.name != "link.md"));
    }

    #[cfg(unix)]
    #[test]
    fn symlink_pointing_outside_is_refused() {
        let (d, root) = vault();
        let outside = d.path().join("o2.md");
        fs::write(&outside, "유출").unwrap();
        std::os::unix::fs::symlink(&outside, root.join("업무일지/link.md")).unwrap();
        std::os::unix::fs::symlink(d.path(), root.join("업무일지/dirlink")).unwrap();
        assert!(read(&root, "업무일지/link.md").is_err());
        assert!(list(&root, "업무일지/dirlink").is_err());
        assert!(list(&root, "업무일지").unwrap().iter().all(|e| e.name != "link.md" && e.name != "dirlink"));
    }

    #[test]
    fn list_filters_hidden_and_non_md_and_sorts_dirs_first() {
        let (_d, root) = vault();
        let top = list(&root, "").unwrap();
        let names: Vec<_> = top.iter().map(|e| (e.name.as_str(), e.is_dir)).collect();
        assert_eq!(names, vec![("AI작업법", true), ("업무일지", true), ("00_시작.md", false)]);
        let sub = list(&root, "업무일지").unwrap();
        assert_eq!(sub.iter().map(|e| e.rel.as_str()).collect::<Vec<_>>(), vec!["업무일지/2026-12-17.md", "업무일지/업무일지.md"]);
        assert!(list(&root, "00_시작.md").is_err(), "폴더가 아니면 거절");
    }

    #[test]
    fn list_is_capped_at_500() {
        let (_d, root) = vault();
        fs::create_dir_all(root.join("많음")).unwrap();
        for i in 0..520 {
            fs::write(root.join(format!("많음/{i:04}.md")), "x").unwrap();
        }
        assert_eq!(list(&root, "많음").unwrap().len(), MAX_ENTRIES);
    }

    #[test]
    fn read_splits_front_matter_and_handles_lists_quotes_and_crlf() {
        let (_d, root) = vault();
        let n = read(&root, "업무일지/2026-12-17.md").unwrap();
        assert_eq!((n.props["태그"].as_str(), n.body.as_str()), ("a", "본문"));
        fs::write(
            root.join("a.md"),
            "\u{feff}---\r\ntags:\r\n  - AI\r\n  - \"두번째\"\r\nalias: [x, 'y']\r\n제목: \"따옴표\"\r\n---\r\n# 본문\r\n끝",
        )
        .unwrap();
        let n = read(&root, "a.md").unwrap();
        assert_eq!(n.props["tags"], "AI, 두번째");
        assert_eq!(n.props["alias"], "x, y");
        assert_eq!(n.props["제목"], "따옴표");
        assert!(n.body.starts_with("# 본문"));
        // front matter가 없거나 닫히지 않으면 전부 본문
        fs::write(root.join("b.md"), "---\n제목: x\n본문뿐").unwrap();
        let n = read(&root, "b.md").unwrap();
        assert!(n.props.is_empty() && n.body.contains("본문뿐"));
        assert_eq!(read(&root, "00_시작.md").unwrap().rel, "00_시작.md");
    }

    #[test]
    fn read_rejects_big_non_utf8_non_md_and_directories() {
        let (_d, root) = vault();
        fs::write(root.join("big.md"), vec![b'a'; MAX_NOTE_BYTES as usize + 1]).unwrap();
        assert!(read(&root, "big.md").unwrap_err().contains("256KB"));
        fs::write(root.join("ok.md"), vec![b'a'; MAX_NOTE_BYTES as usize]).unwrap();
        assert!(read(&root, "ok.md").is_ok());
        fs::write(root.join("bin.md"), [0xff, 0xfe, 0x00, 0x80]).unwrap();
        assert!(read(&root, "bin.md").unwrap_err().contains("UTF-8"));
        assert!(read(&root, "업무일지/image.png").is_err());
        assert!(read(&root, "업무일지").is_err());
        assert!(read(&root, "없는.md").is_err());
    }

    #[test]
    fn resolve_link_finds_by_name_alias_heading_and_refuses_unsafe_links() {
        let (_d, root) = vault();
        fs::create_dir_all(root.join("해결사례")).unwrap();
        fs::write(root.join("해결사례/2026-12-17.md"), "다른 폴더의 같은 이름").unwrap();
        let r = |from: &str, l: &str| resolve_link(&root, from, l).unwrap();
        assert_eq!(r("00_시작.md", "업무일지").as_deref(), Some("업무일지/업무일지.md"));
        assert_eq!(r("00_시작.md", "업무일지|별칭").as_deref(), Some("업무일지/업무일지.md"));
        assert_eq!(r("00_시작.md", "업무일지#제목").as_deref(), Some("업무일지/업무일지.md"));
        assert_eq!(r("00_시작.md", "업무일지.md").as_deref(), Some("업무일지/업무일지.md"));
        assert_eq!(r("00_시작.md", "업무일지").as_deref(), Some("업무일지/업무일지.md"));
        // 같은 이름이 둘이면 보낸 노트와 같은 폴더가 먼저
        assert_eq!(r("해결사례/x.md", "2026-12-17").as_deref(), Some("해결사례/2026-12-17.md"));
        assert_eq!(r("업무일지/x.md", "2026-12-17").as_deref(), Some("업무일지/2026-12-17.md"));
        // 폴더가 지정된 링크
        assert_eq!(r("00_시작.md", "해결사례/2026-12-17").as_deref(), Some("해결사례/2026-12-17.md"));
        for bad in ["../x", "a/../x", "/abs", "\\abs", "C:\\x", "C:x", "", "|별칭", "#h", "없는노트", ".obsidian/app"] {
            assert_eq!(r("00_시작.md", bad), None, "{bad:?}");
        }
        assert!(resolve_link(&root, "../x.md", "업무일지").is_err(), "fromRel도 검사");
    }

    #[test]
    fn lessons_need_dont_field_and_parse_all_fields() {
        let (d, root) = vault();
        lesson_note(&root, "규칙1.md", NOTE);
        lesson_note(&root, "Lmux 실수기록.md", "---\ntags:\n  - AI\n프로젝트: Lmux\n---\n목차");
        lesson_note(&root, "빈값.md", "---\n하지 말 것:\n---\nx");
        let list = lessons_list(d.path(), &root, "").unwrap();
        assert_eq!(list.len(), 1, "목차·빈 값 노트는 제외");
        let l = &list[0];
        assert_eq!((l.id.as_str(), l.title.as_str()), ("AI작업법/실수기록/Lmux/규칙1.md", "규칙1"));
        assert_eq!((l.scope.as_str(), l.project.as_str(), l.status.as_str(), l.recur), ("프로젝트", "Lmux", "초안", 2));
        assert_eq!((l.when.as_str(), l.dont.as_str(), l.instead.as_str()), ("시안을 만들 때", "한 줄 상태로 표현", "노드별 상태"));
        assert_eq!(l.hash.len(), 16);
        assert!(!l.approved);
        let v = serde_json::to_value(l).unwrap();
        for k in ["id", "title", "scope", "project", "when", "dont", "instead", "status", "recur", "hash", "approved"] {
            assert!(v.get(k).is_some(), "{k}");
        }
    }

    #[test]
    fn project_scope_filter() {
        let (d, root) = vault();
        lesson_note(&root, "a.md", NOTE);
        lesson_note(&root, "b.md", "---\n범위: 전체\n하지 말 것: 전체 규칙\n---\n");
        lesson_note(&root, "c.md", "---\n범위: 프로젝트\n프로젝트: 광주\n하지 말 것: 광주 규칙\n---\n");
        let names = |p: &str| lessons_list(d.path(), &root, p).unwrap().iter().map(|l| l.title.clone()).collect::<Vec<_>>();
        assert_eq!(names(""), vec!["a", "b", "c"], "빈 프로젝트는 전체 목록");
        assert_eq!(names("Lmux"), vec!["a", "b"]);
        assert_eq!(names("lmux"), vec!["a", "b"], "대소문자 무시");
        assert_eq!(names("광주"), vec!["b", "c"]);
        assert_eq!(names("제주"), vec!["b"]);
    }

    #[test]
    fn approval_is_by_hash_and_editing_the_note_voids_it() {
        let (d, root) = vault();
        lesson_note(&root, "a.md", NOTE.replace("상태: 초안", "상태: 확인됨").as_str());
        let id = "AI작업법/실수기록/Lmux/a.md";
        // 노트의 `상태: 확인됨`만으로는 승인이 아니다
        let l = &lessons_list(d.path(), &root, "Lmux").unwrap()[0];
        assert_eq!((l.status.as_str(), l.approved), ("확인됨", false));
        assert!(lessons_active(d.path(), &root, "Lmux").unwrap().is_empty());
        approve_checked(d.path(), &root, id, None).unwrap();
        assert_eq!(lessons_active(d.path(), &root, "Lmux").unwrap().len(), 1);
        assert!(lessons_active(d.path(), &root, "광주").unwrap().is_empty(), "범위가 다르면 주입 안 함");
        // 승인 뒤 노트를 고치면 승인이 풀린다
        let before = fs::read_to_string(root.join(id)).unwrap();
        fs::write(root.join(id), before.replace("노드별 상태", "다른 대안")).unwrap();
        assert!(lessons_active(d.path(), &root, "Lmux").unwrap().is_empty());
        assert!(!lessons_list(d.path(), &root, "Lmux").unwrap()[0].approved);
        // 원래대로 되돌리면 같은 hash라 다시 승인 상태
        fs::write(root.join(id), &before).unwrap();
        assert_eq!(lessons_active(d.path(), &root, "Lmux").unwrap().len(), 1);
        lesson_revoke(d.path(), id).unwrap();
        assert!(lessons_active(d.path(), &root, "Lmux").unwrap().is_empty());
        lesson_revoke(d.path(), id).unwrap(); // 없어도 오류 아님
    }

    #[test]
    fn approve_never_modifies_notes_and_refuses_other_paths() {
        let (d, root) = vault();
        lesson_note(&root, "a.md", NOTE);
        let id = "AI작업법/실수기록/Lmux/a.md";
        let before = fs::read(root.join(id)).unwrap();
        approve_checked(d.path(), &root, id, None).unwrap();
        assert_eq!(fs::read(root.join(id)).unwrap(), before);
        assert!(approve_checked(d.path(), &root, "00_시작.md", None).is_err(), "실수 기록 폴더 밖");
        assert!(approve_checked(d.path(), &root, "AI작업법/실수기록/../../00_시작.md", None).is_err());
        assert!(approve_checked(d.path(), &root, "AI작업법/실수기록/Lmux/Lmux 실수기록.md", None).is_err(), "없는 노트");
        lesson_note(&root, "목차.md", "목차만");
        assert!(approve_checked(d.path(), &root, "AI작업법/실수기록/Lmux/목차.md", None).is_err(), "하지 말 것 없음");
    }

    #[test]
    fn expected_hash_mismatch_refuses_approval_and_corrupt_approvals_are_not_overwritten() {
        let (d, root) = vault();
        lesson_note(&root, "a.md", NOTE);
        let id = "AI작업법/실수기록/Lmux/a.md";
        let hash = lessons_list(d.path(), &root, "Lmux").unwrap()[0].hash.clone();
        let err = lesson_approve(d.path(), &root, id, "0000000000000000").unwrap_err();
        assert!(err.contains("노트가 바뀌었어요"));
        assert!(lessons_active(d.path(), &root, "Lmux").unwrap().is_empty());
        lesson_approve(d.path(), &root, id, &hash).unwrap();
        assert_eq!(lessons_active(d.path(), &root, "Lmux").unwrap().len(), 1);
        // 승인 파일이 깨지면 빈 목록으로 덮어쓰지 않고 오류
        fs::write(d.path().join(APPROVALS_FILE), "{깨짐").unwrap();
        assert!(approve_checked(d.path(), &root, id, None).is_err());
        assert!(lesson_revoke(d.path(), id).is_err());
        assert!(lessons_list(d.path(), &root, "Lmux").is_err());
        assert_eq!(fs::read_to_string(d.path().join(APPROVALS_FILE)).unwrap(), "{깨짐");
    }

    #[test]
    fn concurrent_approvals_do_not_lose_each_other() {
        let (d, root) = vault();
        let ids: Vec<String> = (0..6).map(|i| format!("n{i}.md")).collect();
        for n in &ids {
            lesson_note(&root, n, NOTE);
        }
        std::thread::scope(|s| {
            for n in &ids {
                let (dir, root) = (d.path().to_path_buf(), root.clone());
                s.spawn(move || approve_checked(&dir, &root, &format!("AI작업법/실수기록/Lmux/{n}"), None).unwrap());
            }
        });
        assert_eq!(lessons_active(d.path(), &root, "Lmux").unwrap().len(), 6);
    }

    #[test]
    fn is_md_survives_korean_emoji_and_extensionless_names() {
        for (n, want) in [("가나a", false), ("가나다", false), ("😀", false), ("😀a", false), ("노트.md", true), ("노트.MD", true), ("😀.md", true), ("md", false), (".md", false), ("a.md.png", false), ("", false), ("가.m", false)] {
            assert_eq!(is_md(n), want, "{n:?}");
        }
        let (_d, root) = vault();
        fs::write(root.join("업무일지/가나a"), "x").unwrap();
        fs::write(root.join("업무일지/😀"), "x").unwrap();
        fs::write(root.join("업무일지/😀.md"), "x").unwrap();
        let names: Vec<String> = list(&root, "업무일지").unwrap().into_iter().map(|e| e.name).collect();
        assert!(names.contains(&"😀.md".to_string()) && !names.contains(&"가나a".to_string()), "{names:?}");
        assert_eq!(resolve_link(&root, "00_시작.md", "😀").unwrap().as_deref(), Some("업무일지/😀.md"));
    }

    #[test]
    fn delivery_scope_blocks_unknown_projects_and_drops_project_rules_for_duplicate_names() {
        let p = |a: &str, b: &str| (a.to_string(), b.to_string());
        let list = vec![p("p1", "Lmux"), p("p2", "광주"), p("p3", " lmux ")];
        assert!(delivery_scope(&list, "없음").is_err());
        assert_eq!(delivery_scope(&list, "p2").unwrap().as_deref(), Some("광주"));
        assert_eq!(delivery_scope(&list, "p1").unwrap(), None, "이름이 겹치면 프로젝트 범위 없음");
        assert!(delivery_scope(&[p("p9", "  ")], "p9").is_err(), "이름 없음");
        let (d, root) = vault();
        lesson_note(&root, "a.md", NOTE);
        lesson_note(&root, "b.md", &NOTE.replace("범위: 프로젝트", "범위: 전체"));
        for n in ["a", "b"] {
            approve_checked(d.path(), &root, &format!("AI작업법/실수기록/Lmux/{n}.md"), None).unwrap();
        }
        let ids = |p: Option<&str>| lessons_for_delivery(d.path(), &root, p).unwrap().into_iter().map(|l| l.title).collect::<Vec<_>>();
        assert_eq!(ids(Some("Lmux")), vec!["a", "b"]);
        assert_eq!(ids(None), vec!["b"], "전체 범위만");
        assert_eq!(ids(Some("  ")), vec!["b"], "빈 이름은 전체 조회가 아니다");
        assert_eq!(ids(Some("광주")), vec!["b"]);
    }

    #[test]
    fn missing_lesson_folder_is_an_empty_list() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("v");
        fs::create_dir_all(&root).unwrap();
        assert!(lessons_list(d.path(), &root, "").unwrap().is_empty());
    }

    #[test]
    fn set_root_requires_an_existing_folder_and_persists() {
        let d = tempfile::tempdir().unwrap();
        let data = d.path().join("data");
        let root = d.path().join("v");
        fs::create_dir_all(&root).unwrap();
        assert_eq!(get_root(&data), None);
        assert!(set_root(&data, "").is_err());
        assert!(set_root(&data, &d.path().join("없음").to_string_lossy()).is_err());
        fs::write(d.path().join("f.txt"), "x").unwrap();
        assert!(set_root(&data, &d.path().join("f.txt").to_string_lossy()).is_err(), "파일은 거절");
        assert!(set_root(&data, "a\0b").is_err());
        let saved = set_root(&data, &root.to_string_lossy()).unwrap();
        assert!(!saved.starts_with(r"\\?\C"), "{saved}");
        assert_eq!(get_root(&data), Some(PathBuf::from(&saved)));
        // 저장한 값으로 다시 읽을 수 있다
        assert!(list(&get_root(&data).unwrap(), "").is_ok());
    }

    #[test]
    fn rule_line_is_one_line_without_note_markup() {
        let mut l = lesson_from("a.md", NOTE.as_bytes()).unwrap();
        assert_eq!(rule_line(&l), "[프로젝트] 한 줄 상태로 표현 → 노드별 상태");
        l.instead.clear();
        l.scope = "전체".into();
        assert_eq!(rule_line(&l), "[전체] 한 줄 상태로 표현");
    }

    fn wvault() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join(".obsidian")).unwrap();
        fs::write(d.path().join(".obsidian/a.md"), "x").unwrap();
        fs::write(d.path().join("a.md"), "---\nk: v\n---\n본문\n").unwrap();
        fs::write(d.path().join("t.txt"), "x").unwrap();
        d
    }

    #[test]
    fn write_saves_and_returns_new_hash() {
        let d = wvault();
        let n = read(d.path(), "a.md").unwrap();
        assert!(n.raw.starts_with("---\nk: v"));
        let h = write(d.path(), "a.md", "새 내용\n", &n.hash, None).unwrap();
        assert_eq!(fs::read_to_string(d.path().join("a.md")).unwrap(), "새 내용\n");
        assert_eq!(read(d.path(), "a.md").unwrap().hash, h);
        assert!(!d.path().read_dir().unwrap().any(|e| e.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
    }

    #[test]
    fn write_rejects_stale_hash_without_overwriting() {
        let d = wvault();
        let n = read(d.path(), "a.md").unwrap();
        fs::write(d.path().join("a.md"), "외부 수정").unwrap();
        let e = write(d.path(), "a.md", "덮어쓰기", &n.hash, None).unwrap_err();
        assert!(e.contains("다른 곳에서 바뀌었어요"));
        assert_eq!(fs::read_to_string(d.path().join("a.md")).unwrap(), "외부 수정");
    }

    #[test]
    fn write_keeps_crlf() {
        let d = wvault();
        fs::write(d.path().join("a.md"), "한\r\n줄\r\n").unwrap();
        let n = read(d.path(), "a.md").unwrap();
        write(d.path(), "a.md", "가\n나\r\n다", &n.hash, None).unwrap();
        assert_eq!(fs::read(d.path().join("a.md")).unwrap(), "가\r\n나\r\n다".as_bytes());
    }

    #[test]
    fn write_rejects_bad_targets() {
        let d = wvault();
        let h = |r: &str| hash16(&fs::read(d.path().join(r)).unwrap_or_default());
        for (rel, why) in [("new.md", "새 파일"), ("t.txt", "비 md"), ("../a.md", "탈출"), (".obsidian/a.md", ".obsidian"), ("/a.md", "절대"), ("", "루트")] {
            assert!(write(d.path(), rel, "x", &h(rel), None).is_err(), "{why}");
        }
        assert!(!d.path().join("new.md").exists());
        assert_eq!(fs::read_to_string(d.path().join(".obsidian/a.md")).unwrap(), "x");
        let n = read(d.path(), "a.md").unwrap();
        assert!(write(d.path(), "a.md", "a\0b", &n.hash, None).is_err());
    }

    #[test]
    fn write_rejects_too_big() {
        let d = wvault();
        let n = read(d.path(), "a.md").unwrap();
        let big = "a".repeat(MAX_NOTE_BYTES as usize + 1);
        assert!(write(d.path(), "a.md", &big, &n.hash, None).unwrap_err().contains("너무 커요"));
        assert_eq!(fs::read_to_string(d.path().join("a.md")).unwrap(), "---\nk: v\n---\n본문\n");
    }

    #[cfg(unix)]
    #[test]
    fn write_rejects_symlink_escape() {
        let d = wvault();
        let out = tempfile::tempdir().unwrap();
        fs::write(out.path().join("o.md"), "밖").unwrap();
        std::os::unix::fs::symlink(out.path().join("o.md"), d.path().join("l.md")).unwrap();
        assert!(write(d.path(), "l.md", "x", &hash16("밖".as_bytes())).is_err());
        assert_eq!(fs::read_to_string(out.path().join("o.md")).unwrap(), "밖");
    }

    #[test]
    fn save_rejects_changed_root_and_backs_up_originals() {
        let d = wvault();
        let data = tempfile::tempdir().unwrap();
        set_root(data.path(), &d.path().to_string_lossy()).unwrap();
        let shown = get_root(data.path()).unwrap().to_string_lossy().into_owned();
        let n = read(d.path(), "a.md").unwrap();
        let e = save(data.path(), "D:\\다른보관함", "a.md", "x", &n.hash).unwrap_err();
        assert!(e.contains("보관함이 바뀌었어요"));
        assert_eq!(fs::read_to_string(d.path().join("a.md")).unwrap(), "---\nk: v\n---\n본문\n");
        let mut h = n.hash;
        for i in 0..25 {
            h = save(data.path(), &shown, "a.md", &format!("v{i}"), &h).unwrap();
        }
        let bk: Vec<_> = fs::read_dir(data.path().join("vault-backups")).unwrap().flatten().collect();
        assert_eq!(bk.len(), BACKUP_KEEP);
        let texts: Vec<String> = bk.iter().map(|e| fs::read_to_string(e.path()).unwrap()).collect();
        assert!(texts.contains(&"v23".to_string()) && !texts.contains(&"---\nk: v\n---\n본문\n".to_string()));
    }
}
