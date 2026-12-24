import { invoke } from "@tauri-apps/api/core";
import type { Node } from "./layout";

export type Agent = "none" | "claude" | "codex" | "custom";
export type Kind = "svn" | "git" | "folder";

export type Project = {
  id: string;
  name: string;
  path: string;
  kind: Kind;
  defaultShell: string;
  defaultAgent: Agent;
  /** 켜면 새 세션마다 별도 작업 폴더(git worktree)에서 일한다. */
  worktree: boolean;
  /** 변경 사항에서 숨길 규칙(`changesTree.ts`). */
  hiddenPaths?: string[];
};

export type SessionRecord = {
  id: string;
  projectId: string;
  name: string;
  shell: string;
  agent: Agent;
  customCommand: string;
  /** worktree 방식으로 만든 세션의 작업 폴더. */
  worktreePath?: string | null;
  /** WSL 세션이 매달린 tmux pane. 없으면 tmux 없이 도는 세션이다. */
  tmuxPaneId?: string | null;
  /** 이 세션만 쓰는 Claude 계정(로그인 이메일, 소문자). 없으면 그 위치의 기본 로그인. */
  account?: string | null;
  /** 워크플로가 지정한 모델(없으면 기본). */
  model?: string;
  /** Codex 읽기 전용(-s read-only)으로 띄웠는지. */
  readonly?: boolean;
};

/** 사이드바에서 묶은 세션들. 묶음을 열면 묶인 개수만큼 화면이 나뉜다. */
export type SessionGroup = { id: string; projectId: string; name: string; members: string[] };

export type SavedLayout ={ id: string; name: string; tree: Node };
export type StoredState = {
  projects: Project[];
  sessions: SessionRecord[];
  layout: Node | null;
  savedLayouts: SavedLayout[];
  groups?: SessionGroup[];
  /** 저장 개정 번호. 더 작은 번호의 응답은 옛 상태라 버린다. */
  rev?: number;
};
export type Shell = { id: string; name: string };
export type Created = { id: string; state: StoredState };

export type NewProject = { name: string; path: string; shell: string; agent: Agent; worktree?: boolean };
export type NewSession = {
  projectId: string;
  name: string;
  shell: string;
  agent: Agent;
  customCommand: string;
  prompt: string;
  /** 워크플로 규칙(시스템 지침으로 주입). 일반 세션은 보내지 않는다. */
  rules?: string;
  account?: string;
  /** 워크플로 노드의 모델(Claude `--model`, Codex `-m`). 없으면 기본. */
  model?: string;
  /** Codex 읽기 전용(`-s read-only`). Claude는 거절된다. */
  readonly?: boolean;
};

export type WfAgent = "claude" | "codex" | "user";
export type WfEnv = "WSL" | "Windows";
export type WfNode = {
  id: string;
  title: string;
  agent: WfAgent;
  /** ""이면 기본 모델 */
  model: string;
  /** ""이면 기본 계정 */
  account: string;
  skills: string[];
  readonly: boolean;
  prompt: string;
  /** 지침서(.md) 파일 경로. 비면 없음(공유 JSON에는 담지 않는다) */
  guide?: string;
  x: number;
  y: number;
};
/** `loop`가 true면 뒤→앞 되돌림 연결(점선). */
export type WfEdge = { from: string; to: string; loop: boolean };
export type Workflow = {
  id: string;
  name: string;
  env: WfEnv;
  maxRounds: number;
  nodes: WfNode[];
  edges: WfEdge[];
  /** 공유받아 가져온 워크플로(목록에 "외부"로 작게 표시) */
  imported?: boolean;
};
export type AgentModel = { id: string; label: string; note?: string };
export type AgentSkill = { name: string; desc?: string };
export type AgentOptions = {
  claude: { models: AgentModel[]; skills: AgentSkill[]; accounts: string[] };
  codex: { models: AgentModel[]; skills: AgentSkill[] };
  warnings: string[];
};
/** 백엔드 응답이 비었거나 일부만 있어도 화면이 깨지지 않게 채운다. */
export function normalizeAgentOptions(r: unknown): AgentOptions {
  const o = (r && typeof r === "object" ? r : {}) as Partial<Record<string, Record<string, unknown>>> & { warnings?: unknown };
  const arr = <T,>(v: unknown): T[] => (Array.isArray(v) ? (v as T[]) : []);
  return {
    claude: { models: arr(o.claude?.models), skills: arr(o.claude?.skills), accounts: arr<string>(o.claude?.accounts) },
    codex: { models: arr(o.codex?.models), skills: arr(o.codex?.skills) },
    warnings: arr<string>(o.warnings),
  };
}
export type WfNodeState = "run" | "ask" | "done";
export type WorkflowRun = {
  /** "g:<묶음 id>" 또는 "s:<세션 id>" */
  key: string;
  workflowId: string;
  /** 시작 때 복사해 둔 정의 */
  workflow: Workflow;
  projectId: string;
  nodeState: Record<string, WfNodeState>;
  round: number;
  hold: boolean;
  lastReportAt: number;
  startedAt: number;
  lessonsOn: boolean;
  sessions: string[];
};

