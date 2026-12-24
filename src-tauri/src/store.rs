//! 앱 데이터 폴더의 JSON 상태(프로젝트·세션 기록). 사용자의 프로젝트 폴더에는 쓰지 않는다.

use crate::agent::Agent;
use crate::layout::{Node, SavedLayout};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const FILE: &str = "state.json";
const LOCK_FILE: &str = "state.lock";
/// 다른 프로세스가 파일을 열고 있을 때의 Windows 오류 번호.
const SHARING_VIOLATION: i32 = 32;
const FOLDER_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_STUCK: usize = 32;
const VERSION: u32 = 1;
const MAX_LAYOUTS: usize = 20;
const MAX_LAYOUT_NAME: usize = 40;
/// 프로젝트·세션 이름의 최대 글자 수.
pub const MAX_NAME: usize = 60;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Svn,
    Git,
    Folder,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub path: String,
    pub kind: Kind,
    pub default_shell: String,
    pub default_agent: Agent,
    /// 등록할 때 읽은 실제 경로. 같은 폴더를 다시 등록하는지 비교한다.
    #[serde(default)]
    pub identity: String,
    /// 켜면 새 세션마다 별도 작업 폴더(git worktree)에서 일한다. Git 프로젝트에서만 켤 수 있다.
    #[serde(default)]
    pub worktree: bool,
    /// 변경 사항에서 숨길 것. `src/upload/`(그 폴더) · `/upload/`(이름이 같은 모든 폴더) · `*.log`(확장자) · `a/b.txt`(파일).
    #[serde(default)]
    pub hidden_paths: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SessionRecord {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub shell: String,
    pub agent: Agent,
    #[serde(default)]
    pub custom_command: String,
    /// 에이전트(Claude·Codex)가 정한 대화 ID. 다시 시작할 때 이어받는 데 쓴다.
    #[serde(default)]
    pub agent_session: Option<String>,
    /// worktree 방식으로 만든 세션의 작업 폴더. 없으면 프로젝트 폴더에서 일한다.
    #[serde(default)]
    pub worktree_path: Option<String>,
    /// WSL 세션이 매달린 tmux pane(`%N`). pane 번호(index)는 pane을 닫으면 바뀌어 쓰지 않는다.
    #[serde(default)]
    pub tmux_pane_id: Option<String>,
    #[serde(default)]
    pub tmux_session_name: Option<String>,
    /// 이 세션만 쓰는 Claude 계정(로그인 이메일, 소문자). 없으면 그 위치(Windows·WSL)의 기본 로그인.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// 워크플로가 지정한 모델(`--model`/`-m`). 비어 있으면 에이전트 기본값.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    /// Codex만: 읽기 전용 샌드박스(`-s read-only`)로 시작한다.
    #[serde(default, skip_serializing_if = "is_false")]
    pub readonly: bool,
    /// 워크플로 규칙(시스템 지침)이 있는 세션. 규칙 파일을 못 읽으면 지침 없이 띄우지 않는다(파일·폴더가 사라져도 이 기록은 남는다).
    #[serde(default, skip_serializing_if = "is_false")]
    pub rules_needed: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// 모바일 기기 접근 권한.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MobilePermission {
    /// 조회만 허용.
    View,
    /// 조회 + 터미널 입력 허용.
    Input,
}

/// 등록된 모바일 기기.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MobileDevice {
    pub id: String,
    pub name: String,
    /// SHA-256 해시 (평문 token은 저장하지 않음).
    pub token_hash: String,
    pub permission: MobilePermission,
    pub registered_ms: u64,
    pub last_seen_ms: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    // 알림
    pub notify_waiting: bool,
    pub notify_done: bool,
    pub notify_error: bool,
    pub notify_conflict: bool,
    pub notify_context: bool,
    pub notify_context_threshold: u8,
    /// 작업 중인데 출력이 `stall_minutes`분 없으면 PC 알림(`stall.rs`). 옛 저장 파일에는 없어 기본값(켬)으로 읽는다.
    #[serde(default = "default_true")]
    pub notify_stall: bool,
    /// 멈춤으로 볼 출력 없음 시간(분). 0이면 감지를 끈다. 1~120.
    #[serde(default = "default_stall_minutes")]
    pub stall_minutes: u32,
    // 화면
    pub theme: String,
    pub language: String,
    pub density: String,
    pub terminal_font: String,
    pub terminal_font_size: u8,
    pub terminal_line_height: f32,
    pub cursor_shape: String,
    /// 줄 간격 기본값 정정(1.6→1.25)을 이미 했는지. 옛 저장 파일에는 없어 `false`로 읽힌다.
    #[serde(default)]
    pub line_height_migrated: bool,
    // 성능
    pub webgl: bool,
    pub hide_inactive: bool,
    pub scrollback_lines: u32,
    pub prevent_sleep: bool,
    pub minimize_to_tray: bool,
    pub restore_sessions: bool,
    /// 계정 사용량 갱신 주기(초). 30·60·300 중 하나.
    #[serde(default = "default_usage_refresh_secs")]
    pub usage_refresh_secs: u32,
    /// 한도(100%)에 닿으면 다른 보관 계정으로 전환을 예약한다(`claude_switch::auto_tick`). 기본 꺼짐.
    #[serde(default)]
    pub auto_switch_claude: bool,
    #[serde(default)]
    pub auto_switch_codex: bool,
    /// 자동 전환 후보에서 잠시 뺀 보관 계정(`<claude|codex>|<범위>|<계정>`).
    #[serde(default)]
    pub auto_switch_paused: Vec<String>,
    /// 워크플로·옵시디언 메뉴 사용(홈 화면). 옛 저장 파일에는 없어 기본값(켬)으로 읽는다.
    #[serde(default = "default_true")]
    pub workflow_enabled: bool,
    /// 새 버전을 뒤에서 내려받고 다음에 켤 때 설치한다(`update`). 옛 저장 파일에는 없어 기본값(켬)으로 읽는다.
    #[serde(default = "default_true")]
    pub auto_update: bool,
    /// "지금 설치"를 눌러도 일하는 에이전트가 끝날 때까지 기다린다.
    #[serde(default = "default_true")]
    pub defer_update: bool,
}

fn default_usage_refresh_secs() -> u32 {
    30
}

fn default_true() -> bool {
    true
}

fn default_stall_minutes() -> u32 {
    10
}

impl Settings {
    /// 예전에 저장된 값을 지금 뜻으로 바꾼다. 줄 간격 1.6은 설정 화면을 만들 때의 기본값이고 터미널에는
    /// 적용된 적이 없다(터미널은 1.25로 그렸다). 설정을 적용하기 시작해도 모양이 바뀌지 않게 1.25로 본다.
    pub fn normalized(mut self) -> Self {
        if !self.line_height_migrated {
            if (self.terminal_line_height - 1.6).abs() < 1e-6 {
                self.terminal_line_height = 1.25;
            }
            self.line_height_migrated = true;
        }
        self
    }

    /// 설정 화면의 범위(글자 8~24px, 줄 간격 1.0~3.0) 안으로 맞춘다.
    pub fn sanitized(mut self) -> Self {
        self.terminal_font_size = self.terminal_font_size.clamp(8, 24);
        self.terminal_line_height = if self.terminal_line_height.is_finite() {
            self.terminal_line_height.clamp(1.0, 3.0)
        } else {
            1.25
        };
        if ![30, 60, 300].contains(&self.usage_refresh_secs) {
            self.usage_refresh_secs = default_usage_refresh_secs();
        }
        if self.stall_minutes != 0 {
            self.stall_minutes = self.stall_minutes.clamp(1, 120);
        }
        self
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            notify_waiting: true,
            notify_done: true,
            notify_error: true,
            notify_conflict: true,
            notify_context: true,
            notify_context_threshold: 80,
            notify_stall: true,
            stall_minutes: default_stall_minutes(),
            theme: "dark".into(),
            language: "ko".into(),
            density: "normal".into(),
            terminal_font: "JetBrains Mono".into(),
            terminal_font_size: 13,
            terminal_line_height: 1.25,
            cursor_shape: "block".into(),
            line_height_migrated: true,
            webgl: true,
            hide_inactive: true,
            scrollback_lines: 10000,
            prevent_sleep: true,
            minimize_to_tray: true,
            restore_sessions: true,
            usage_refresh_secs: default_usage_refresh_secs(),
            auto_switch_claude: false,
            auto_switch_codex: false,
            auto_switch_paused: Vec::new(),
            workflow_enabled: true,
            auto_update: true,
            defer_update: true,
        }
    }
}

/// 사이드바에서 묶은 세션들. 묶음을 열면 묶인 개수만큼 화면이 나뉜다.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionGroup {
    pub id: String,
    pub project_id: String,
    pub name: String,
    /// 화면에 나뉘는 순서이기도 하다.
    pub members: Vec<String>,
}

/// 한 묶음의 최대 세션 수(화면 분할 최대 수와 같다).
pub const MAX_GROUP: usize = 8;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub version: u32,
    pub next_id: u64,
    pub projects: Vec<Project>,
    pub sessions: Vec<SessionRecord>,
    /// 마지막으로 본 화면 배치.
    #[serde(default)]
    pub layout: Option<Node>,
    #[serde(default)]
    pub saved_layouts: Vec<SavedLayout>,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub last_running: Vec<String>,
    #[serde(default)]
    pub mobile_devices: Vec<MobileDevice>,
    #[serde(default)]
    pub groups: Vec<SessionGroup>,
    /// 저장할 때마다 1씩 늘어난다. 화면이 늦게 도착한 옛 응답으로 새 상태를 덮어쓰지 않게 거르는 데 쓴다.
    #[serde(default)]
    pub rev: u64,
}

impl State {
    /// 없는 세션·다른 프로젝트 세션·겹친 세션을 빼고, 2개 미만이거나 8개를 넘는 묶음은 없앤다.
    /// 세션·프로젝트를 지운 뒤와 저장 파일을 열 때 부른다.
    fn prune_groups(&mut self) {
        let mut used = std::collections::HashSet::new();
        let mut ids = std::collections::HashSet::new();
        let groups = std::mem::take(&mut self.groups);
        self.groups = groups
            .into_iter()
            .filter_map(|mut g| {
                // 없는 세션·남에게 선점된 세션·같은 묶음의 중복을 먼저 정리한 뒤 개수를 본다.
                let mut mine = std::collections::HashSet::new();
                g.members.retain(|m| {
                    !used.contains(m)
                        && self.sessions.iter().any(|s| &s.id == m && s.project_id == g.project_id)
                        && mine.insert(m.clone())
                });
                if !(2..=MAX_GROUP).contains(&g.members.len()) || ids.contains(&g.id) {
                    return None;
                }
                // 살아남은 묶음만 번호와 멤버를 선점한다. 이름이 비었거나 길면 고쳐 저장 검증과 어긋나지 않게 한다.
                ids.insert(g.id.clone());
                used.extend(g.members.iter().cloned());
                let name: String = g.name.trim().chars().take(60).collect();
                g.name = if name.is_empty() { "묶음".into() } else { name };
                Some(g)
            })
            .collect();
    }
}

