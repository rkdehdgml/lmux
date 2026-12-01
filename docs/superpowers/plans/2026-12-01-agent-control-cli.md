# 에이전트 제어 CLI(`lmuxctl`) 구현 계획

> **작업자에게:** `superpowers:subagent-driven-development`(권장) 또는 `superpowers:executing-plans`로 작업 단위로 구현한다. 단계는 체크박스(`- [ ]`)로 추적한다. 모든 작업은 TDD(실패하는 테스트 → 구현)로 한다.

**목표:** Lmux 안의 Claude가 같은 Lmux의 다른 에이전트 세션(Codex 등)을 찾아 지시하고, 화면을 읽고, 끝날 때까지 기다리게 한다.

**구조:** 앱이 127.0.0.1 전용 제어 서버(`tiny_http`, Bearer 토큰)를 열고, 설치 때 같이 깔리는 콘솔 CLI `lmuxctl`이 접속 파일(`control.json`)을 읽어 호출한다. 화면 글자는 링버퍼 스냅샷을 `vt100`으로 해석해 얻고, 지시 전송은 상태 규칙을 통과한 경우에만 한다.

**기술:** Rust(Tauri 2, `tiny_http`, `vt100` 추가), React는 `state-changed` 이벤트 수신만, NSIS 번들.

**설계서:** `docs/superpowers/specs/2026-11-30-agent-control-cli-design.md` (개정 2026-12-01, 사용자 승인). 작업자는 이 계획과 설계서를 함께 읽는다.

## Global Constraints (설계서 값 그대로)
- 서버: `127.0.0.1:0`(임의 포트), 훅 서버와 **별도 서버·별도 토큰**. 토큰 32바이트 hex, 모든 요청 `Authorization: Bearer <토큰>`, 상수 시간 비교, 없거나 틀리면 **404**. 요청 본문 상한 **64KiB**.
- 접속 파일 `<데이터 폴더>/control.json` = `{"port":…, "token":…, "pid":…}`. 시작 때 쓰고 종료 때 지운다. 데이터 폴더는 `LMUX_DATA_DIR`을 따른다.
- API는 `/v1` 아래: `GET /sessions`, `GET /sessions/:id/screen?lines=N`(기본 40, 최대 200), `POST /sessions/:id/send {text, wait?}`, `GET /sessions/:id/wait?idle=S&timeout=T`(기본 idle 5, timeout 600, 상한 1800), `POST /spawn {agent, project?}`.
- 제어 대상은 `agent`가 **claude 또는 codex**인 세션뿐(`custom`·`none`은 send·spawn 거절). 자기 자신(`LMUX_SESSION_ID`와 같은 세션)에게 send 거절. 종료된 세션에 send 거절.
- 종류 이름(`codex`·`claude`)으로 지정할 때 후보가 1개일 때만 허용, 여러 개면 **409와 후보 목록**(자동 선택 금지).
- 전송 허용 상태는 `idle`뿐. `working`·`waiting`·`unknown`은 409. `wait` 값이 있으면 **전송 전에** 그 시간(초)까지 idle을 기다린 뒤 보낸다.
- 지시 텍스트: 최대 **16KiB**, 개행·탭 외 제어 문자(ESC 포함)가 있으면 거절. 붙여넣기 괄호 모드(DEC 2004)면 괄호로 감싸 넣고 **300ms 뒤** Enter를 따로 보낸다.
- Codex 상태(화면 글자): `waiting` = `Press enter to confirm or esc to cancel` 또는 (`Would you like to`로 시작하는 질문 + `Yes, proceed (y)`), `working` = `esc to interrupt`, `idle` = 입력줄(`›`로 시작, `Ask Codex to do anything` 또는 입력 중인 글)이 보이고 위 두 표식이 없고 **마지막 출력이 `busyMs`(기본 3초) 이상 전**. 표식이 없는데 마지막 출력이 3초 안이면 `working`(방금 끝났거나 그리는 중으로 보고 보내지 않음), 입력줄도 안 보이면 `unknown`. 표식 문자열은 **한 파일**(`control/patterns.rs`)에만 둔다.
- Claude 상태: 기존 `HookStates`(`HookEntry.live: Option<Live>`): Working→working, Waiting→waiting, Done→idle, 훅이 아직 없으면(`None`) Codex와 같은 출력 시간 기준(조용하면 idle).
- `spawn`: `project` 없으면 호출 세션의 프로젝트, 그것도 없으면 호출자 `cwd`가 속한 등록 프로젝트, 없으면 거절. 같은 프로젝트·종류가 **실행 중이면 재사용**. 세션 이름 `Codex (자동)` / `Claude (자동)`, 패널에 올리지 않음(숨김), 기본 크기 **120×32**, 생성 뒤 `state-changed` 이벤트.
- 기록 `<데이터 폴더>/control.log`: 시각, 호출 세션, 대상, 지시 앞 **200자**, 감지한 Codex 버전(알면). 크기 **1MiB**에서 회전.
- 세션 환경 변수: `LMUX_SESSION_ID`, `LMUX_CLI`(lmuxctl 전체 경로), PATH 앞에 lmuxctl 폴더. **WSL 세션은 제외.**
- 사용자 홈의 스킬·설정 파일은 Lmux가 쓰지 않는다. 스킬 파일은 저장소 `skills/lmux-cli/SKILL.md`.
- git은 사용자가 지시할 때만(`CLAUDE.md`). 아래 "커밋" 단계는 **사용자가 커밋을 지시했을 때만** 실행한다.