export type VaultInfo = { root: string | null; installed: boolean };
export type VaultEntry = { name: string; rel: string; isDir: boolean };
export type VaultNote = { rel: string; props: Record<string, string>; body: string; raw: string; hash: string };
export type Lesson = {
  id: string;
  title: string;
  scope: "프로젝트" | "전체";
  project: string;
  when: string;
  dont: string;
  instead: string;
  status: "초안" | "확인됨";
  recur: number;
  hash: string;
  approved: boolean;
};

export const AGENTS: { id: Agent; name: string }[] = [
  { id: "claude", name: "Claude Code" },
  { id: "codex", name: "Codex" },
  { id: "custom", name: "직접 입력" },
  { id: "none", name: "셸만" },
];

export type TokenCounts = { input: number; output: number; cacheCreation: number; cacheRead: number };
export type WindowUsage = { today: TokenCounts; fiveHour: TokenCounts; sevenDay: TokenCounts };
/** Claude가 알려 준 구독 한도 창. `resetsAt`은 초기화 시각(Unix epoch 초). */
export type RateWindow = { usedPercentage: number; resetsAt: number };
export type RateLimits = {
  fiveHour: RateWindow | null;
  sevenDay: RateWindow | null;
  /** 값을 받은 시각(ms) */
  updatedMs: number;
};
/** Claude 계정 전환 상태. `scope`는 "default"(Windows) 또는 "wsl:<배포판>". */
export interface ClaudeSwitchInfo {
  scope: string;
  current: string | null;
  saved: string[];
  pending: string | null;
  sessions: number;
  switching: boolean;
  waiting: number;
  /** Claude만: 기본 로그인이 아닌 계정으로 고정돼 돌고 있는 세션 수(계정별). */
  pinned?: { email: string; count: number }[];
  /** Claude만: 화면 중계가 끊긴 채 pane만 기록된 세션 수. */
  unlinked?: number;
}

/** Codex 계정 전환 정보. 계정은 내부 키(지문)이고 화면 이름은 `labels`(가린 이메일 또는 "API 키 …끝 4자리").
 * `blocked`는 전환할 수 없는 이유(keyring 저장 등). */
export interface CodexSwitchInfo extends ClaudeSwitchInfo {
  labels: Record<string, string>;
  blocked: string | null;
}

export interface SkillInfo {
  scope: string;
  /** missing 없음 · same 설치됨 · different 같은 이름의 다른 내용. 읽지 못하면 null */
  state: "missing" | "same" | "different" | null;
  path: string;
  error: string | null;
}

export type AccountSummary = {
  name: string;
  kind: "claude" | "codex";
  /** 로그인한 계정의 이메일(알 수 없으면 null) */
  email: string | null;
  paths: string[];
  /** 이 계정을 쓰는 곳(같은 이메일이면 둘 다) */
  platforms: ("windows" | "wsl")[];
  usage: WindowUsage;
  /** 이 계정으로 띄운 Claude 세션이 응답하기 전에는 null */
  rateLimits: RateLimits | null;
};

