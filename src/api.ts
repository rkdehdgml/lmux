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
  account?: string;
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

export type FileStatus = "M" | "A" | "D" | "?" | "C" | "!";
export type ChangedFile = {
  relPath: string;
  status: FileStatus;
  sessionIds: string[];
  isConflict: boolean;
};
export type ChangeSummary = {
  kind: Kind;
  revision: string | null;
  branch: string | null;
  files: ChangedFile[];
  addCount: number;
  delCount: number;
};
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
}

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
};

export const api = {
  appState: () => invoke<{ state: StoredState; warning: string | null }>("app_state"),
  shells: (includeWsl: boolean) => invoke<Shell[]>("shells_list", { includeWsl }),
  detect: (path: string) => invoke<{ kind: Kind; name: string }>("project_detect", { path }),
  addProject: (project: NewProject) => invoke<Created>("project_add", project),
  removeProject: (id: string) => invoke<StoredState>("project_remove", { id }),
  createSession: (session: NewSession) => invoke<Created>("session_create", session),
  sessionSetAccount: (id: string, account: string | null) =>
    invoke<StoredState>("session_set_account", { id, account }),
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
  getDiff: (projectPath: string, filePath: string, isGit: boolean) =>
    invoke<string>("get_diff", { projectPath, filePath, isGit }),
  svnCommit: (projectPath: string, files: string[], message: string) =>
    invoke<string>("svn_commit_cmd", { projectPath, files, message }),
  svnRevert: (projectPath: string, files: string[]) =>
    invoke<string>("svn_revert_cmd", { projectPath, files }),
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
};