## Review Focus (설계서가 암시하지만 작업 테스트가 놓치기 쉬운 것)
1. Codex가 막 끝난 직후(작업 표식이 사라진 직후)에 send → `busyMs` 보조 규칙으로 거절되는가 (Task 3).
2. 지시에 ESC·제어 문자·한글·이모지·16KiB 경계 → 거절/정확한 UTF-8 전달 (Task 4).
3. 같은 종류 세션이 둘 이상 → 자동 선택하지 않고 후보 목록과 함께 409 (Task 6).
4. 앱이 죽어 낡은 `control.json`이 남음(pid 없음) → CLI가 "Lmux가 실행 중이 아니에요"(종료 코드 2) (Task 8).
5. 종료된 세션·자기 자신·`none` 세션에 send, 화면 줄 수 요청이 200 초과 (Task 6).
6. 한글 폭이 2칸인 화면 변환, 커서 이동으로 덮어쓴 줄 (Task 1).

---

### Task 1: 화면 글자 변환 (`control/screen.rs`)
**Files:** Create `src-tauri/src/control/mod.rs`, `src-tauri/src/control/screen.rs`; Modify `src-tauri/Cargo.toml`(`vt100 = "0.18"`), `src-tauri/src/lib.rs`(`mod control;`)
**Interfaces:** Produces `pub fn render(bytes: &[u8], cols: u16, rows: u16, last_lines: usize) -> String` — 바이트를 `cols×rows` 화면에 넣어 현재 화면의 글자를 돌려준다. 각 줄 오른쪽 공백 제거, 끝의 빈 줄 제거, 마지막 `last_lines`줄만.
- [ ] 테스트 먼저: `renders_plain_and_colored_text`(색 ESC 시퀀스 제거), `cursor_overwrite_keeps_only_the_final_text`(`abc\r` 뒤 `X` → `Xbc`), `korean_wide_chars_are_not_cut`(`한글 test`), `limits_to_last_lines`(rows보다 많은 줄 입력 시 마지막 N줄), `empty_input_is_empty_string`. 실행해 컴파일 실패/실패를 확인.
- [ ] `vt100::Parser::new(rows, cols, 0)`에 `process(bytes)` 후 `screen().contents()`를 줄 단위로 정리해 구현. 통과 확인(`cargo test control::screen`).
- [ ] (사용자 지시 시) 커밋.