impl Default for State {
    fn default() -> Self {
        State {
            version: VERSION,
            next_id: 1,
            projects: Vec::new(),
            sessions: Vec::new(),
            layout: None,
            saved_layouts: Vec::new(),
            settings: Settings::default(),
            last_running: Vec::new(),
            mobile_devices: Vec::new(),
            groups: Vec::new(),
            rev: 0,
        }
    }
}

/// 가장 가까운 상위 폴더의 `.svn`·`.git`으로 판단한다.
pub fn detect_kind(path: &Path) -> Kind {
    for dir in path.ancestors() {
        if dir.join(".svn").is_dir() {
            return Kind::Svn;
        }
        // 워크트리의 `.git`은 파일이다.
        if dir.join(".git").exists() {
            return Kind::Git;
        }
    }
    Kind::Folder
}

/// 등록하려는 폴더를 읽은 결과.
pub struct Folder {
    pub path: String,
    pub identity: String,
    pub kind: Kind,
}

/// 시간 초과한 뒤 아직 끝나지 않은 조회. 폴더마다 몇 개인지 센다.
type Stuck = Mutex<BTreeMap<String, usize>>;

/// `work`를 따로 실행해 `limit`까지만 기다린다. 응답 없는 네트워크 경로는 그대로 두고 돌아온다.
pub fn within<T: Send + 'static>(
    limit: Duration,
    stuck: &'static Stuck,
    path: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    let key = path.trim_end_matches(['\\', '/']).to_lowercase();
    let list = move || stuck.lock().unwrap_or_else(PoisonError::into_inner);
    {
        // 막힌 조회는 OS가 포기할 때까지 남는다. 같은 폴더는 다시 읽지 않고, 전체 수에도 한도를 둔다.
        // 다른 폴더의 조회는 막지 않는다.
        let waiting = list();
        if waiting.contains_key(&key) || waiting.values().sum::<usize>() >= MAX_STUCK {
            return Err("이전 폴더 확인이 아직 끝나지 않았어요. 잠시 뒤 다시 시도하세요".into());
        }
    }
    let (done, result) = channel();
    thread::spawn(move || done.send(work()));
    match result.recv_timeout(limit) {
        Ok(value) => Ok(value),
        Err(_) => {
            *list().entry(key.clone()).or_default() += 1;
            // 끝날 때까지 기다렸다가 목록에서 뺀다.
            thread::spawn(move || {
                let _ = result.recv();
                let mut waiting = list();
                if let Some(count) = waiting.get_mut(&key) {
                    *count -= 1;
                    if *count == 0 {
                        waiting.remove(&key);
                    }
                }
            });
            Err("폴더가 응답하지 않아요. 연결을 확인해 주세요".into())
        }
    }
}

/// worktree 방식을 쓸 수 있는 프로젝트인지. 저장소 최상위 폴더의 Git 프로젝트여야 한다.
/// 하위 폴더만 등록하면 worktree 루트와 세션 시작 위치가 어긋난다.
pub fn worktree_allowed(kind: Kind, path: &str) -> Result<(), String> {
    if kind != Kind::Git {
        return Err("Git 프로젝트에서만 worktree 방식을 쓸 수 있어요".into());
    }
    if !Path::new(path).join(".git").exists() {
        return Err("저장소 최상위 폴더를 프로젝트로 등록해야 worktree 방식을 쓸 수 있어요".into());
    }
    Ok(())
}

/// 등록하려는 폴더를 읽는다. 저장 상태를 잠그기 전에 부른다.
pub fn inspect(path: &str) -> Result<Folder, String> {
    let path = path.trim().to_string();
    static STUCK: Stuck = Mutex::new(BTreeMap::new());
    let key = path.clone();
    within(FOLDER_TIMEOUT, &STUCK, &key, move || read_folder(&path))?
}

fn read_folder(path: &str) -> Result<Folder, String> {
    let given = Path::new(path);
    if !given.is_absolute() || !given.is_dir() {
        return Err(format!("있는 폴더의 전체 경로를 골라 주세요: {path}"));
    }
    // 끝의 구분자와 `/`를 정리한다.
    let folder: PathBuf = given.components().collect();
    let path = folder.to_string_lossy().into_owned();
    Ok(Folder {
        identity: identity(&path),
        kind: detect_kind(&folder),
        path,
    })
}

pub struct Store {
    dir: PathBuf,
    state: State,
    /// 저장하면 기존 데이터를 잃는 상황이면 그 이유.
    locked: Option<String>,
    used_elsewhere: bool,
    /// 열어 둔 동안 다른 앱 인스턴스가 같은 데이터를 쓰지 못하게 하는 잠금.
    _lock: Option<fs::File>,
}

#[derive(Deserialize)]
struct Version {
    version: u32,
}

/// 읽은 상태, 저장을 막을 이유, 사용자에게 보여 줄 경고.
fn load(dir: &Path) -> (State, Option<String>, Option<String>) {
    let file = dir.join(FILE);
    let locked = |reason: String| (State::default(), Some(reason.clone()), Some(reason));
    let text = match fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (State::default(), None, None);
        }
        Err(error) => {
            return locked(format!(
                "저장 파일을 읽지 못해 변경을 저장하지 않아요: {} ({error})",
                file.display()
            ));
        }
    };
    if serde_json::from_str::<Version>(&text).is_ok_and(|v| v.version > VERSION) {
        return locked(format!(
            "더 새 버전의 Lmux가 만든 저장 파일이라 변경을 저장하지 않아요: {}",
            file.display()
        ));
    }
    match serde_json::from_str::<State>(&text) {
        Ok(mut state) => {
            // 그릴 수 없는 배치만 버리고 목록은 살린다.
            state.layout = state.layout.filter(|tree| tree.check().is_ok());
            state.saved_layouts.retain(|s| s.tree.check().is_ok());
            state.prune_groups();
            (state, None, None)
        }
        Err(error) => {
            let seconds = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let kept = dir.join(format!("{FILE}.broken-{seconds}"));
            match fs::rename(&file, &kept) {
                Ok(()) => (
                    State::default(),
                    None,
                    Some(format!(
                        "저장 파일이 깨져 빈 목록으로 시작해요. 원본: {} ({error})",
                        kept.display()
                    )),
                ),
                Err(rename) => locked(format!(
                    "깨진 저장 파일을 옮기지 못해 변경을 저장하지 않아요: {} ({rename})",
                    file.display()
                )),
            }
        }
    }
}

/// 다른 곳에서 쓰는 중인 파일은 옮기거나 고치지 않고 읽기만 한다.
fn load_readonly(dir: &Path, error: std::io::Error) -> (State, Option<String>, Option<String>) {
    let reason = if in_use(&error) {
        "다른 Lmux 창이 같은 데이터를 쓰고 있어요. 이 창은 다시 열기 전까지 저장과 세션 시작을 하지 않아요".into()
    } else {
        format!(
            "저장 폴더를 쓸 수 없어 변경을 저장하지 않아요: {} ({error})",
            dir.display()
        )
    };
    let state = fs::read_to_string(dir.join(FILE))
        .ok()
        .and_then(|text| serde_json::from_str::<State>(&text).ok())
        .filter(|state| state.version <= VERSION)
        .map(|mut state| {
            state.layout = state.layout.filter(|tree| tree.check().is_ok());
            state.saved_layouts.retain(|s| s.tree.check().is_ok());
            state.prune_groups();
            state
        })
        .unwrap_or_default();
    (state, Some(reason.clone()), Some(reason))
}

fn in_use(error: &std::io::Error) -> bool {
    error.raw_os_error() == Some(SHARING_VIOLATION)
}

fn acquire(dir: &Path) -> std::io::Result<fs::File> {
    fs::create_dir_all(dir)?;
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(dir.join(LOCK_FILE))
}

fn write(dir: &Path, state: &State) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let temp = dir.join(format!("{FILE}.tmp"));
    let mut file = fs::File::create(&temp)?;
    file.write_all(&serde_json::to_vec_pretty(state)?)?;
    file.sync_all()?;
    drop(file);
    // 쓰다가 끊겨도 이전 파일이 남는다.
    fs::rename(temp, dir.join(FILE))
}

/// 앞뒤 공백을 지운 이름. 비었거나 `MAX_NAME`자를 넘으면 오류.
fn checked_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(format!("이름은 1~{MAX_NAME}자로 입력해 주세요"));
    }
    Ok(name.into())
}

/// 에이전트에 맞는 직접 입력 명령(직접 입력이 아니면 빈 문자열). 프로세스를 멈추기 **전에** 부를 수 있게 따로 둔다.
pub fn checked_agent_command(agent: Agent, custom_command: &str) -> Result<String, String> {
    let custom = custom_command.trim();
    if agent != Agent::Custom {
        return Ok(String::new());
    }
    if custom.is_empty() || custom.chars().any(char::is_control) {
        return Err("실행할 명령을 입력해 주세요(한 줄, 제어 문자 없이)".into());
    }
    Ok(custom.into())
}

impl Store {
    /// 두 번째 값은 사용자에게 보여 줄 경고.
    pub fn open(dir: &Path) -> (Store, Option<String>) {
        let mut used_elsewhere = false;
        let (lock, (state, locked, warning)) = match acquire(dir) {
            Ok(lock) => (Some(lock), load(dir)),
            Err(error) => {
                used_elsewhere = in_use(&error);
                (None, load_readonly(dir, error))
            }
        };
        let store = Store {
            dir: dir.into(),
            state,
            locked,
            used_elsewhere,
            _lock: lock,
        };
        (store, warning)
    }

    /// 순차 id 카운터를 `min` 이상으로 올린다(내리지 않는다). 저장은 다음 변경 때 함께 된다.
    pub fn raise_next_id(&mut self, min: u64) {
        self.state.next_id = self.state.next_id.max(min);
    }

    /// 이 인스턴스가 데이터를 바꿔도 되는지(두 번째 인스턴스·저장 불가 상태가 아닐 때).
    pub fn writable(&self) -> bool {
        self.locked.is_none()
    }