export type VcsTool = "git" | "svn";
export type VcsToolInfo = {
  installed: boolean;
  /** 바로 설치할 수 있는지(winget이 있는지). */
  winget: boolean;
  command: string;
  page: string;
};

export type FileStatus = "M" | "A" | "D" | "?" | "C" | "!" | "R" | "~";
export type ChangedFile = {
  relPath: string;
  status: FileStatus;
  sessionIds: string[];
  isConflict: boolean;
  isDir?: boolean;
  /** SVN 속성만 바뀌었다. */
  propOnly?: boolean;
};
export type ChangeSummary = {
  kind: Kind;
  revision: string | null;
  branch: string | null;
  files: ChangedFile[];
};
/** 한 파일의 비교(뒤쪽 `FileDiff`). `text`는 되도록 파일 전체를 담은 통합 diff다. */
export type FileDiff = { text: string; binary: boolean; partial: boolean; eolChanged: boolean };
export type GitWorktreeInfo = {
  path: string;
  branch: string;
  isLocked: boolean;
};

export type MobilePermission = "view" | "input";
export type MobileDevice = {
  id: string; name: string; tokenHash: string;
  permission: MobilePermission; registeredMs: number; lastSeenMs: number;
};
export type MobileStatus = {
  serverRunning: boolean; ip: string | null;
  port: number; tlsOk: boolean; hostname: string | null;
};
export type QrInfo = { url: string; svg: string; expiresInSecs: number };
export type AccessEntry = {
  timestampMs: number; deviceName: string; action: string; target: string;
};

export type HookLivePayload =
  | { type: "working" }
  | { type: "waiting"; request: string }
  | { type: "done" };

export type HookContextPayload = {
  used: number;
  size: number;
  estimated: boolean;
};

export type SessionStatePayload = {
  id: string;
  run: number;
  live: HookLivePayload | null;
  context: HookContextPayload | null;
};

export interface AppSettings {
  notifyWaiting: boolean;
  notifyDone: boolean;
  notifyError: boolean;
  notifyConflict: boolean;
  notifyContext: boolean;
  notifyContextThreshold: number;
  /** 작업 중인데 출력이 없으면 PC 알림 */
  notifyStall: boolean;
  /** 멈춤으로 볼 출력 없음 시간(분). 0이면 감지 끔, 1~120 */
  stallMinutes: number;
  theme: string;
  language: string;
  density: string;
  terminalFont: string;
  terminalFontSize: number;
  terminalLineHeight: number;
  cursorShape: string;
  /** 줄 간격 기본값 정정을 이미 했는지(서버가 관리한다) */
  lineHeightMigrated: boolean;
  webgl: boolean;
  hideInactive: boolean;
  scrollbackLines: number;
  preventSleep: boolean;
  minimizeToTray: boolean;
  restoreSessions: boolean;
  usageRefreshSecs: number;
  /** 한도(100%)에 닿으면 다른 보관 계정으로 전환 예약(기본 꺼짐) */
  autoSwitchClaude?: boolean;
  autoSwitchCodex?: boolean;
  /** 자동 전환에서 잠시 뺀 계정: `<claude|codex>|<범위>|<계정 소문자>` */
  autoSwitchPaused?: string[];
  /** 워크플로·옵시디언 기능 사용(기본 켬). 끄면 홈 메뉴·새 세션 선택·사이드바 이름표만 숨긴다. */
  workflowEnabled?: boolean;
  /** 새 버전을 뒤에서 내려받고 다음에 켤 때 설치(기본 켬) */
  autoUpdate?: boolean;
  /** "지금 설치"를 눌러도 일하는 에이전트가 끝날 때까지 기다림(기본 켬) */
  deferUpdate?: boolean;
}

/** 자동 업데이트의 지금 상태(`src-tauri/src/update`). */
export type UpdateStatus =
  | { type: "unsupported" | "idle" | "checking" }
  | { type: "latest"; checkedAt: number }
  | { type: "available"; version: string }
  | { type: "downloading"; version: string; percent: number | null }
  | { type: "ready"; version: string; waiting: boolean; failed: boolean };