### Task 2: 세션 스냅샷과 입력 시각 (`session.rs`)
**Files:** Modify `src-tauri/src/session.rs`, `src-tauri/src/ring.rs`(모드 조회)
**Interfaces:** Produces
- `pub struct Snapshot { pub bytes: Vec<u8>, pub cols: u16, pub rows: u16, pub run: u64, pub exit_code: Option<u32>, pub idle_ms: u64, pub bracketed_paste: bool }`
- `Sessions::snapshot(&self, id: &str) -> Result<Snapshot, String>` (없는 세션 → `"세션이 없어요"`)
- `Ring::mode(&self, n: u16) -> bool` (DEC 개인 모드 n의 현재 상태)
- 세션 크기를 시작·`resize` 때 기록하고, 출력이 들어올 때마다 마지막 출력 시각을 갱신한다.
- [ ] 테스트 먼저: `snapshot_reports_size_and_recent_output`(시작 크기 80×24, 출력 후 `idle_ms` 작음, 잠시 후 증가), `snapshot_follows_resize`, `ring_mode_tracks_bracketed_paste`(`ESC[?2004h` 후 true, `l` 후 false), `snapshot_of_unknown_session_is_an_error`. 실제 셸 대신 기존 `session.rs` 테스트가 쓰는 방식(짧은 명령 세션)을 따른다.
- [ ] 구현 후 `cargo test`(session·ring 전체) 통과 확인. 기존 훅·화면 동작 회귀 없음 확인.

### Task 3: 상태 판별 (`control/state.rs`, `control/patterns.rs`)
**Files:** Create `src-tauri/src/control/state.rs`, `src-tauri/src/control/patterns.rs`
**Interfaces:** Consumes Task 1(`render` 결과 문자열). Produces
- `pub enum AgentState { Idle, Working, Waiting, Unknown }` (`Serialize` 소문자)
- `pub fn classify(agent: Agent, hook: Option<&Live>, screen: &str, idle_ms: u64) -> AgentState`
- `patterns.rs`: 위 표식 문자열 상수와 `pub const BUSY_MS: u64 = 3000;`
- [ ] 테스트 먼저(**실제 Codex 0.172.0 화면 글자를 그대로 상수로** 넣는다. 출처: 설계서 11절): `codex_approval_screen_is_waiting`, `codex_working_line_is_working`, `codex_idle_prompt_is_idle`, `codex_just_finished_is_working_within_busy_ms`(표식 없음·입력줄 있음·`idle_ms=500` → `Working`), `codex_prompt_after_busy_ms_is_idle`(`idle_ms=3000` → `Idle`), `codex_without_any_marker_is_unknown`, `claude_hook_states_map_directly`(Working/Waiting/Done→Idle), `claude_without_hook_uses_output_quiet_time`, `waiting_wins_over_working_when_both_visible`.
- [ ] `classify` 구현: Claude는 훅 우선, Codex는 화면 표식 → 출력 시간 보조 → Unknown. 통과 확인.

### Task 4: 지시 정제와 전송 바이트 (`control/send.rs`)
**Files:** Create `src-tauri/src/control/send.rs`
**Interfaces:** Produces
- `pub fn sanitize(text: &str) -> Result<String, String>` (끝 개행 제거, 16KiB 초과·제어 문자(개행·탭 제외) 거절, 빈 문자열 거절)
- `pub fn payload(text: &str, bracketed: bool) -> Vec<u8>` (괄호 모드면 `ESC[200~ … ESC[201~`)
- `pub const ENTER_DELAY_MS: u64 = 300;`
- [ ] 테스트 먼저: `rejects_escape_and_control_chars`, `accepts_korean_emoji_newline_tab`, `rejects_over_16kib_but_accepts_exactly_16kib`, `rejects_empty_and_whitespace_only`, `wraps_in_bracketed_paste_only_when_enabled`, `payload_is_exact_utf8`. 실패 확인 후 구현.