    /// 살아 있는 묶음·세션 목록을 믿고 진행 기록(Run)을 정리해도 되는지.
    /// 읽기 전용이면 아니다. 손상 복구로 빈 상태가 된 경우는 호출 쪽이 생존 키가 비었는지로 막는다.
    pub fn runs_prunable(&self) -> bool {
        self.locked.is_none()
    }

    /// 다른 앱 인스턴스가 이 데이터를 쓰고 있는지.
    pub fn used_elsewhere(&self) -> bool {
        self.used_elsewhere
    }

    /// 이 인스턴스가 데이터 잠금을 갖고 있는지.
    /// 훅 파일 쓰기·삭제를 허용할지 판단할 때 사용한다.
    pub fn owns_lock(&self) -> bool {
        self._lock.is_some()
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// 복사본을 바꿔 저장에 성공했을 때만 반영한다.
    fn change<T>(&mut self, f: impl FnOnce(&mut State) -> Result<T, String>) -> Result<T, String> {
        if let Some(reason) = &self.locked {
            return Err(reason.clone());
        }
        let mut next = self.state.clone();
        let value = f(&mut next)?;
        next.rev = next.rev.wrapping_add(1);
        write(&self.dir, &next).map_err(|e| format!("저장하지 못했어요: {e}"))?;
        self.state = next;
        Ok(value)
    }

    pub fn add_project(
        &mut self,
        name: &str,
        folder: Folder,
        default_shell: &str,
        default_agent: Agent,
    ) -> Result<Project, String> {
        let Folder {
            path,
            identity,
            kind,
        } = folder;
        let folder = PathBuf::from(&path);
        let name = match name.trim() {
            "" => folder
                .file_name()
                .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned()),
            name => name.into(),
        };
        self.change(|state| {
            let lower = path.to_lowercase();
            // 식별값이 없는 예전 기록만 경로 글자로 비교한다.
            if let Some(same) = state.projects.iter().find(|p| {
                if p.identity.is_empty() {
                    p.path.to_lowercase() == lower
                } else {
                    p.identity == identity
                }
            }) {
                return Err(format!("이미 등록한 폴더예요: {}", same.name));
            }
            let project = Project {
                id: next_id(state, "p"),
                name,
                path,
                kind,
                default_shell: default_shell.into(),
                default_agent,
                identity,
                worktree: false,
                hidden_paths: vec![],
            };
            state.projects.push(project.clone());
            Ok(project)
        })
    }

    /// 등록만 지운다. 함께 지운 세션 id를 돌려준다.
    pub fn remove_project(&mut self, id: &str) -> Result<Vec<String>, String> {
        self.change(|state| {
            let before = state.projects.len();
            state.projects.retain(|p| p.id != id);
            if state.projects.len() == before {
                return Err("프로젝트가 없어요".into());
            }
            let removed = state
                .sessions
                .iter()
                .filter(|s| s.project_id == id)
                .map(|s| s.id.clone())
                .collect();
            state.sessions.retain(|s| s.project_id != id);
            state.prune_groups();
            Ok(removed)
        })
    }

    pub fn add_session(
        &mut self,
        project_id: &str,
        name: &str,
        shell: &str,
        agent: Agent,
        custom_command: &str,
    ) -> Result<SessionRecord, String> {
        let custom = custom_command.trim();
        if agent == Agent::Custom && custom.is_empty() {
            return Err("실행할 명령을 입력해 주세요".into());
        }
        self.change(|state| {
            if !state.projects.iter().any(|p| p.id == project_id) {
                return Err("프로젝트가 없어요".into());
            }
            let id = next_id(state, "s");
            let name = match name.trim() {
                "" => {
                    let count = state
                        .sessions
                        .iter()
                        .filter(|s| s.project_id == project_id)
                        .count();
                    format!("세션 {}", count + 1)
                }
                name => name.into(),
            };
            let session = SessionRecord {
                id,
                project_id: project_id.into(),
                name,
                shell: shell.into(),
                agent,
                custom_command: if agent == Agent::Custom {
                    custom.into()
                } else {
                    String::new()
                },
                agent_session: None,
                worktree_path: None,
                tmux_pane_id: None,
                tmux_session_name: None,
                account: None,
                model: String::new(),
                readonly: false,
                rules_needed: false,
            };
            state.sessions.push(session.clone());
            Ok(session)
        })
    }

    pub fn remove_session(&mut self, id: &str) -> Result<(), String> {
        self.change(|state| {
            let before = state.sessions.len();
            state.sessions.retain(|s| s.id != id);
            if state.sessions.len() == before {
                return Err("세션이 없어요".into());
            }
            state.prune_groups();
            Ok(())
        })
    }

    /// 묶음 전체를 바꾼다. 규칙(같은 프로젝트·세션당 한 묶음·2~8개)을 어기면 아무것도 저장하지 않는다.
    pub fn set_groups(&mut self, groups: Vec<SessionGroup>) -> Result<(), String> {
        self.change(|state| {
            let mut ids = std::collections::HashSet::new();
            let mut used = std::collections::HashSet::new();
            for g in &groups {
                let name = g.name.trim();
                if name.is_empty() || name.chars().count() > 60 {
                    return Err("묶음 이름은 1~60자여야 해요".into());
                }
                if !ids.insert(g.id.as_str()) {
                    return Err("묶음 번호가 겹쳐요".into());
                }
                if !(2..=MAX_GROUP).contains(&g.members.len()) {
                    return Err("세션은 한 묶음에 최대 8개까지 넣을 수 있어요".into());
                }
                for m in &g.members {
                    let session = state.sessions.iter().find(|s| &s.id == m).ok_or("없는 세션이 묶음에 있어요")?;
                    if session.project_id != g.project_id {
                        return Err("다른 프로젝트의 세션과는 묶을 수 없어요".into());
                    }
                    if !used.insert(m.as_str()) {
                        return Err("한 세션은 한 묶음에만 넣을 수 있어요".into());
                    }
                }
            }
            state.groups = groups;
            Ok(())
        })
    }

    /// 프로젝트의 worktree 방식을 켜거나 끈다. 저장소 최상위 폴더의 Git 프로젝트만 켤 수 있다.
    /// 끄거나 켜도 이미 만든 세션의 작업 폴더는 그대로다.
    pub fn set_project_worktree(&mut self, id: &str, on: bool) -> Result<(), String> {
        if on {
            let project = self
                .state()
                .projects
                .iter()
                .find(|p| p.id == id)
                .ok_or("프로젝트가 없어요")?;
            worktree_allowed(project.kind, &project.path)?;
        }
        self.change(|state| {
            let project = state
                .projects
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or("프로젝트가 없어요")?;
            project.worktree = on;
            Ok(())
        })
    }

    /// 변경 사항에서 숨길 규칙을 바꾼다. 빈 규칙은 모든 파일을 숨기므로 받지 않는다.
    pub fn set_project_hidden(&mut self, id: &str, mut rules: Vec<String>) -> Result<(), String> {
        if rules.iter().any(|r| r.trim_matches(['/', '*', '.', ' ']).is_empty()) {
            return Err("숨길 폴더나 확장자를 적어 주세요".into());
        }
        let mut seen = std::collections::HashSet::new();
        rules.retain(|r| seen.insert(r.clone()));
        self.change(|state| {
            let project = state.projects.iter_mut().find(|p| p.id == id).ok_or("프로젝트가 없어요")?;
            project.hidden_paths = rules;
            Ok(())
        })
    }

    pub fn set_session_worktree(&mut self, id: &str, path: &str) -> Result<(), String> {
        self.change(|state| {
            let session = state
                .sessions
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or("세션이 없어요")?;
            session.worktree_path = Some(path.into());
            Ok(())
        })
    }

    /// WSL 세션의 tmux pane을 기록한다. 같은 값이면 디스크에 다시 쓰지 않는다.
    pub fn set_session_tmux(&mut self, id: &str, pane_id: &str, session_name: &str) -> Result<(), String> {
        self.change(|state| {
            let session = state.sessions.iter_mut().find(|s| s.id == id).ok_or("세션이 없어요")?;
            session.tmux_pane_id = Some(pane_id.into());
            session.tmux_session_name = Some(session_name.into());
            Ok(())
        })
    }

    /// 세션이 쓸 Claude 계정을 기록한다(`None`은 기본 로그인). 같은 값이면 디스크에 다시 쓰지 않는다.
    pub fn set_session_account(&mut self, id: &str, account: Option<&str>) -> Result<(), String> {
        self.set_session_account_with(id, account, None)
    }

    /// 계정을 바꾸며, 대화 ID가 아직 `forget`이면 같은 저장에서 지운다(한쪽만 저장되는 일이 없게,
    /// 그사이 새로 저장된 대화 ID는 지우지 않게).
    pub fn set_session_account_with(&mut self, id: &str, account: Option<&str>, forget: Option<&str>) -> Result<(), String> {
        let account = account.map(|a| a.trim().to_lowercase()).filter(|a| !a.is_empty());
        if let Some(a) = &account
            && (!a.contains('@') || a.len() > 254 || a.chars().any(char::is_control))
        {
            return Err("계정 이메일 형식이 아니에요".into());
        }
        match self.state().sessions.iter().find(|s| s.id == id) {
            None => return Err("세션이 없어요".into()),
            Some(s) if s.account == account && !(forget.is_some() && s.agent_session.as_deref() == forget) => return Ok(()),
            Some(_) => {}
        }
        self.change(|state| {
            let session = state.sessions.iter_mut().find(|s| s.id == id).ok_or("세션이 없어요")?;
            session.account = account;
            if forget.is_some() && session.agent_session.as_deref() == forget {
                session.agent_session = None;
            }
            Ok(())
        })
    }

    /// 세션 생성 직후 모델·읽기 전용을 기록한다(값은 `agent::check_options`로 이미 검사한 것).
    pub fn set_session_options(&mut self, id: &str, model: &str, readonly: bool) -> Result<(), String> {
        self.change(|state| {
            let session = state.sessions.iter_mut().find(|s| s.id == id).ok_or("세션이 없어요")?;
            session.model = model.to_string();
            session.readonly = readonly;
            Ok(())
        })
    }

    pub fn set_session_rules_needed(&mut self, id: &str, needed: bool) -> Result<(), String> {
        self.change(|state| {
            state.sessions.iter_mut().find(|s| s.id == id).ok_or("세션이 없어요")?.rules_needed = needed;
            Ok(())
        })
    }