/** `updated`는 이번에 켜면서 바뀐 버전. */
export type UpdateInfo = { status: UpdateStatus; updated: string | null };

export const DEFAULT_SETTINGS: AppSettings = {
  notifyWaiting: true,
  notifyDone: true,
  notifyError: true,
  notifyConflict: true,
  notifyContext: true,
  notifyContextThreshold: 80,
  notifyStall: true,
  stallMinutes: 10,
  theme: "dark",
  language: "ko",
  density: "normal",
  terminalFont: "JetBrains Mono",
  terminalFontSize: 13,
  terminalLineHeight: 1.25,
  lineHeightMigrated: true,
  cursorShape: "block",
  webgl: true,
  hideInactive: true,
  scrollbackLines: 10000,
  preventSleep: true,
  minimizeToTray: true,
  restoreSessions: true,
  usageRefreshSecs: 30,
  workflowEnabled: true,
  autoUpdate: true,
  deferUpdate: true,
};

export const api = {
  appState: () => invoke<{ state: StoredState; warning: string | null }>("app_state"),
  shells: (includeWsl: boolean) => invoke<Shell[]>("shells_list", { includeWsl }),
  detect: (path: string) => invoke<{ kind: Kind; name: string }>("project_detect", { path }),
  addProject: (project: NewProject) => invoke<Created>("project_add", project),
  removeProject: (id: string) => invoke<StoredState>("project_remove", { id }),
  createSession: (session: NewSession) => invoke<Created>("session_create", session),
  /** `via`는 부른 화면(기록용: "edit" 세션 수정 창, "restart" 계정 바꿔 다시 시작). */
  sessionSetAccount: (id: string, account: string | null, via: "edit" | "restart") =>
    invoke<StoredState>("session_set_account", { id, account, via }),
  /** 에이전트를 바꾼다(도는 프로세스는 멈추고 대화 ID는 지운다). 두 번째 값은 실제로 바뀌었는지. */
  sessionSetAgent: (id: string, agent: Agent, customCommand: string) =>
    invoke<[StoredState, boolean]>("session_set_agent", { id, agent, customCommand }),
  deleteSession: (id: string) => invoke<StoredState>("session_delete", { id }),
  renameProject: (id: string, name: string) => invoke<StoredState>("project_rename", { id, name }),
  setProjectWorktree: (id: string, enabled: boolean) =>
    invoke<StoredState>("project_set_worktree", { id, enabled }),
  renameSession: (id: string, name: string) => invoke<StoredState>("session_rename", { id, name }),
  setGroups: (groups: SessionGroup[]) => invoke<StoredState>("groups_set", { groups }),
  start: (id: string) =>
    invoke<{ run: number; os_build: number }>("session_start", { id, cols: 80, rows: 24 }),
  kill: (id: string) => invoke("session_kill", { id }),
  setLayout: (tree: Node) => invoke<void>("layout_set", { tree }),
  saveLayout: (name: string, tree: Node) => invoke<StoredState>("layout_save", { name, tree }),
  deleteLayout: (id: string) => invoke<StoredState>("layout_delete", { id }),
  approve: (id: string, run: number, request: string, choice: 1 | 2 | 3) =>
    invoke<void>("session_approve", { id, run, request, choice }),
  /** 다음 지시 대기열에 넣는다(단축키의 /compact). */
  queueAdd: (id: string, text: string) => invoke<unknown>("queue_add", { id, text }),
  accountList: () =>
    invoke<AccountSummary[]>("account_list", {
      utcOffsetMinutes: -new Date().getTimezoneOffset(),
    }),
  accountRefresh: () => invoke<void>("account_refresh"),
  claudeSwitchList: () => invoke<ClaudeSwitchInfo[]>("claude_switch_list"),
  claudeSwitchRegister: (scope: string) => invoke<string>("claude_switch_register", { scope }),
  claudeSwitchRequest: (scope: string, email: string, now?: boolean) =>
    invoke<void>("claude_switch_request", { scope, email, now }),
  claudeSwitchCancel: (scope: string) => invoke<void>("claude_switch_cancel", { scope }),
  codexSwitchList: () => invoke<CodexSwitchInfo[]>("codex_switch_list"),
  codexSwitchRegister: (scope: string) => invoke<string>("codex_switch_register", { scope }),
  codexSwitchRequest: (scope: string, email: string, now?: boolean) =>
    invoke<void>("codex_switch_request", { scope, email, now }),
  codexSwitchCancel: (scope: string) => invoke<void>("codex_switch_cancel", { scope }),
  skillStatus: () => invoke<SkillInfo[]>("skill_status"),
  skillInstall: (scope: string, overwrite?: boolean) => invoke<void>("skill_install", { scope, overwrite }),
  skillUninstall: (scope: string) => invoke<void>("skill_uninstall", { scope }),
  skillPromptPending: () => invoke<boolean>("skill_prompt_pending"),
  skillPromptDone: () => invoke<void>("skill_prompt_done"),
  getChanges: (projectPath: string) =>
    invoke<ChangeSummary>("get_changes", { projectPath }),
  /** `git`·`svn`이 있는지와 설치 방법. */
  vcsTool: (tool: VcsTool) => invoke<VcsToolInfo>("vcs_tool_info", { tool }),
  /** 정해 둔 설치 명령을 새 창에서 돌린다. 사용자가 확인한 뒤에만 부른다. */
  vcsToolInstall: (tool: VcsTool) => invoke<void>("vcs_tool_install", { tool }),
  /** 바뀌지 않은 것까지 모든 파일(이름은 `/`로 잇는다). */
  listProjectFiles: (projectPath: string, isGit: boolean) =>
    invoke<{ files: string[]; truncated: boolean }>("list_project_files", { projectPath, isGit }),
  setProjectHidden: (id: string, rules: string[]) => invoke<StoredState>("project_set_hidden", { id, rules }),
  getDiff: (projectPath: string, filePath: string, isGit: boolean) =>
    invoke<FileDiff>("get_diff", { projectPath, filePath, isGit }),
  svnCommit: (projectPath: string, files: string[], message: string) =>
    invoke<string>("svn_commit_cmd", { projectPath, files, message }),
  /** `folders`는 안까지 모두 되돌린다. */
  svnRevert: (projectPath: string, files: string[], folders: string[]) =>
    invoke<string>("svn_revert_cmd", { projectPath, files, folders }),
  svnUpdate: (projectPath: string) =>
    invoke<string>("svn_update_cmd", { projectPath }),
  gitCommit: (projectPath: string, files: string[], message: string) =>
    invoke<string>("git_commit_cmd", { projectPath, files, message }),
  gitWorktreeList: (projectPath: string) =>
    invoke<GitWorktreeInfo[]>("git_worktree_list_cmd", { projectPath }),
  gitWorktreeAdd: (projectPath: string, branch: string, worktreePath: string) =>
    invoke<string>("git_worktree_add_cmd", { projectPath, branch, worktreePath }),
  gitWorktreeRemove: (projectPath: string, worktreePath: string) =>
    invoke<string>("git_worktree_remove_cmd", { projectPath, worktreePath }),
  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) => invoke<void>("save_settings", { settings }),
  preventSleep: (enable: boolean) => invoke<void>("prevent_sleep", { enable }),
  updateLastRunning: (ids: string[]) => invoke<void>("update_last_running", { ids }),
  getLastRunning: () => invoke<string[]>("get_last_running"),
  mobileStart: () => invoke<MobileStatus>("mobile_start"),
  mobileStatus: () => invoke<MobileStatus>("mobile_status"),
  mobileQrInfo: () => invoke<QrInfo>("mobile_qr_info"),
  mobileApprovePairing: (pairId: string) => invoke<void>("mobile_approve_pairing", { pairId }),
  mobileRejectPairing: (pairId: string) => invoke<void>("mobile_reject_pairing", { pairId }),
  mobileRevokeDevice: (deviceId: string) => invoke<void>("mobile_revoke_device", { deviceId }),
  mobileSetPermission: (deviceId: string, permission: MobilePermission) =>
    invoke<void>("mobile_set_permission", { deviceId, permission }),
  mobileGetDevices: () => invoke<MobileDevice[]>("mobile_get_devices"),
  mobileAccessLog: () => invoke<AccessEntry[]>("mobile_access_log"),
  workflowList: () => invoke<Workflow[]>("workflow_list"),
  /** 없으면 추가·있으면 교체. 검증에 실패하면 이유 문자열로 거절된다. */
  workflowSave: (workflow: Workflow) => invoke<Workflow[]>("workflow_save", { workflow }),
  workflowDelete: (id: string) => invoke<Workflow[]>("workflow_delete", { id }),
  /** 이 PC(실행 환경 기준)에 설치된 모델·스킬·계정 목록. */
  agentOptions: (env: WfEnv) => invoke<unknown>("agent_options", { env }).then(normalizeAgentOptions),
  runList: () => invoke<WorkflowRun[]>("run_list"),
  runStart: (key: string, workflowId: string, projectId: string, sessions: string[], lessonsOn: boolean, owners?: Record<string, string>) =>
    invoke<WorkflowRun>("run_start", { key, workflowId, projectId, sessions, lessonsOn, ...(owners ? { owners } : {}) }),
  runRemove: (key: string) => invoke<void>("run_remove", { key }),
  /** 사용자 확인 단계(번호는 1부터)를 완료로 기록한다. `round`는 화면이 본 회차(달라졌으면 거절). */
  runConfirm: (key: string, no: number, round: number) => invoke<string>("run_confirm", { key, no, round }),
  /** 회차 한도로 멈춘 진행을 푼다. `more`면 한 번 더 반복하고 `no`에 이어서 보낼 단계가 온다. */
  runRelease: (key: string, round: number, more: boolean) => invoke<{ message: string; no: number | null; round: number }>("run_release", { key, round, more }),
  /** 세션이 쉬는 중일 때만 짧은 지시를 보낸다. 승인 대기·작업 중이면 이유 문자열로 거절된다. */
  wfSend: (key: string, no: number, round: number) => invoke<void>("wf_send", { key, no, round }),
  runBrief: (key: string) => invoke<string>("run_brief", { key }),
  vaultGet: () => invoke<VaultInfo>("vault_get"),
  vaultSetRoot: (path: string) => invoke<{ root: string }>("vault_set_root", { path }),
  vaultList: (dir: string) => invoke<VaultEntry[]>("vault_list", { dir }),
  vaultRead: (rel: string) => invoke<VaultNote>("vault_read", { rel }),
  /** 이미 있는 노트만 덮어쓴다. `root`는 편집을 시작한 보관함(바뀌었으면 거절). `expectedHash`는 읽을 때 받은 hash. 새 hash를 돌려준다. */
  vaultWriteNote: (root: string, rel: string, text: string, expectedHash: string) =>
    invoke<string>("vault_write_note", { root, rel, text, expectedHash }),
  vaultResolveLink: (fromRel: string, link: string) =>
    invoke<string | null>("vault_resolve_link", { fromRel, link }),
  lessonsList: (project: string) => invoke<Lesson[]>("lessons_list", { project }),
  /** `expectedHash`: 목록에서 본 내용의 hash. 그사이 노트가 바뀌었으면 거절된다. */
  lessonApprove: (id: string, expectedHash: string) => invoke<void>("lesson_approve", { id, expectedHash }),
  lessonRevoke: (id: string) => invoke<void>("lesson_revoke", { id }),
  updateState: () => invoke<UpdateInfo>("update_state"),
  /** 새 버전을 찾는다. `download`면 찾은 것을 내려받아 둔다. */
  updateCheck: (download: boolean) => invoke<void>("update_check", { download }),
  updateInstall: () => invoke<void>("update_install"),
  updateCancel: () => invoke<void>("update_cancel"),
};