### Task 5: 제어 서버 뼈대 (`control/server.rs`)
**Files:** Create `src-tauri/src/control/server.rs`
**Interfaces:** Produces
- `pub trait ControlApi: Send + Sync + 'static { fn sessions(&self, caller: Option<&str>) -> Vec<SessionInfo>; fn screen(&self, id: &str, lines: usize) -> Result<String, ApiError>; fn send(&self, caller: Option<&str>, id: &str, text: &str, wait: Option<u64>) -> Result<(), ApiError>; fn wait(&self, id: &str, idle: u64, timeout: u64) -> Result<WaitResult, ApiError>; fn spawn(&self, caller: Option<&str>, agent: &str, project: Option<&str>) -> Result<SessionInfo, ApiError>; }`
- `pub struct ApiError { pub status: u16, pub message: String, pub candidates: Vec<SessionInfo> }`
- `pub struct ControlServer`; `ControlServer::start(token: String, api: Arc<dyn ControlApi>) -> io::Result<ControlServer>`; `.port() -> u16`
- 호출자 식별: 요청 헤더 `X-Lmux-Session`(CLI가 `LMUX_SESSION_ID`를 넣음)을 `caller`로 전달.
- [ ] 테스트 먼저(가짜 `ControlApi` + 실제 TCP, 기존 `hook_server.rs` 테스트의 `http_post` 방식): `no_token_or_wrong_token_is_404`, `valid_token_reaches_the_api`, `body_over_64kib_is_413`, `unknown_route_is_404`, `api_error_status_and_candidates_are_returned_as_json`, `screen_lines_over_200_are_clamped_to_200`, `wait_defaults_and_caps`(idle 5·timeout 600·상한 1800), `caller_header_is_passed`.
- [ ] 구현: `tiny_http`, 요청마다 스레드(훅 서버와 동일), 토큰은 상수 시간 비교(`sha2`는 이미 의존성 — 길이가 같은 바이트의 XOR 누적으로 직접 구현해도 됨). 통과 확인.

### Task 6: 실제 API 구현 (`control/app_api.rs`)
**Files:** Create `src-tauri/src/control/app_api.rs`; Modify `src-tauri/src/lib.rs`(앱 핸들을 쥔 `ControlApi` 구현 생성부)
**Interfaces:** Consumes Task 2·3·4·5. Produces `pub struct AppApi { app: AppHandle }` implements `ControlApi`; `pub struct SessionInfo { id, name, project, project_path, agent, shell, running, place, state, idle_sec, is_self }` (camelCase 직렬화).
- 목록: 저장소 세션 + `Sessions::running` + 훅 상태 + 저장된 배치(`state.layout`)에서 패널 위치 문자열(`"1번 패널"`… 또는 `"숨김"`) + Task 3 상태.
- 종류 이름 해석: `"codex"`/`"claude"` → 후보 1개면 그것, 0개면 404(`spawn` 안내 문구), 2개 이상이면 409 + candidates.
- `send`: 제어 대상 종류 확인 → 자기 자신/종료됨 거절 → 상태가 idle이 아니면 409(이유 문구에 현재 상태와 "승인 대기 중" 등 구분) → `wait`가 있으면 폴링(200ms)으로 idle 대기 후 재판정 → `payload` 전송 → `ENTER_DELAY_MS` 뒤 `\r` 전송 → 로그 기록(Task 8).
- `wait`: idle초 동안 출력이 멈추면 반환, 세션이 끝나면 즉시 `{"ended":true}`, timeout이면 `{"timedOut":true}`.
- [ ] 테스트 먼저(실제 `Sessions` + 임시 데이터 폴더의 `Workspace`로 가짜 에이전트 세션을 구성하거나, 상태·세션 조회 부분을 얇은 트레이트/함수로 분리해 단위 테스트): `kind_name_with_two_sessions_is_409_with_candidates`, `kind_name_with_none_is_404`, `send_to_none_or_custom_agent_is_rejected`, `send_to_self_is_rejected`, `send_to_ended_session_is_rejected`, `send_while_working_or_waiting_is_409`, `send_with_wait_sends_after_idle`, `wait_returns_when_output_stops`, `wait_returns_ended_when_session_exits`, `list_marks_self_and_hidden`.
- [ ] 구현 후 `cargo test control` 통과 확인.