    /// 세션의 에이전트(와 직접 입력 명령)를 바꾼다. 다른 에이전트의 대화는 이어받을 수 없어 대화 ID를 지우고,
    /// Claude가 아니면 계정도 지운다. 같은 값이면 아무것도 하지 않고 `false`를 돌려준다.
    pub fn set_session_agent(&mut self, id: &str, agent: Agent, custom_command: &str) -> Result<bool, String> {
        let command = checked_agent_command(agent, custom_command)?;
        match self.state().sessions.iter().find(|s| s.id == id) {
            None => return Err("세션이 없어요".into()),
            Some(s) if s.agent == agent && s.custom_command == command => return Ok(false),
            Some(_) => {}
        }
        self.change(|state| {
            let session = state.sessions.iter_mut().find(|s| s.id == id).ok_or("세션이 없어요")?;
            session.agent = agent;
            session.custom_command = command;
            session.agent_session = None;
            if agent != Agent::Claude {
                session.account = None;
            }
            // 모델·읽기 전용은 에이전트마다 뜻이 달라 바꾸면 지운다.
            session.model.clear();
            session.readonly = false;
            Ok(())
        })?;
        Ok(true)
    }

    /// 에이전트 대화 ID를 기록한다. 같은 값이면 디스크에 다시 쓰지 않는다.
    pub fn set_agent_session(&mut self, id: &str, agent_session: &str) -> Result<(), String> {
        let current = self.state().sessions.iter().find(|s| s.id == id);
        match current {
            None => return Err("세션이 없어요".into()),
            Some(s) if s.agent_session.as_deref() == Some(agent_session) => return Ok(()),
            Some(_) => {}
        }
        self.change(|state| {
            let session = state
                .sessions
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or("세션이 없어요")?;
            session.agent_session = Some(agent_session.into());
            Ok(())
        })
    }

    /// 저장한 대화 ID를 지운다(그 대화가 기록으로 남지 않아 이어받을 수 없을 때).
    /// 대화 ID가 아직 `conversation`일 때만 지운다(그사이 새로 저장된 ID는 남긴다). 실제로 지웠으면 true.
    pub fn forget_agent_session(&mut self, id: &str, conversation: &str) -> Result<bool, String> {
        if !self.state().sessions.iter().any(|s| s.id == id && s.agent_session.as_deref() == Some(conversation)) {
            return Ok(false);
        }
        self.clear_agent_session(id).map(|()| true)
    }

    pub fn clear_agent_session(&mut self, id: &str) -> Result<(), String> {
        if !self.state().sessions.iter().any(|s| s.id == id && s.agent_session.is_some()) {
            return Ok(());
        }
        self.change(|state| {
            let session = state.sessions.iter_mut().find(|s| s.id == id).ok_or("세션이 없어요")?;
            session.agent_session = None;
            Ok(())
        })
    }

    pub fn rename_project(&mut self, id: &str, name: &str) -> Result<(), String> {
        let name = checked_name(name)?;
        self.change(|state| {
            let project = state
                .projects
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or("프로젝트가 없어요")?;
            project.name = name;
            Ok(())
        })
    }

    pub fn rename_session(&mut self, id: &str, name: &str) -> Result<(), String> {
        let name = checked_name(name)?;
        self.change(|state| {
            let session = state
                .sessions
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or("세션이 없어요")?;
            session.name = name;
            Ok(())
        })
    }

    pub fn set_layout(&mut self, tree: Node) -> Result<(), String> {
        tree.check()?;
        self.change(|state| {
            state.layout = Some(tree);
            Ok(())
        })
    }

    /// 같은 이름이 있으면 덮어쓴다.
    pub fn save_layout(&mut self, name: &str, tree: Node) -> Result<(), String> {
        tree.check()?;
        let name = name.trim();
        if name.is_empty() || name.chars().count() > MAX_LAYOUT_NAME {
            return Err(format!("화면 이름은 1~{MAX_LAYOUT_NAME}자로 입력해 주세요"));
        }
        self.change(|state| {
            if let Some(same) = state.saved_layouts.iter_mut().find(|s| s.name == name) {
                same.tree = tree;
                return Ok(());
            }
            if state.saved_layouts.len() >= MAX_LAYOUTS {
                return Err(format!(
                    "화면은 {MAX_LAYOUTS}개까지 저장할 수 있어요. 안 쓰는 화면을 지워 주세요"
                ));
            }
            let id = next_id(state, "l");
            state.saved_layouts.push(SavedLayout {
                id,
                name: name.into(),
                tree,
            });
            Ok(())
        })
    }

    pub fn delete_layout(&mut self, id: &str) -> Result<(), String> {
        self.change(|state| {
            let before = state.saved_layouts.len();
            state.saved_layouts.retain(|s| s.id != id);
            if state.saved_layouts.len() == before {
                return Err("저장한 화면이 없어요".into());
            }
            Ok(())
        })
    }

    pub fn set_settings(&mut self, settings: Settings) -> Result<(), String> {
        self.change(|state| {
            state.settings = settings.sanitized();
            Ok(())
        })
    }

    pub fn update_last_running(&mut self, ids: Vec<String>) -> Result<(), String> {
        self.change(|state| {
            state.last_running = ids;
            Ok(())
        })
    }

    pub fn add_mobile_device(
        &mut self,
        name: &str,
        token_hash: &str,
        permission: MobilePermission,
    ) -> Result<MobileDevice, String> {
        self.change(|state| {
            let now_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            let id = next_id(state, "m");
            let device = MobileDevice {
                id,
                name: name.into(),
                token_hash: token_hash.into(),
                permission,
                registered_ms: now_ms,
                last_seen_ms: now_ms,
            };
            state.mobile_devices.push(device.clone());
            Ok(device)
        })
    }

    pub fn revoke_mobile_device(&mut self, id: &str) -> Result<(), String> {
        self.change(|state| {
            let before = state.mobile_devices.len();
            state.mobile_devices.retain(|d| d.id != id);
            if state.mobile_devices.len() == before {
                return Err("기기가 없어요".into());
            }
            Ok(())
        })
    }

    pub fn set_mobile_permission(
        &mut self,
        id: &str,
        permission: MobilePermission,
    ) -> Result<(), String> {
        self.change(|state| {
            let device = state
                .mobile_devices
                .iter_mut()
                .find(|d| d.id == id)
                .ok_or_else(|| "기기가 없어요".to_string())?;
            device.permission = permission;
            Ok(())
        })
    }

    #[allow(dead_code)]
    pub fn touch_mobile_device(&mut self, token_hash: &str) -> Result<(), String> {
        self.change(|state| {
            let now_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            if let Some(d) = state
                .mobile_devices
                .iter_mut()
                .find(|d| d.token_hash == token_hash)
            {
                d.last_seen_ms = now_ms;
            }
            Ok(())
        })
    }
}

/// 같은 폴더인지 비교하는 값. 연결(junction)은 따라가고 대소문자는 디스크에 있는 대로 맞춘다.
fn identity(path: &str) -> String {
    fs::canonicalize(path).map_or_else(|_| path.into(), |real| real.to_string_lossy().into_owned())
}