### Task 7: `spawn`과 `session_start` 분리
**Files:** Modify `src-tauri/src/lib.rs`(`session_start` → `start_session(app, id, cols, rows)` 핵심 함수 + 얇은 명령 래퍼), `src-tauri/src/control/app_api.rs`, `src/App.tsx`
**Interfaces:** Produces `fn start_session(app: &AppHandle, id: &str, cols: u16, rows: u16) -> Result<SessionStarted, String>` — 화면 없이도 쓸 수 있는 시작 핵심. `AppApi::spawn`이 사용한다.
- [ ] 테스트 먼저: `spawn_creates_a_hidden_session_in_the_callers_project`, `spawn_reuses_a_running_session_of_the_same_kind`, `spawn_rejects_custom_and_none`, `spawn_without_any_project_is_an_error`(호출자도 cwd도 없음), `spawn_uses_120x32`. 기존 `session_start` 동작(훅 파일, 토큰 등록, FileTracker)이 그대로인지 기존 테스트·e2e로 확인.
- [ ] 리팩터링은 **동작을 바꾸지 않는다**: 분리 전후 `cargo test`와 `scripts/e2e/stage-2.sh`가 동일하게 통과해야 한다. 생성 후 `app.emit("state-changed", ())`, `App.tsx`가 이를 받아 `api.appState()`로 사이드바를 갱신(React 테스트 1개 추가).

### Task 8: 접속 파일·기록·세션 환경 변수
**Files:** Create `src-tauri/src/control/discovery.rs`, `src-tauri/src/control/log.rs`; Modify `src-tauri/src/lib.rs`(setup에서 서버 시작·파일 쓰기, `RunEvent::Exit`에서 삭제), `src-tauri/src/shell.rs`(환경 변수)
**Interfaces:** Produces `discovery::write(dir, port, token) -> io::Result<()>`, `discovery::remove(dir)`, `discovery::read_live(dir) -> Option<Info{port, token, pid}>`(pid가 살아 있지 않으면 `None`), `log::append(dir, entry: &LogEntry)`(1MiB 회전, 지시는 앞 200자), `shell::command`가 세션 환경에 `LMUX_SESSION_ID`·`LMUX_CLI`·PATH 앞 lmuxctl 폴더를 넣는 인자(WSL 제외).
- [ ] 테스트 먼저: `discovery_roundtrip`, `read_live_ignores_a_dead_pid`, `remove_deletes_the_file`, `log_truncates_text_to_200_chars`, `log_rotates_at_1mib`, `session_env_contains_ids_and_path_except_wsl`, `server_start_failure_does_not_block_the_app`(시작 실패를 로그만 남기고 앱은 계속).
- [ ] 구현·통과 확인. `LMUX_DATA_DIR`을 쓰는 임시 폴더에서 파일이 생기고 종료 때 지워지는지 확인.

### Task 9: CLI `lmuxctl` (`src-tauri/src/bin/lmuxctl.rs`)
**Files:** Create `src-tauri/src/bin/lmuxctl.rs`; Modify `src-tauri/Cargo.toml`(`[[bin]] name = "lmuxctl"`, 필요하면 `src/bin` 자동 인식)
**Interfaces:** Consumes Task 8(`discovery::read_live`) 의 접속 파일 형식. Produces 명령: `sessions`, `screen <id|종류> [--lines N]`, `send <id|종류> <텍스트|-> [--wait SEC]`(`-`는 표준입력), `wait <id|종류> [--idle S] [--timeout T]`, `spawn <종류> [--project 이름]`, `help`; 공통 `--json`. 종료 코드: 0 성공, 1 거절/오류(한국어 한 줄 이유), 2 Lmux가 실행 중이 아님.
- HTTP는 새 의존성 없이 `std::net::TcpStream`으로 최소 구현(요청 줄·헤더·본문, `Connection: close`). 헤더 `Authorization: Bearer …`, `X-Lmux-Session: $LMUX_SESSION_ID`.
- [ ] 테스트 먼저(인자 해석은 순수 함수로 분리): `parses_all_commands_and_flags`, `unknown_command_prints_help_and_exits_1`, `send_dash_reads_stdin`, `missing_control_file_exits_2_with_message`, `dead_pid_control_file_exits_2`, `json_flag_prints_raw_json`, `409_candidates_are_listed_for_humans`.
- [ ] 구현 후 가짜 서버(Task 5 테스트 서버)로 통합 확인.