fn next_id(state: &mut State, prefix: &str) -> String {
    let id = format!("{prefix}{}", state.next_id);
    state.next_id += 1;
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Dir;

    #[test]
    fn settings_default_values_are_sane() {
        let s = Settings::default();
        assert_eq!(s.theme, "dark");
        assert!(s.notify_waiting);
        assert!(s.prevent_sleep);
        assert_eq!(s.terminal_font_size, 13);
        assert_eq!(s.scrollback_lines, 10000);
    }

    /// 한도 입력 항목은 없앴다. 이미 저장된 파일에 남아 있어도 열려야 한다.
    #[test]
    fn settings_files_with_the_removed_usage_limits_still_load() {
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        let object = value.as_object_mut().unwrap();
        object.insert("usageLimitFiveHour".into(), 15_105_064.into());
        object.insert("usageLimitWeekly".into(), 0.into());
        let back: Settings = serde_json::from_value(value).unwrap();
        assert_eq!(back.terminal_font_size, 13);
    }

    #[test]
    fn usage_refresh_interval_defaults_and_only_accepts_the_offered_values() {
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        value.as_object_mut().unwrap().remove("usageRefreshSecs");
        let old: Settings = serde_json::from_value(value).unwrap();
        assert_eq!(old.usage_refresh_secs, 30);
        for (given, kept) in [(60, 60), (300, 300), (0, 30), (45, 30)] {
            let s = Settings { usage_refresh_secs: given, ..Settings::default() };
            assert_eq!(s.sanitized().usage_refresh_secs, kept);
        }
    }

    #[test]
    fn stall_settings_default_on_for_old_files_and_stay_in_range() {
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        let object = value.as_object_mut().unwrap();
        object.remove("notifyStall");
        object.remove("stallMinutes");
        let old: Settings = serde_json::from_value(value).unwrap();
        assert!(old.notify_stall);
        assert_eq!(old.stall_minutes, 10);
        for (given, kept) in [(0, 0), (1, 1), (120, 120), (500, 120)] {
            let s = Settings { stall_minutes: given, ..Settings::default() };
            assert_eq!(s.sanitized().stall_minutes, kept);
        }
    }

    #[test]
    fn settings_roundtrip_json() {
        let s = Settings::default();
        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.theme, s.theme);
        assert_eq!(back.terminal_font_size, s.terminal_font_size);
    }

    #[test]
    fn last_running_persists_in_state() {
        let s = State { last_running: vec!["s1".to_string()], ..State::default() };
        let json = serde_json::to_string(&s).unwrap();
        let back: State = serde_json::from_str(&json).unwrap();
        assert_eq!(back.last_running, vec!["s1"]);
    }

    /// 테스트마다 새 폴더를 쓰고 끝나면 지운다.
    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Temp {
            let dir =
                std::env::temp_dir().join(format!("lmux-store-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }

        fn sub(&self, path: &str) -> PathBuf {
            let dir = self.0.join(path);
            fs::create_dir_all(&dir).unwrap();
            dir
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn add(store: &mut Store, path: &Path) -> Result<Project, String> {
        store.add_project("이름", inspect(path.to_str().unwrap())?, "cmd", Agent::None)
    }

    #[test]
    fn detects_the_nearest_version_control() {
        let temp = Temp::new("kind");
        temp.sub("svn/.svn");
        temp.sub("svn/src");
        temp.sub("svn/inner/.git");
        temp.sub("both/.svn");
        temp.sub("both/.git");
        temp.sub("plain");
        temp.sub("worktree");
        fs::write(temp.0.join("worktree/.git"), "gitdir: x").unwrap();
        for (path, kind) in [
            ("svn", Kind::Svn),
            ("svn/src", Kind::Svn),
            ("svn/inner", Kind::Git),
            ("both", Kind::Svn),
            ("worktree", Kind::Git),
            ("plain", Kind::Folder),
        ] {
            assert_eq!(detect_kind(&temp.0.join(path)), kind, "{path}");
        }
    }

    #[test]
    fn remembers_the_agent_session_id_across_reopening() {
        let temp = Temp::new("agent-session");
        let data = temp.0.join("data");
        let work = temp.sub("work");
        let (mut store, _) = Store::open(&data);
        let project = add(&mut store, &work).unwrap();
        let s = store
            .add_session(&project.id, "", "cmd", Agent::Claude, "")
            .unwrap();
        assert_eq!(s.agent_session, None);
        store.set_agent_session(&s.id, "abc-123").unwrap();
        // 같은 값이면 다시 쓰지 않아도 되고, 없는 세션은 오류다.
        store.set_agent_session(&s.id, "abc-123").unwrap();
        assert!(store.set_agent_session("nope", "x").is_err());
        drop(store);
        let (store, _) = Store::open(&data);
        let saved = store.state().sessions.iter().find(|x| x.id == s.id).unwrap();
        assert_eq!(saved.agent_session.as_deref(), Some("abc-123"));
    }

    #[test]
    fn a_saved_conversation_id_can_be_cleared() {
        let temp = Temp::new("clear-agent-session");
        let data = temp.0.join("data");
        let work = temp.sub("work");
        let (mut store, _) = Store::open(&data);
        let project = add(&mut store, &work).unwrap();
        let s = store.add_session(&project.id, "", "cmd", Agent::Codex, "").unwrap();
        store.set_agent_session(&s.id, "abc-123").unwrap();
        store.clear_agent_session(&s.id).unwrap();
        store.clear_agent_session(&s.id).unwrap(); // 이미 비어 있어도 오류가 아니다
        drop(store);
        let (store, _) = Store::open(&data);
        assert_eq!(store.state().sessions.iter().find(|x| x.id == s.id).unwrap().agent_session, None);
    }

    #[test]
    fn worktree_mode_is_for_git_projects_only_and_persists() {
        let temp = Temp::new("wt-flag");
        let data = temp.0.join("data");
        let git = temp.sub("g/.git").parent().unwrap().to_path_buf();
        let plain = temp.sub("plain");
        let (mut store, _) = Store::open(&data);
        let g = add(&mut store, &git).unwrap();
        let p = add(&mut store, &plain).unwrap();
        assert!(!g.worktree, "기본은 꺼짐");
        assert!(store.set_project_worktree(&p.id, true).is_err(), "Git이 아니면 켤 수 없다");
        assert!(store.set_project_worktree("nope", true).is_err());
        store.set_project_worktree(&g.id, true).unwrap();
        let s = store.add_session(&g.id, "", "cmd", Agent::None, "").unwrap();
        assert_eq!(s.worktree_path, None);
        store.set_session_worktree(&s.id, r"D:\x.worktrees\s1").unwrap();
        drop(store);
        let (mut store, _) = Store::open(&data);
        let st = store.state();
        assert!(st.projects.iter().find(|x| x.id == g.id).unwrap().worktree);
        assert_eq!(
            st.sessions[0].worktree_path.as_deref(),
            Some(r"D:\x.worktrees\s1")
        );
        // 끄는 것은 언제나 된다. 이미 만든 세션의 폴더는 그대로 남는다.
        store.set_project_worktree(&g.id, false).unwrap();
        store.set_project_hidden(&g.id, vec!["*.log".into(), "logs/".into(), "*.log".into()]).unwrap();
        assert_eq!(store.state().projects.iter().find(|x| x.id == g.id).unwrap().hidden_paths, ["*.log", "logs/"]);
        assert!(store.set_project_hidden(&g.id, vec!["/".into()]).is_err());
        assert!(store.set_project_hidden("nope", vec![]).is_err());
        assert!(store.state().sessions[0].worktree_path.is_some());
    }

    #[test]
    fn the_old_default_line_height_is_fixed_once_and_a_later_choice_of_1_6_is_kept() {
        // 1.6은 설정 화면을 만들 때의 기본값이고 터미널에는 적용된 적이 없다(터미널은 1.25로 그렸다).
        // 글꼴 설정을 적용하기 시작하면 모두의 터미널 줄 간격이 갑자기 벌어지므로 한 번만 1.25로 바꾼다.
        let old = Settings { terminal_line_height: 1.6, line_height_migrated: false, ..Settings::default() };
        let fixed = old.normalized();
        assert_eq!((fixed.terminal_line_height, fixed.line_height_migrated), (1.25, true));
        // 그 뒤에 사용자가 일부러 1.6을 고르면 그대로 둔다.
        let chosen = Settings { terminal_line_height: 1.6, ..fixed };
        assert_eq!(chosen.normalized().terminal_line_height, 1.6);
        // 다른 값은 처음에도 건드리지 않는다.
        let other = Settings { terminal_line_height: 1.3, line_height_migrated: false, ..Settings::default() };
        assert_eq!(other.normalized().terminal_line_height, 1.3);
        assert_eq!(Settings::default().terminal_line_height, 1.25);
        assert!(Settings::default().line_height_migrated, "새로 만든 설정은 고칠 것이 없다");
    }

    #[test]
    fn saved_terminal_numbers_stay_inside_the_ranges_of_the_settings_screen() {
        let temp = Temp::new("settings-range");
        let (mut store, _) = Store::open(&temp.0.join("data"));
        let wild = Settings { terminal_font_size: 99, terminal_line_height: 9.0, ..Settings::default() };
        store.set_settings(wild).unwrap();
        let s = &store.state().settings;
        assert_eq!((s.terminal_font_size, s.terminal_line_height), (24, 3.0));
        let tiny = Settings { terminal_font_size: 2, terminal_line_height: 0.2, ..Settings::default() };
        store.set_settings(tiny).unwrap();
        let s = &store.state().settings;
        assert_eq!((s.terminal_font_size, s.terminal_line_height), (8, 1.0));
        let nan = Settings { terminal_line_height: f32::NAN, ..Settings::default() };
        store.set_settings(nan).unwrap();
        assert_eq!(store.state().settings.terminal_line_height, 1.25);
    }

    #[test]
    fn tmux_pane_is_saved_per_session_and_old_records_load_without_it() {
        let temp = Temp::new("tmux-pane");
        let data = temp.0.join("data");
        let (mut store, _) = Store::open(&data);
        let p = add(&mut store, &temp.sub("proj")).unwrap();
        let s = store.add_session(&p.id, "", "wsl:Ubuntu", Agent::None, "").unwrap();
        assert_eq!((s.tmux_pane_id.as_deref(), s.tmux_session_name.as_deref()), (None, None));
        store.set_session_tmux(&s.id, "%4", "lmux-p1-ubuntu").unwrap();
        assert!(store.set_session_tmux("nope", "%4", "x").is_err());
        drop(store);
        let (store, _) = Store::open(&data);
        let saved = &store.state().sessions[0];
        assert_eq!(saved.tmux_pane_id.as_deref(), Some("%4"));
        assert_eq!(saved.tmux_session_name.as_deref(), Some("lmux-p1-ubuntu"));
        // 필드가 생기기 전에 저장한 기록도 읽힌다.
        let old = r#"{"id":"s1","projectId":"p1","name":"n","shell":"wsl:Ubuntu","agent":"none"}"#;
        let rec: SessionRecord = serde_json::from_str(old).unwrap();
        assert_eq!(rec.tmux_pane_id, None);
    }

    fn group(id: &str, project: &str, members: &[&str]) -> SessionGroup {
        SessionGroup {
            id: id.into(),
            project_id: project.into(),
            name: format!("묶음 {id}"),
            members: members.iter().map(|s| s.to_string()).collect(),
        }
    }

    /// 프로젝트 둘, 첫 프로젝트에 세션 9개, 둘째에 1개.
    fn group_fixture(label: &str) -> (Temp, Store, String, String, Vec<String>, String) {
        let temp = Temp::new(label);
        let (mut store, _) = Store::open(&temp.0.join("data"));
        let a = add(&mut store, &temp.sub("a")).unwrap();
        let b = add(&mut store, &temp.sub("b")).unwrap();
        let mine: Vec<String> = (0..9)
            .map(|_| store.add_session(&a.id, "", "powershell", Agent::None, "").unwrap().id)
            .collect();
        let other = store.add_session(&b.id, "", "powershell", Agent::None, "").unwrap().id;
        (temp, store, a.id, b.id, mine, other)
    }

    #[test]
    fn groups_must_be_two_to_eight_sessions_of_one_project() {
        let (_t, mut store, a, _b, s, other) = group_fixture("groups-rules");
        let ok = |m: &[&str]| group("g1", &a, m);
        assert!(store.set_groups(vec![ok(&[&s[0]])]).is_err(), "1개");
        let all: Vec<&str> = s.iter().map(String::as_str).collect();
        assert!(store.set_groups(vec![ok(&all)]).is_err(), "9개");
        assert!(store.set_groups(vec![ok(&[&s[0], "nope"])]).is_err(), "없는 세션");
        assert!(store.set_groups(vec![ok(&[&s[0], &other])]).is_err(), "다른 프로젝트");
        assert!(store.set_groups(vec![ok(&[&s[0], &s[0]])]).is_err(), "같은 세션 두 번");
        assert!(
            store.set_groups(vec![ok(&[&s[0], &s[1]]), group("g2", &a, &[&s[1], &s[2]])]).is_err(),
            "한 세션이 두 묶음"
        );
        assert!(
            store.set_groups(vec![ok(&[&s[0], &s[1]]), group("g1", &a, &[&s[2], &s[3]])]).is_err(),
            "같은 묶음 id"
        );
        let mut nameless = ok(&[&s[0], &s[1]]);
        nameless.name = " ".into();
        assert!(store.set_groups(vec![nameless]).is_err(), "빈 이름");
        let mut long = ok(&[&s[0], &s[1]]);
        long.name = "가".repeat(61);
        assert!(store.set_groups(vec![long]).is_err(), "긴 이름");
        assert!(store.state().groups.is_empty(), "거절된 것은 저장하지 않는다");
        store.set_groups(vec![ok(&[&s[0], &s[1]]), group("g2", &a, &[&s[2], &s[3], &s[4]])]).unwrap();
        assert_eq!(store.state().groups.len(), 2);
        store.set_groups(vec![group("g1", &a, &all[..8])]).unwrap();
        assert_eq!(store.state().groups[0].members.len(), 8);
    }

    #[test]
    fn deleting_sessions_or_projects_shrinks_or_removes_groups() {
        let (_t, mut store, a, b, s, other) = group_fixture("groups-prune");
        store.set_groups(vec![group("g1", &a, &[&s[0], &s[1], &s[2]])]).unwrap();
        store.remove_session(&s[1]).unwrap();
        assert_eq!(store.state().groups[0].members, [s[0].clone(), s[2].clone()], "3→2는 묶음이 남는다");
        store.remove_session(&s[0]).unwrap();
        assert!(store.state().groups.is_empty(), "2→1은 묶음이 사라진다");
        store.set_groups(vec![group("g1", &a, &[&s[2], &s[3]])]).unwrap();
        let _ = (&b, &other);
        store.remove_project(&a).unwrap();
        assert!(store.state().groups.is_empty(), "프로젝트를 지우면 묶음도");
    }

    #[test]
    fn groups_survive_reopening_and_stale_groups_are_cleaned_on_open() {
        let (t, mut store, a, _b, s, _o) = group_fixture("groups-open");
        store.set_groups(vec![group("g1", &a, &[&s[0], &s[1]])]).unwrap();
        drop(store);
        let data = t.0.join("data");
        let (store, _) = Store::open(&data);
        assert_eq!(store.state().groups[0].members, [s[0].clone(), s[1].clone()]);
        drop(store);
        // 손상: 없는 세션이 든 묶음, 한 세션이 두 묶음, 5개짜리, 다른 프로젝트 세션이 든 묶음
        let file = data.join(FILE);
        let mut json: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        let ghost = |id: &str, m: &[&str]| serde_json::json!({"id": id, "projectId": a, "name": "n", "members": m});
        json["groups"] = serde_json::json!([
            ghost("g1", &[&s[0], "ghost"]),
            ghost("g2", &[&s[2], &s[3]]),
            ghost("g3", &[&s[3], &s[4]]),
            ghost("g4", &[&s[0], &s[1], &s[2], &s[3], &s[4]]),
        ]);
        fs::write(&file, json.to_string()).unwrap();
        let (store, _) = Store::open(&data);
        // g1은 유령을 빼면 1개라 사라지고(s0은 다시 자유), g2는 남고, g3은 s3이 겹쳐 사라지며,
        // g4는 이미 쓰인 s2·s3을 빼고 s0·s1·s4만 남아 살아난다.
        let ids: Vec<_> = store.state().groups.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["g2", "g4"]);
        assert_eq!(store.state().groups[1].members, [s[0].clone(), s[1].clone(), s[4].clone()]);
        drop(store); // 다음 열기가 저장 잠금을 얻도록

        // 복구할 수 있는 묶음은 버리지 않는다: [A,B,C,D,유령]은 유령만 빼면 4개.
        let mut json: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        json["groups"] = serde_json::json!([
            ghost("a", &[&s[0], &s[1], &s[2], &s[3], "ghost"]),
            // 앞의 b는 유령을 빼면 1개라 사라지고 번호를 선점하지 않는다 → 뒤의 b가 산다(이름은 비어 있어 고쳐짐)
            ghost("b", &[&s[4], "ghost"]),
            serde_json::json!({"id": "b", "projectId": a, "name": "  ", "members": [&s[4], "ghost2"]}),
        ]);
        fs::write(&file, json.to_string()).unwrap();
        let (store, _) = Store::open(&data);
        // a는 유령만 빼면 4개라 살아남는다. b들은 s4 한 개뿐이라 둘 다 사라진다.
        assert_eq!(store.state().groups.len(), 1);
        assert_eq!(store.state().groups[0].members.len(), 4);
        drop(store);
        // 이름이 비었던 묶음은 고쳐지고, 그 뒤 다른 묶음 편집도 저장 검증에 걸리지 않는다.
        json["groups"] = serde_json::json!([
            serde_json::json!({"id": "n", "projectId": a, "name": "  ", "members": [&s[0], &s[1]]}),
        ]);
        fs::write(&file, json.to_string()).unwrap();
        let (mut store, _) = Store::open(&data);
        assert_eq!(store.state().groups[0].name, "묶음");
        let fixed = store.state().groups.clone();
        store.set_groups(fixed).unwrap();
        // 옛 파일(groups 없음)도 열린다.
        let old: State = serde_json::from_str(r#"{"version":1,"nextId":1,"projects":[],"sessions":[]}"#).unwrap();
        assert!(old.groups.is_empty());
    }

    #[test]
    fn a_failed_group_save_leaves_memory_unchanged() {
        let (t, mut store, a, _b, s, _o) = group_fixture("groups-fail");
        store.set_groups(vec![group("g1", &a, &[&s[0], &s[1]])]).unwrap();
        // 저장 파일 자리에 폴더를 두어 쓰기를 실패시킨다(다른 변경 테스트와 같은 방식).
        let file = t.0.join("data").join(FILE);
        let _ = fs::remove_file(&file);
        fs::create_dir(&file).unwrap();
        assert!(store.set_groups(vec![group("g1", &a, &[&s[0], &s[1], &s[2]])]).is_err());
        assert_eq!(store.state().groups[0].members.len(), 2);
    }

    #[test]
    fn every_saved_change_raises_the_revision_and_a_failed_one_does_not() {
        let (t, mut store, a, _b, s, _o) = group_fixture("groups-rev");
        let before = store.state().rev;
        store.set_groups(vec![group("g1", &a, &[&s[0], &s[1]])]).unwrap();
        assert_eq!(store.state().rev, before + 1);
        let file = t.0.join("data").join(FILE);
        let _ = fs::remove_file(&file);
        fs::create_dir(&file).unwrap();
        assert!(store.set_groups(vec![]).is_err());
        assert_eq!(store.state().rev, before + 1, "저장에 실패하면 번호도 그대로");
    }

    #[test]
    fn worktree_mode_needs_the_repository_root() {
        // 저장소의 하위 폴더만 프로젝트로 등록하면 worktree 루트와 시작 위치가 어긋난다.
        let temp = Temp::new("wt-root");
        let data = temp.0.join("data");
        let root = temp.sub("g/.git").parent().unwrap().to_path_buf();
        let sub = temp.sub("g/packages/app");
        let (mut store, _) = Store::open(&data);
        let at_root = add(&mut store, &root).unwrap();
        let in_sub = add(&mut store, &sub).unwrap();
        assert_eq!(in_sub.kind, Kind::Git, "하위 폴더도 Git으로 감지된다");
        assert!(store.set_project_worktree(&in_sub.id, true).is_err());
        store.set_project_worktree(&at_root.id, true).unwrap();
        assert!(worktree_allowed(Kind::Git, in_sub.path.as_str()).is_err());
        assert!(worktree_allowed(Kind::Git, at_root.path.as_str()).is_ok());
        assert!(worktree_allowed(Kind::Folder, at_root.path.as_str()).is_err());
    }

    #[test]
    fn old_records_without_worktree_fields_still_load() {
        let p: Project = serde_json::from_str(
            r#"{"id":"p1","name":"n","path":"C:\\a","kind":"git","defaultShell":"cmd","defaultAgent":"none"}"#,
        )
        .unwrap();
        assert!(!p.worktree);
        let s: SessionRecord = serde_json::from_str(
            r#"{"id":"s1","projectId":"p1","name":"n","shell":"cmd","agent":"claude"}"#,
        )
        .unwrap();
        assert_eq!(s.worktree_path, None);
    }

    #[test]
    fn old_session_records_without_an_agent_session_still_load() {
        let json = r#"{"id":"s1","projectId":"p1","name":"n","shell":"cmd","agent":"claude"}"#;
        let rec: SessionRecord = serde_json::from_str(json).unwrap();
        assert_eq!(rec.agent_session, None);
    }

    #[test]
    fn keeps_projects_and_sessions_after_reopening() {
        let temp = Temp::new("reopen");
        let data = temp.0.join("data");
        let work = temp.sub("work/.git").parent().unwrap().to_path_buf();
        let (mut store, warning) = Store::open(&data);
        assert!(warning.is_none());
        let trailing = format!(r"{}\", work.display());
        let project = store
            .add_project("  ", inspect(&trailing).unwrap(), "cmd", Agent::Claude)
            .unwrap();
        assert_eq!(project.name, "work", "빈 이름은 폴더 이름");
        assert_eq!(project.path, work.to_str().unwrap());
        assert_eq!(project.kind, Kind::Git);
        let first = store
            .add_session(&project.id, "", "cmd", Agent::None, "")
            .unwrap();
        let second = store
            .add_session(&project.id, "둘", "gitbash", Agent::Custom, "aider")
            .unwrap();
        assert_eq!(first.name, "세션 1");
        assert_ne!(first.id, second.id);

        drop(store);
        let (mut store, warning) = Store::open(&data);
        assert!(warning.is_none());
        assert_eq!(store.state().projects.len(), 1);
        assert_eq!(store.state().sessions[1].custom_command, "aider");
        let third = store
            .add_session(&project.id, "", "cmd", Agent::None, "")
            .unwrap();
        assert!(
            ![first.id, second.id].contains(&third.id),
            "id를 다시 쓰지 않는다"
        );
        assert!(!data.join("state.json.tmp").exists());
    }

    #[test]
    fn rejects_invalid_projects_and_sessions() {
        let temp = Temp::new("reject");
        let work = temp.sub("Work");
        let (mut store, _) = Store::open(&temp.0.join("data"));
        assert!(add(&mut store, &temp.0.join("none")).is_err());
        assert!(add(&mut store, Path::new("relative")).is_err());
        let project = add(&mut store, &work).unwrap();
        let upper = work.to_str().unwrap().to_uppercase();
        assert!(add(&mut store, Path::new(&upper)).is_err(), "같은 폴더");
        assert!(
            store
                .add_session("p999", "", "cmd", Agent::None, "")
                .is_err()
        );
        assert!(
            store
                .add_session(&project.id, "", "cmd", Agent::Custom, "  ")
                .is_err()
        );
        assert_eq!(store.state().sessions.len(), 0);
    }

    #[test]
    fn removing_a_project_forgets_its_sessions_but_keeps_the_files() {
        let temp = Temp::new("remove");
        let work = temp.sub("a");
        fs::write(work.join("keep.txt"), "x").unwrap();
        let other = temp.sub("b");
        let (mut store, _) = Store::open(&temp.0.join("data"));
        let a = add(&mut store, &work).unwrap();
        let b = add(&mut store, &other).unwrap();
        let s1 = store
            .add_session(&a.id, "", "cmd", Agent::None, "")
            .unwrap();
        let s2 = store
            .add_session(&b.id, "", "cmd", Agent::None, "")
            .unwrap();
        assert_eq!(store.remove_project(&a.id).unwrap(), [s1.id]);
        assert_eq!(store.state().sessions.len(), 1);
        assert_eq!(fs::read_dir(&work).unwrap().count(), 1);
        store.remove_session(&s2.id).unwrap();
        assert!(store.remove_session(&s2.id).is_err());
    }

    #[test]
    fn preserves_a_broken_file_and_says_so() {
        let temp = Temp::new("broken");
        let data = temp.sub("data");
        fs::write(data.join(FILE), "{ not json").unwrap();
        let (mut store, warning) = Store::open(&data);
        assert!(warning.unwrap().contains("broken"));
        let kept = fs::read_dir(&data)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.to_string_lossy().contains(".broken-"))
            .expect("원본 보존");
        assert_eq!(fs::read_to_string(kept).unwrap(), "{ not json");
        add(&mut store, &temp.sub("w")).unwrap();
    }

    #[test]
    fn runs_are_prunable_only_on_a_writable_store() {
        let temp = Temp::new("prunable");
        let data = temp.sub("data");
        let (fresh, _) = Store::open(&data);
        assert!((fresh.writable(), fresh.runs_prunable()) == (true, true));
        drop(fresh);
        fs::write(data.join(FILE), "{ not json").unwrap();
        let (recovered, warning) = Store::open(&data);
        assert!(warning.is_some());
        assert!(recovered.writable(), "복구된 뒤에는 저장은 된다");
        drop(recovered);
        fs::write(data.join(FILE), r#"{"version":99}"#).unwrap();
        let (newer, _) = Store::open(&data);
        assert!((newer.writable(), newer.runs_prunable()) == (false, false));
        drop(newer);
        fs::remove_file(data.join(FILE)).unwrap();
        let (first, _) = Store::open(&data);
        let (second, _) = Store::open(&data);
        assert!(first.runs_prunable());
        assert!(!second.writable() && !second.runs_prunable(), "두 번째 인스턴스는 변경 불가");
    }

    #[test]
    fn workflow_enabled_defaults_on_for_old_settings_files() {
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(value["workflowEnabled"], true);
        value.as_object_mut().unwrap().remove("workflowEnabled");
        assert!(serde_json::from_value::<Settings>(value).unwrap().workflow_enabled);
        let mut full = serde_json::to_value(Settings::default()).unwrap();
        full["workflowEnabled"] = serde_json::json!(false);
        assert!(!serde_json::from_value::<Settings>(full).unwrap().workflow_enabled);
    }

    #[test]
    fn update_settings_default_on_for_old_settings_files() {
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        for key in ["autoUpdate", "deferUpdate"] {
            assert_eq!(value.as_object_mut().unwrap().remove(key), Some(serde_json::json!(true)), "{key}");
        }
        let old = serde_json::from_value::<Settings>(value).unwrap();
        assert!(old.auto_update && old.defer_update);
    }

    #[test]
    fn never_overwrites_a_newer_file() {
        let temp = Temp::new("newer");
        let data = temp.sub("data");
        let newer = r#"{"version":99,"somethingNew":true}"#;
        fs::write(data.join(FILE), newer).unwrap();
        let (mut store, warning) = Store::open(&data);
        assert!(warning.is_some());
        assert!(add(&mut store, &temp.sub("w")).is_err());
        assert_eq!(fs::read_to_string(data.join(FILE)).unwrap(), newer);
    }

    #[test]
    fn only_one_open_store_may_write() {
        let temp = Temp::new("lock");
        let data = temp.0.join("data");
        let (mut first, _) = Store::open(&data);
        add(&mut first, &temp.sub("a")).unwrap();
        let (mut second, warning) = Store::open(&data);
        assert!(warning.unwrap().contains("다른 Lmux"));
        assert_eq!(second.state().projects.len(), 1, "목록은 보여 준다");
        assert!(add(&mut second, &temp.sub("b")).is_err());
        drop(first);
        let (mut third, warning) = Store::open(&data);
        assert!(warning.is_none());
        add(&mut third, &temp.sub("b")).unwrap();
    }

    #[test]
    fn rejects_the_same_folder_reached_through_a_junction() {
        let temp = Temp::new("junction");
        let real = temp.sub("real");
        let link = temp.0.join("link");
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&link, &real])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        let (mut store, _) = Store::open(&temp.0.join("data"));
        add(&mut store, &real).unwrap();
        let error = add(&mut store, &link).unwrap_err();
        // 폴더를 지우기 전에 연결부터 지운다.
        fs::remove_dir(&link).unwrap();
        assert!(error.contains("이미 등록"), "{error}");
    }

    /// 이미 등록한 폴더는 다시 읽지 않고 저장해 둔 실제 경로로 비교한다.
    #[test]
    fn compares_with_the_saved_identity_without_reading_old_folders() {
        let temp = Temp::new("identity");
        let real = temp.sub("real");
        let link = temp.0.join("link");
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&link, &real])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        let (mut store, _) = Store::open(&temp.0.join("data"));
        add(&mut store, &link).unwrap();
        // 등록한 경로를 지금은 읽을 수 없어도 같은 폴더인지 안다.
        fs::remove_dir(&link).unwrap();
        assert!(add(&mut store, &real).unwrap_err().contains("이미 등록"));
    }

    fn slow(stuck: &'static Stuck, path: &str) -> Result<(), String> {
        within(Duration::from_millis(20), stuck, path, || {
            std::thread::sleep(Duration::from_millis(600));
        })
    }

    #[test]
    fn gives_up_on_a_folder_that_does_not_answer() {
        static STUCK: Stuck = Mutex::new(BTreeMap::new());
        let team = r"\\srv\dfs\team";
        assert!(slow(&STUCK, team).unwrap_err().contains("응답"));
        // 아직 끝나지 않은 같은 폴더는 다시 읽지 않는다(대소문자·끝 구분자 무시).
        let started = std::time::Instant::now();
        assert!(
            slow(&STUCK, r"\\SRV\dfs\Team\")
                .unwrap_err()
                .contains("이전")
        );
        assert!(started.elapsed() < Duration::from_millis(15));
        // 같은 공유의 다른 폴더는 막지 않는다.
        let other = within(Duration::from_secs(2), &STUCK, r"\\srv\dfs\other", || 2);
        assert_eq!(other.unwrap(), 2);
        // 끝나면 다시 받는다.
        std::thread::sleep(Duration::from_millis(800));
        assert_eq!(
            within(Duration::from_secs(2), &STUCK, team, || 3).unwrap(),
            3
        );
    }

    #[test]
    fn stops_piling_up_reads_that_never_finish() {
        static STUCK: Stuck = Mutex::new(BTreeMap::new());
        // 목록을 채우는 동안 먼저 만든 조회가 끝나지 않도록 오래 걸리게 한다.
        let hang = |path: &str| {
            within(Duration::from_millis(5), &STUCK, path, || {
                std::thread::sleep(Duration::from_secs(5));
            })
        };
        for n in 0..MAX_STUCK {
            assert!(hang(&format!("folder-{n}")).unwrap_err().contains("응답"));
        }
        assert!(hang("one-more").unwrap_err().contains("이전"));
    }

    #[test]
    fn accepts_any_number_of_reads_that_finish_in_time() {
        static STUCK: Stuck = Mutex::new(BTreeMap::new());
        thread::scope(|scope| {
            for _ in 0..40 {
                scope.spawn(|| {
                    let quick = within(Duration::from_secs(5), &STUCK, "same", || {
                        std::thread::sleep(Duration::from_millis(100));
                    });
                    assert!(quick.is_ok(), "{quick:?}");
                });
            }
        });
    }

    /// 저장한 식별값이 서로 다르면 경로의 대소문자만 같아도 다른 폴더다.
    #[test]
    fn compares_paths_by_letters_only_for_records_without_an_identity() {
        let temp = Temp::new("case");
        let (mut store, _) = Store::open(&temp.0.join("data"));
        let folder = |path: &str, identity: &str| Folder {
            path: path.into(),
            identity: identity.into(),
            kind: Kind::Folder,
        };
        let add = |store: &mut Store, f| store.add_project("n", f, "cmd", Agent::None);
        add(&mut store, folder(r"C:\x\Repo", r"\\?\C:\x\Repo")).unwrap();
        add(&mut store, folder(r"C:\x\repo", r"\\?\C:\x\repo")).unwrap();
        add(&mut store, folder(r"C:\x\old", "")).unwrap();
        assert!(add(&mut store, folder(r"C:\x\OLD", r"\\?\C:\x\OLD")).is_err());
    }

    #[test]
    fn a_failed_save_leaves_memory_unchanged() {
        let temp = Temp::new("fail");
        // 데이터 폴더 자리에 파일이 있으면 저장할 수 없다.
        let data = temp.0.join("data");
        fs::write(&data, "x").unwrap();
        let (mut store, _) = Store::open(&data);
        assert!(add(&mut store, &temp.sub("w")).is_err());
        assert!(store.state().projects.is_empty());
    }

    #[test]
    fn changing_the_agent_drops_the_old_conversation_and_account_and_validates_the_command() {
        let temp = Temp::new("agent-change");
        let data = temp.0.join("data");
        let (mut store, _) = Store::open(&data);
        let project = add(&mut store, &temp.sub("w")).unwrap();
        let s = store.add_session(&project.id, "a", "cmd", Agent::Claude, "").unwrap();
        store.set_session_account(&s.id, Some("a@x.com")).unwrap();
        store.set_agent_session(&s.id, "conv-1").unwrap();
        // 같은 값은 아무것도 바꾸지 않는다.
        assert!(!store.set_session_agent(&s.id, Agent::Claude, "ignored").unwrap());
        assert_eq!(store.state().sessions[0].agent_session.as_deref(), Some("conv-1"));
        // 직접 입력은 명령이 필요하고, 잘못되면 아무것도 저장하지 않는다.
        assert!(store.set_session_agent(&s.id, Agent::Custom, "  ").is_err());
        assert!(store.set_session_agent(&s.id, Agent::Custom, "a\u{7}b").is_err());
        assert!(store.set_session_agent("none", Agent::Codex, "").is_err());
        // 멈추기 전에 부르는 검사도 같은 규칙이다(탭 같은 제어 문자 거절, 다른 에이전트는 빈 명령).
        assert!(checked_agent_command(Agent::Custom, "a\tb").is_err());
        assert_eq!(checked_agent_command(Agent::Custom, " x ").unwrap(), "x");
        assert_eq!(checked_agent_command(Agent::Codex, "x").unwrap(), "");
        assert_eq!(store.state().sessions[0].agent, Agent::Claude);
        assert_eq!(store.state().sessions[0].account.as_deref(), Some("a@x.com"));
        // Claude가 아닌 것으로 바꾸면 대화 ID와 계정이 지워진다.
        assert!(store.set_session_agent(&s.id, Agent::Custom, " aider ").unwrap());
        let now = &store.state().sessions[0];
        assert_eq!((now.agent, now.custom_command.as_str(), now.agent_session.clone(), now.account.clone()), (Agent::Custom, "aider", None, None));
        // 직접 입력에서 벗어나면 명령도 비운다.
        assert!(store.set_session_agent(&s.id, Agent::Codex, "aider").unwrap());
        assert_eq!(store.state().sessions[0].custom_command, "");
        // 다시 읽어도 유지된다.
        let (store, _) = Store::open(&data);
        assert_eq!(store.state().sessions[0].agent, Agent::Codex);
    }

    #[test]
    fn a_session_account_is_saved_normalized_cleared_and_old_files_read_as_none() {
        let temp = Temp::new("account");
        let data = temp.0.join("data");
        let id = {
            let (mut store, _) = Store::open(&data);
            let project = add(&mut store, &temp.sub("w")).unwrap();
            let s = store.add_session(&project.id, "a", "cmd", Agent::Claude, "").unwrap();
            assert_eq!(s.account, None);
            store.set_session_account(&s.id, Some("  A@X.com ")).unwrap();
            assert_eq!(store.state().sessions[0].account.as_deref(), Some("a@x.com"));
            // 잘못된 값은 저장하지 않는다.
            for bad in ["nope", "a\u{7}b@x.com", &format!("{}@x.com", "a".repeat(260))] {
                assert!(store.set_session_account(&s.id, Some(bad)).is_err(), "{bad}");
            }
            assert_eq!(store.state().sessions[0].account.as_deref(), Some("a@x.com"));
            assert!(store.set_session_account("none", None).is_err());
            s.id
        };
        let (mut store, _) = Store::open(&data);
        assert_eq!(store.state().sessions[0].account.as_deref(), Some("a@x.com"));
        store.set_session_account(&id, None).unwrap();
        assert_eq!(store.state().sessions[0].account, None);
        // 계정이 없으면 파일에 필드를 쓰지 않는다(옛 버전도 읽을 수 있다).
        let raw = fs::read_to_string(data.join("state.json")).unwrap_or_default();
        assert!(!raw.contains("\"account\""), "{raw}");
        // 계정과 대화 ID를 한 번에 바꾼다.
        store.set_agent_session(&id, "conv").unwrap();
        store.set_session_account_with(&id, Some("b@x.com"), Some("conv")).unwrap();
        let s = store.state().sessions.iter().find(|s| s.id == id).unwrap();
        assert_eq!((s.account.as_deref(), s.agent_session.as_deref()), (Some("b@x.com"), None));
        // 그사이 다른 대화 ID가 저장됐으면 지우지 않는다.
        store.set_agent_session(&id, "newer").unwrap();
        store.set_session_account_with(&id, Some("c@x.com"), Some("conv")).unwrap();
        let s = store.state().sessions.iter().find(|s| s.id == id).unwrap();
        assert_eq!((s.account.as_deref(), s.agent_session.as_deref()), (Some("c@x.com"), Some("newer")));
    }

    #[test]
    fn renames_a_project_and_a_session_and_keeps_them_after_reopening() {
        let temp = Temp::new("rename");
        let data = temp.0.join("data");
        let (project, session) = {
            let (mut store, _) = Store::open(&data);
            let project = add(&mut store, &temp.sub("w")).unwrap();
            let session = store
                .add_session(&project.id, "옛 세션", "cmd", Agent::None, "")
                .unwrap();
            store.rename_project(&project.id, "  새 프로젝트 ").unwrap();
            store.rename_session(&session.id, "새 세션").unwrap();
            (project, session)
        };
        let (store, _) = Store::open(&data);
        let state = store.state();
        let p = state.projects.iter().find(|p| p.id == project.id).unwrap();
        let s = state.sessions.iter().find(|s| s.id == session.id).unwrap();
        // 앞뒤 공백은 지우고, 이름 외의 값은 그대로다.
        assert_eq!(p.name, "새 프로젝트");
        assert_eq!(p.path, project.path);
        assert_eq!(s.name, "새 세션");
        assert_eq!((s.project_id.as_str(), s.shell.as_str()), (project.id.as_str(), "cmd"));
    }

    #[test]
    fn rejects_empty_too_long_and_unknown_names_without_changing_anything() {
        let temp = Temp::new("rename-bad");
        let (mut store, _) = Store::open(&temp.0.join("data"));
        let project = add(&mut store, &temp.sub("w")).unwrap();
        let session = store
            .add_session(&project.id, "세션", "cmd", Agent::None, "")
            .unwrap();
        let too_long = "가".repeat(MAX_NAME + 1);
        for bad in ["", "   ", too_long.as_str()] {
            assert!(store.rename_project(&project.id, bad).is_err(), "{bad:?}");
            assert!(store.rename_session(&session.id, bad).is_err(), "{bad:?}");
        }
        assert!(store.rename_project("없음", "x").is_err());
        assert!(store.rename_session("없음", "x").is_err());
        assert_eq!(store.state().projects[0].name, "이름");
        assert_eq!(store.state().sessions[0].name, "세션");
        // 글자 수 기준이라 한글 MAX_NAME자는 허용한다.
        store.rename_session(&session.id, &"가".repeat(MAX_NAME)).unwrap();
    }

    #[test]
    fn a_failed_rename_leaves_memory_unchanged() {
        let temp = Temp::new("rename-fail");
        let data = temp.0.join("data");
        let (mut store, _) = Store::open(&data);
        let project = add(&mut store, &temp.sub("w")).unwrap();
        // 저장 파일 자리에 폴더를 두어 저장(이름 바꾸기)이 실패하게 만든다.
        fs::remove_file(data.join(FILE)).unwrap();
        fs::create_dir(data.join(FILE)).unwrap();
        assert!(store.rename_project(&project.id, "바꾼 이름").is_err());
        assert_eq!(store.state().projects[0].name, "이름");
    }

    fn pane(session: &str) -> Node {
        Node::Pane {
            session: Some(session.into()),
        }
    }

    fn split(ratio: f64, first: Node, second: Node) -> Node {
        Node::Split {
            dir: Dir::Row,
            ratio,
            first: Box::new(first),
            second: Box::new(second),
        }
    }

    #[test]
    fn keeps_the_layout_and_saved_layouts_after_reopening() {
        let temp = Temp::new("layout");
        let tree = split(0.6, pane("s1"), pane("s2"));
        {
            let (mut store, _) = Store::open(&temp.0);
            store.set_layout(tree.clone()).unwrap();
            store.save_layout(" 둘 ", pane("s1")).unwrap();
            store.save_layout("셋", tree.clone()).unwrap();
            // 같은 이름은 덮어쓴다.
            store.save_layout("둘", tree.clone()).unwrap();
        }
        let (store, warning) = Store::open(&temp.0);
        assert_eq!(warning, None);
        assert_eq!(store.state().layout.as_ref(), Some(&tree));
        let saved = &store.state().saved_layouts;
        assert_eq!(
            saved.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            ["둘", "셋"]
        );
        assert_eq!(saved[0].tree, tree);
    }

    #[test]
    fn deletes_a_saved_layout() {
        let temp = Temp::new("layout-delete");
        let (mut store, _) = Store::open(&temp.0);
        store.save_layout("a", pane("s1")).unwrap();
        let id = store.state().saved_layouts[0].id.clone();
        store.delete_layout(&id).unwrap();
        assert!(store.state().saved_layouts.is_empty());
        assert!(store.delete_layout(&id).is_err());
    }

    #[test]
    fn rejects_layouts_the_screen_cannot_show() {
        let temp = Temp::new("layout-reject");
        let (mut store, _) = Store::open(&temp.0);
        // 칸 수는 화면 크기로만 막는다(D153). 여기서는 읽지 못할 만큼 깊은 배치만 거른다.
        let absurd = (0..65).fold(pane("s0"), |tree, _| split(0.5, tree, pane("s")));
        assert!(store.set_layout(absurd.clone()).is_err());
        for ratio in [0.1, 0.9, f64::NAN] {
            assert!(
                store
                    .set_layout(split(ratio, pane("a"), pane("b")))
                    .is_err(),
                "{ratio}"
            );
        }
        assert!(store.save_layout("a", absurd).is_err());
        assert!(store.save_layout("  ", pane("a")).is_err());
        assert!(store.save_layout(&"가".repeat(41), pane("a")).is_err());
        for n in 0..20 {
            store.save_layout(&format!("{n}"), pane("a")).unwrap();
        }
        assert!(store.save_layout("21", pane("a")).is_err());
        assert!(store.save_layout("0", pane("b")).is_ok());
        assert_eq!(store.state().layout, None);
    }

    #[test]
    fn opens_a_file_saved_before_layouts_existed() {
        let temp = Temp::new("layout-old");
        fs::write(
            temp.0.join(FILE),
            r#"{"version":1,"nextId":3,"projects":[],"sessions":[]}"#,
        )
        .unwrap();
        let (store, warning) = Store::open(&temp.0);
        assert_eq!(warning, None);
        assert_eq!(store.state().next_id, 3);
        assert_eq!(store.state().layout, None);
        assert!(store.state().saved_layouts.is_empty());
    }

    #[test]
    fn drops_only_the_layouts_it_cannot_show() {
        let temp = Temp::new("layout-bad");
        let bad = r#"{"type":"split","dir":"row","ratio":0.99,
            "first":{"type":"pane","session":null},"second":{"type":"pane","session":null}}"#;
        let good = r#"{"type":"pane","session":"s1"}"#;
        fs::write(
            temp.0.join(FILE),
            format!(
                r#"{{"version":1,"nextId":9,"projects":[],"sessions":[],"layout":{bad},
                "savedLayouts":[{{"id":"l1","name":"a","tree":{bad}}},{{"id":"l2","name":"b","tree":{good}}}]}}"#
            ),
        )
        .unwrap();
        let (store, _) = Store::open(&temp.0);
        // 다른 창이 쓰는 중이라 읽기만 할 때도 같다.
        let (second, _) = Store::open(&temp.0);
        assert!(second.used_elsewhere());
        assert_eq!(second.state().layout, None);
        assert_eq!(second.state().saved_layouts.len(), 1);
        assert_eq!(store.state().next_id, 9);
        assert_eq!(store.state().layout, None);
        assert_eq!(store.state().saved_layouts.len(), 1);
        assert_eq!(store.state().saved_layouts[0].id, "l2");
    }

    #[test]
    fn reads_the_layout_shape_the_screen_sends() {
        let sent = r#"{"type":"split","dir":"col","ratio":0.5,
            "first":{"type":"pane","session":"s1"},"second":{"type":"pane","session":null}}"#;
        let tree: Node = serde_json::from_str(sent).unwrap();
        assert_eq!(
            serde_json::to_value(&tree).unwrap(),
            serde_json::from_str::<serde_json::Value>(sent).unwrap()
        );
    }
}