### Task 10: 설치 파일에 포함
**Files:** Modify `src-tauri/tauri.conf.json`(번들 설정), 필요하면 `src-tauri/build.rs`
- [ ] 먼저 **실험**: `lmuxctl.exe`를 `bundle.resources`(또는 `externalBin`)로 포함해 `npx tauri build` → NSIS 설치(임시 폴더에 `/D=`) → 설치 폴더에서 `lmuxctl.exe` 위치 확인. 같은 폴더에 깔리는 방식을 고르고 그 결과를 `docs/superpowers/notes/lmuxctl-bundle.md`에 기록. 안 되면 대안(NSIS 훅으로 복사)을 쓰고 이유를 적는다.
- [ ] `LMUX_CLI` 경로가 설치본·개발 빌드(`target\release`) 모두에서 맞게 계산되는지 단위 테스트(`cli_path_is_next_to_the_app_exe`).
- [ ] 설치본의 세션에서 `lmuxctl sessions`가 동작하는지 확인(설치는 currentUser, UAC 없음).

### Task 11: 사용법 안내
**Files:** Create `skills/lmux-cli/SKILL.md`; Modify `lmuxctl help` 출력, `docs/handoff.md`, `README.md`(짧은 절)
- 스킬 내용: 언제 쓰나("열려 있는 Codex에 검증 맡겨"), 명령 표, 절차(`sessions` → 없으면 `spawn codex` → `send` → `wait` → `screen`), 거절 문구별 행동(승인 대기면 사용자에게 알리고 직접 승인하지 말 것), WSL 한계.
- [ ] `lmuxctl help`와 스킬의 명령 목록이 일치하는지 확인하는 테스트(`help_lists_every_command_in_the_skill`: 스킬 파일의 명령 줄을 파싱해 help 출력과 비교).
- 사용자 홈에 파일을 쓰지 않는다. 설치 안내(복사 한 줄)만 문서에 적는다.

### Task 12: 실제 앱·실제 Codex 검증
**Files:** Create `scripts/e2e/control.sh`
- [ ] 가짜 Codex(입력을 파일에 남기고 `esc to interrupt`/승인 문구를 번갈아 그리는 스크립트)로 `sessions → spawn → send → wait → screen`, 승인 대기 중 send 거절, 자기 자신 거절, 앱 종료 뒤 `control.json` 삭제, 낡은 파일에서 종료 코드 2.
- [ ] **실제 Codex**(읽기 전용, 임시 폴더, 사용자 허용 2026-12-01): 세션 목록에서 Codex 상태가 idle→working→waiting으로 바뀌는지, 승인 대기 중 send가 거절되는지, 거부 직후 화면이 어떻게 변하는지(설계서 11절의 미확인 항목)를 확인해 설계서 11절에 결과를 추가한다. 파일 수정·네트워크 승인 화면도 가능하면 확인해 `patterns.rs`에 반영(테스트 상수 추가).
- [ ] 설치본에서 `lmuxctl`이 PATH에 보이는지, Lmux 세션 안의 Claude(또는 셸)에서 호출되는지 확인.
- [ ] 기존 회귀: `stage-4.sh`(2·3 포함), `rename.sh`, `paste-image.sh`.

### Task 13: 마무리와 교차검증
- [ ] `npm test`, `cargo test`, `npx tsc --noEmit`, `npx tauri build` 통과. 유휴 CPU·메모리(`C:\...\scratchpad\mem.ps1` 방식)를 측정해 제어 서버가 **유휴 때 CPU를 쓰지 않는지**(10초에 0.2초 미만) 확인하고 결과를 기록.
- [ ] 프로젝트 규칙대로 Codex 교차검증(열어 둔 Codex 세션, Read Only 확인) + 새 Claude 검토 에이전트. 높음·중간이 0이 될 때까지 반복. 결과는 `docs/reviews/control-cli.md`.
- [ ] `docs/decisions.md`(D59~), `docs/progress.md`, `docs/handoff.md` 갱신.
