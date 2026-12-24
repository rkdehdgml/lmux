import { listen } from "@tauri-apps/api/event";
import { type CSSProperties, useCallback, useEffect, useRef, useState } from "react";
import {
  api,
  type AccountSummary,
  type ClaudeSwitchInfo,
  type Project,
  type SessionGroup,
  type SessionRecord,
  type SessionStatePayload,
  type Shell,
  type StoredState,
  type WorkflowRun,
} from "./api";
import { LiveAccountsPanel, usagesFor } from "./AccountsPanel";
import ClaudeSwitch from "./ClaudeSwitch";
import CodexSwitch from "./CodexSwitch";
import ChangesPanel from "./ChangesPanel";
import SettingsPanel, { SETTINGS_TABS, type Tab as SettingsTab } from "./SettingsPanel";
import { Dialog } from "./Dialog";
import SkillPrompt from "./SkillPrompt";
import { CloseIcon } from "./icons";
import { type AppShortcut, appShortcut, focusOf, nextIn, PAGE_BLOCKED, shortcutCovered } from "./keys";
import { LayoutBar, LayoutDialog } from "./LayoutBar";
import { describeDrop, dropOnto, groupOf, runMembers, type Hit } from "./groups";
import {
  closePane,
  type Dir,
  drop,
  dropRoom,
  equalize,
  forSessions,
  leaves,
  roomFor,
  type Node,
  paneSize,
  pick,
  preset,
  prune,
  resize,
  show,
  single,
  split,
  transpose,
  type View,
} from "./layout";
import { type RunState, recordExit, sessionStatus, type SessionHookState } from "./model";
import { NewProject } from "./NewProject";
import { AccountRestart } from "./AccountRestart";
import { EditSession } from "./EditSession";
import { NewSession } from "./NewSession";
import { HomeView } from "./HomeView";
import { PaneGrid } from "./PaneGrid";
import QuickSwitch, { sidebarOrder } from "./QuickSwitch";
import { goTo, type Page, press, type Screen, screenOf, type ScreenState } from "./screen";
import { SideHead, type Space, SpaceTabs, WorkMenu } from "./SideTop";
import { SessionPanel } from "./SessionPanel";
import { Sidebar, shellName } from "./Sidebar";
import { attentionItems, type SessionStalled } from "./AttentionList";
import { NeedList } from "./NeedList";
import { josa } from "./josa";
import type { QuickCommand } from "./quickItems";
import { ChatMain } from "./chat/ChatMain";
import { ChatSidebar } from "./chat/ChatSidebar";
import { NewRoom } from "./chat/RoomDialogs";
import { startFlow } from "./chat/startFlow";
import { useChat } from "./chat/useChat";
import { loadSideWidth, SidebarGrip } from "./SidebarGrip";
import { StatusBar } from "./StatusBar";
import { TopActions } from "./TopActions";
import { shellForEnv, workflowTurns } from "./workflow";
import { coalesced, latestOnly } from "./serial";
import { applyTheme } from "./theme";
import { setTerminalPrefs } from "./terminalPrefs";
import { useMinimized } from "./useMinimized";
import { StartUpdate } from "./StartUpdate";
import { useUpdate } from "./useUpdate";
import { WindowButtons } from "./WindowButtons";
import { useSessionDrag } from "./useSessionDrag";

type Exit = { id: string; run: number; code: number };
type Modal =
  | { type: "project" }
  | { type: "session"; projectId?: string; inPane?: boolean }
  | { type: "delete-session"; session: SessionRecord }
  | { type: "remove-project"; project: Project }
  | { type: "layouts" }
  | { type: "account-restart"; session: SessionRecord }
  | { type: "edit-session"; session: SessionRecord }
  | { type: "accounts" }
  | { type: "settings"; tab?: SettingsTab }
  | { type: "quick" }
  | { type: "need" }
  | { type: "room" };

/** 패널 전체가 차지한 크기(px). */
const gridSize = () => document.querySelector("[data-pane-grid]")?.getBoundingClientRect();
/** 초점 패널을 나눠도 두 쪽이 쓸 만한 크기인지. 패널 수는 이것으로만 막는다(D153). */
function canSplit(view: View, dir: Dir): boolean {
  const all = gridSize();
  if (!all) return true;
  const size = paneSize(view.tree, view.focus, all.width, all.height);
  return roomFor(dir, size.w, size.h);
}
const TOO_SMALL = "패널이 너무 작아 더 나눌 수 없어요";

const EMPTY: View = { tree: { type: "pane", session: null }, focus: 0 };
const saveTree = latestOnly(api.setLayout);

export default function App() {
  const [state, setRawState] = useState<StoredState>();
  // 묶기·묶음 삭제는 늦게 끝나므로 "지금" 상태를 ref로 다시 읽는다(옛 상태로 덮어쓰거나 이미 바뀐 묶음을 지우지 않기 위해).
  const stateRef = useRef(state);
  // 모든 상태 갱신은 여기를 거친다. 늦게 도착한 옛 응답(개정 번호가 더 작은 것)은 새 상태를 덮어쓰지 못한다.
  // 채택된 상태를 돌려준다(옛 응답이면 이미 있는 더 새 상태).
  const setState = (next: StoredState): StoredState => {
    const now = stateRef.current;
    if (now && (next.rev ?? 0) < (now.rev ?? 0)) return now;
    stateRef.current = next;
    setRawState(next);
    return next;
  };
  // WSL 확인이 끝나기 전에는 나머지 셸만 담고 `complete`가 false다.
  const [{ shells, complete }, setShells] = useState<{ shells: Shell[]; complete: boolean }>({
    shells: [],
    complete: false,
  });
  const [runs, setRuns] = useState<Record<string, RunState>>({});
  const [hooks, setHooks] = useState<Record<string, SessionHookState>>({});
  const [view, setView] = useState<View>(EMPTY);
  const viewRef = useRef(view); // 늦게 끝나는 저장 안에서 지금 화면을 읽는다
  viewRef.current = view;
  const [maximized, setMaximized] = useState(false);
  const [focusTick, setFocusTick] = useState(0);
  // 저장 파일에 있는 배치. 읽은 직후에는 다시 저장하지 않는다.
  const savedTree = useRef<Node>(EMPTY.tree);
  const [modal, setModal] = useState<Modal>();
  const [notice, setNotice] = useState<string>();
  const [noteDirty, setNoteDirty] = useState(false); // 옵시디언에 저장하지 않은 글이 있으면 터미널로 가도 숨겨 두고 지우지 않는다
  const [place, setPlace] = useState<ScreenState>({ at: "term" }); // 홈·워크플로·옵시디언은 터미널 위를 덮는다(터미널은 그대로 떠 있다)
  const [wfEnabled, setWfEnabled] = useState(true); // 설정 workflowEnabled. 끄면 숨기기만 한다.
  const [wfRuns, setWfRuns] = useState<WorkflowRun[]>([]);
  const runsSeq = useRef(0);
  // 늦게 온 옛 응답은 버린다. 홈이 닫혀 있으면 시작·상태 변경 때만 읽는다(사이드바 이름표용).
  const reloadRuns = useCallback(() => {
    const mine = ++runsSeq.current;
    api.runList().then((l) => mine === runsSeq.current && Array.isArray(l) && setWfRuns(l), () => {});
  }, []);
  const [homeFocus, setHomeFocus] = useState<{ key: string; tick: number }>(); // "확인 필요"에서 고른 Run
  /** 워크플로·옵시디언 메뉴를 보일지. 꺼도 저장하지 않은 노트가 있으면 저장하거나 버릴 때까지 남긴다. */
  const menus = wfEnabled || noteDirty;
  const screen = screenOf(place, menus);
  /** 채팅은 "작업"의 화면을 그대로 둔 채 그 위를 덮는다. 돌아오면 보던 화면이 그대로 있다. */
  const [space, setSpaceRaw] = useState<Space>("work");
  /** 변경 사항 페이지로 보고 있는 프로젝트. 보던 화면 위를 덮고, 다른 화면으로 옮기면 닫힌다. */
  const [changesId, setChangesId] = useState<string>();
  /** 한 번이라도 연 프로젝트. 페이지를 숨긴 채 남겨 쓰던 메시지와 고른 파일을 지킨다. */
  const [changesSeen, setChangesSeen] = useState<string[]>([]);
  const changesOpen = state?.projects.find((p) => p.id === changesId);
  const changesOpenRef = useRef(false);
  changesOpenRef.current = !!changesOpen;
  const showChanges = useCallback((id: string | undefined) => {
    setChangesId(id);
    if (id) setChangesSeen((seen) => (seen.includes(id) ? seen : [...seen, id]));
  }, []);
  const setSpace = useCallback((to: Space) => {
    setChangesId(undefined);
    setSpaceRaw(to);
  }, []);
  const inChat = space === "chat";
  const spaceRef = useRef(space);
  useEffect(() => {
    spaceRef.current = space;
  }, [space]);
  const pageOpen = inChat || screen !== "term" || !!changesOpen;
  const chatHook = useChat(inChat && !changesOpen, setNotice);
  const chatGo = chatHook.go;
  const goChat = useCallback<typeof chatGo>((...to) => {
    setChangesId(undefined);
    return chatGo(...to);
  }, [chatGo]);
  const chat = { ...chatHook, go: goChat };
  const goScreen = useCallback((to: Screen) => {
    setHomeFocus(undefined);
    setSpace("work");
    setPlace(goTo(to, noteDirty));
  }, [noteDirty, setSpace]);
  const [sidebarHidden, setSidebarHidden] = useState(() => {
    try {
      return localStorage.getItem("lmux.sidebarHidden") === "1";
    } catch {
      return false;
    }
  }); // Ctrl+B
  useEffect(() => {
    try {
      localStorage.setItem("lmux.sidebarHidden", sidebarHidden ? "1" : "0");
    } catch {
      // 저장 못 해도 이번 실행에서는 그대로 쓴다
    }
  }, [sidebarHidden]);
  // 접기·펴기 단추는 두 곳 중 한 곳에만 보인다. 접거나 펴서 초점이 있던 것이 사라지면 보이는 단추로 옮긴다.
  const foldedBefore = useRef(sidebarHidden);
  const hadFocus = useRef(false);
  const foldSidebar = (hidden: boolean | ((now: boolean) => boolean)) => {
    hadFocus.current = document.activeElement !== document.body;
    setSidebarHidden(hidden);
  };
  useEffect(() => {
    if (foldedBefore.current === sidebarHidden) return;
    foldedBefore.current = sidebarHidden;
    const now = document.activeElement;
    if (!hadFocus.current) return;
    if (now instanceof HTMLElement && now !== document.body && now.offsetParent) return;
    [...document.querySelectorAll<HTMLElement>(".side-toggle")].find((b) => b.offsetParent)?.focus();
  }, [sidebarHidden]);
  const [sideWidth, setSideWidth] = useState(loadSideWidth);
  /** 단축키와 통합 찾기가 함께 쓰는 실행 함수(최신 화면 상태로 매번 바뀐다). */
  const execRef = useRef<(shortcut: AppShortcut) => void>(() => {});
  const [switchInfos, setSwitchInfos] = useState<ClaudeSwitchInfo[]>([]);
  useEffect(() => {
    // 응답이 뒤바뀌어 도착해도 가장 나중에 요청한 것만 반영한다.
    let latest = 0;
    const load = () => {
      const mine = ++latest;
      void api.claudeSwitchList().then((list) => mine === latest && setSwitchInfos(list), () => {});
    };
    load();
    const off = listen<void>("claude-switch-changed", load);
    return () => void off.then((f) => f());
  }, []);
  const [busy, setBusy] = useState<Record<string, boolean>>({});
  const starting = useRef(new Set<string>());
  const restoredRef = useRef(false);
  const minimized = useMinimized();
  const update = useUpdate();
  useEffect(() => {
    const off = listen<string>("update-failed", ({ payload }) => setNotice((now) => [now, payload].filter(Boolean).join(" · ")));
    return () => void off.then((f) => f());
  }, []);
  const [usages, setUsages] = useState<AccountSummary[]>([]);
  const [tickAt, setTickAt] = useState(() => Date.now());
  // 한도 이벤트가 잦아도 조회는 한 번에 하나씩, 도는 동안의 요청은 하나로 합친다(응답 순서가 뒤바뀌지 않는다).
  const loadUsages = useRef(coalesced((stale) => api.accountList().then((list) => stale() || setUsages(list)))).current;
  const [conflicts, setConflicts] = useState<Map<string, string[]>>(new Map());
  // 멈춤(작업 중인데 출력 없음)으로 표시된 세션 → 그 실행 번호(`session-stalled`).
  const [stalls, setStalls] = useState<Record<string, number>>({});
  const [mobileActive, setMobileActive] = useState(false);
  const [pairRequest, setPairRequest] = useState<{ pairId: string; deviceName: string; code6: string } | null>(null);

  const patch = useCallback((id: string, change: (run: RunState) => RunState) => {
    setRuns((all) => ({ ...all, [id]: change(all[id] ?? {}) }));
  }, []);
  const onExited = useCallback(
    (id: string, run: number, code: number) => patch(id, (r) => recordExit(r, run, code)),
    [patch],
  );

  const start = useCallback(
    async (id: string) => {
      if (starting.current.has(id)) return;
      starting.current.add(id);
      setBusy((b) => ({ ...b, [id]: true }));
      try {
        const { run, os_build } = await api.start(id);
        patch(id, (r) => ({ exit: r.exit, started: { run, osBuild: os_build } }));
        // 시작하면서 백엔드가 tmux pane을 기록하므로 머리글의 tmux 표시를 위해 다시 읽는다.
        api.appState().then(({ state }) => setState(state), () => {});
        // 새 실행이 시작될 때 이전 훅 상태를 지운다.
        setHooks((all) => {
          const { [id]: _, ...rest } = all;
          return rest;
        });
      } catch (error) {
        patch(id, () => ({ error: String(error) }));
      } finally {
        starting.current.delete(id);
        setBusy((b) => ({ ...b, [id]: false }));
      }
    },
    [patch],
  );

  const restart = async (id: string) => {
    if (starting.current.has(id)) return;
    // 끝내는 동안 목록에서 골라도 이전 실행에 다시 붙지 않게 막는다.
    starting.current.add(id);
    setBusy((b) => ({ ...b, [id]: true }));
    patch(id, () => ({}));
    try {
      await api.kill(id);
    } catch (error) {
      setBusy((b) => ({ ...b, [id]: false }));
      throw error;
    } finally {
      starting.current.delete(id);
    }
    await start(id);
  };

  useEffect(() => {
    const unlistenHook = listen<SessionStatePayload>("session-state", ({ payload }) => {
      setHooks((all) => ({
        ...all,
        [payload.id]: {
          run: payload.run,
          live: payload.live ?? undefined,
          context: payload.context ?? undefined,
        },
      }));
    });
    const unlisten = listen<Exit>("session-exit", ({ payload }) =>
      onExited(payload.id, payload.run, payload.code),
    );
    // 종료 이벤트를 놓치지 않도록 구독한 뒤에 목록을 읽는다.
    unlisten
      .then(api.appState)
      .then(({ state: loaded, warning }) => {
        const state = setState(loaded); // 더 새 상태가 이미 반영됐다면 그쪽을 기준으로 화면을 구성한다
        const ids = state.sessions.map((s) => s.id);
        const tree = prune(state.layout ?? EMPTY.tree, ids);
        savedTree.current = tree;
        setView({ tree, focus: 0 });
        if (warning) setNotice(warning);
      })
      .catch((error) => setNotice(String(error)));
    const failed = (error: unknown) => setNotice(String(error));
    // 화면 밖에서 세션이 생기면(에이전트 제어의 spawn) 사이드바만 새로 읽는다.
    const unlistenState = listen<void>("state-changed", () => {
      api.appState().then(({ state }) => setState(state), failed);
      reloadRuns();
    });
    // 홈이 닫혀 있어도 사이드바 진행 이름표가 따라가도록 항상 구독한다.
    const unlistenRuns = listen<void>("lmux-runs", reloadRuns);
    reloadRuns();
    // 예약한 계정 전환이 끝나거나 실패하면 결과를 알린다.
    // 앞선 안내(다시 로그인 등)를 지우지 않게 덧붙인다.
    const unlistenSwitch = listen<string>("claude-switch-done", ({ payload }) =>
      setNotice((now) => [now, payload].filter(Boolean).join(" · ")),
    );
    // 개별 계정 세션의 공유 폴더(스킬 등)를 링크하지 못했을 때 이유를 알린다(세션은 열린다).
    const unlistenProfile = listen<{ id: string; warnings: string[] }>("session-profile-warning", ({ payload }) =>
      // 다시 로그인하라는 안내 등이 앞선 안내에 가려지지 않게 덧붙인다.
      setNotice((now) => [now, `개별 계정 세션: ${payload.warnings.join(" · ")}`].filter(Boolean).join(" · ")),
    );
    // 백엔드가 시작한 세션도 실행 중으로 보이게 실행 번호를 받는다.
    const unlistenSpawned = listen<{ id: string; run: number; os_build: number }>(
      "session-spawned",
      ({ payload }) =>
        patch(payload.id, (r) => ({
          exit: r.exit,
          started: { run: payload.run, osBuild: payload.os_build },
        })),
    );
    api.shells(false).then(
      (shells) => setShells((now) => (now.complete ? now : { shells, complete: false })),
      failed,
    );
    api.shells(true).then((shells) => setShells({ shells, complete: true }), failed);
    return () => {
      void unlistenHook.then((off) => off());
      void unlisten.then((off) => off());
      void unlistenState.then((off) => off());
      void unlistenRuns.then((off) => off());
      void unlistenSpawned.then((off) => off());
      void unlistenSwitch.then((off) => off());
      void unlistenProfile.then((off) => off());
    };
  }, [onExited, patch, reloadRuns]);

  useEffect(() => {
    api
      .getSettings()
      .then((s) => {
        applyTheme(s.theme);
        setTerminalPrefs(s);
        setWfEnabled(s.workflowEnabled !== false);
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    loadUsages();
    const unlisten = listen<void>("usage-tick", () => {
      setTickAt(Date.now());
      loadUsages();
    });
    // Claude가 새 한도를 알려 주면 바로 갱신한다.
    const unlistenRates = listen<void>("rate-limits", () => {
      loadUsages();
    });
    // 계정 전환·등록 직후 사용량 카드의 계정 이름도 바로 갱신한다.
    const unlistenSwitch = ["claude-switch-changed", "claude-switch-done"].map((ev) =>
      listen<void>(ev, () => loadUsages()),
    );
    return () => {
      void unlisten.then((f) => f());
      void unlistenRates.then((f) => f());
      unlistenSwitch.forEach((p) => void p.then((f) => f()));
    };
  }, []);

  useEffect(() => {
    const unlisten = listen<{ sessionId: string; files: string[] }>("conflict-detected", ({ payload }) => {
      setConflicts((prev) => {
        const next = new Map(prev);
        next.set(payload.sessionId, payload.files);
        return next;
      });
    });
    return () => { void unlisten.then((f) => f()); };
  }, []);

  useEffect(() => {
    const unlisten = listen<SessionStalled>("session-stalled", ({ payload }) =>
      setStalls((all) => {
        const { [payload.id]: shown, ...rest } = all;
        if (payload.stalled) return shown === payload.run ? all : { ...rest, [payload.id]: payload.run }; // 10초마다 다시 오는 같은 값은 그대로
        return shown === payload.run ? rest : all; // 다른 실행의 해제는 무시한다
      }),
    );
    return () => { void unlisten.then((f) => f()); };
  }, []);

  useEffect(() => {
    api.mobileStatus().then((s) => setMobileActive(s.serverRunning)).catch(() => {});
    const unlisten = listen<{ pairId: string; deviceName: string; code6: string }>(
      "mobile-pair-request",
      ({ payload }) => {
        setPairRequest(payload);
      },
    );
    return () => { void unlisten.then((f) => f()); };
  }, []);

  // 앱 재시작 시 마지막으로 실행 중이던 세션 복원 (pull 방식으로 경쟁 조건 방지)
  useEffect(() => {
    if (!state || restoredRef.current) return;
    restoredRef.current = true;
    api.getLastRunning().then((ids) => {
      for (const id of ids) void start(id);
    }).catch(() => {});
  }, [state, start]);

  // 실행 중인 세션 목록을 백엔드에 동기화해 다음 시작 시 복원에 쓴다 (2 초 디바운스로 과도한 disk 쓰기 방지)
  useEffect(() => {
    const running = Object.entries(runs)
      .filter(([, r]) => r.started && !r.exit)
      .map(([id]) => id);
    const timer = setTimeout(() => {
      void api.updateLastRunning(running).catch(() => {});
    }, 2000);
    return () => clearTimeout(timer);
  }, [runs]);

  useEffect(() => {
    if (view.tree === savedTree.current) return;
    savedTree.current = view.tree;
    // 이미 떠 있는 안내(예: 부분 삭제 안내)를 배치 저장 오류가 덮지 않는다.
    saveTree(view.tree).catch((error) => setNotice((now) => now ?? `화면 배치를 저장하지 못했어요: ${error}`));
  }, [view.tree]);

  // 저장이 끝난 뒤(비동기)에도 최신 실행 상태를 보게 한다. 이미 켠 세션을 다시 시작하지 않기 위해서다.
  const runsRef = useRef(runs);
  runsRef.current = runs;
  // 끌어놓기 저장은 한 번에 하나씩, 앞의 저장 결과를 기준으로 다시 계산한다.
  const dropQueue = useRef<Promise<void>>(Promise.resolve());
  const groupSeq = useRef(0);
  const newGroupId = () => `g${Date.now().toString(36)}${(groupSeq.current++).toString(36)}`;
  /** 묶음을 연다: 묶인 개수만큼 순서대로 나누고, 아직 안 켠 세션은 시작한다. */
  const openGroup = (group: SessionGroup, focusId?: string) => {
    const next = forSessions(group.members);
    goScreen("term");
    setMaximized(false);
    setView({ tree: next.tree, focus: Math.max(0, group.members.indexOf(focusId ?? group.members[0])) });
    setFocusTick((n) => n + 1);
    for (const id of group.members) if (sessionStatus(runsRef.current[id]) === "idle") void start(id);
  };
  const focusPane = useCallback((index: number) => {
    setView((v) => (v.focus === index ? v : { ...v, focus: index }));
  }, []);
  /** 패널을 없앤다(`✕`·Ctrl+W 공통). 세션은 숨김으로 계속 돈다. 크게 보던 중이면 남은 패널이 보이게 되돌린다. */
  const removePane = useCallback((index?: number) => {
    setMaximized(false);
    setView((v) => closePane(v, index));
    setFocusTick((n) => n + 1);
  }, []);
  const { drag, begin } = useSessionDrag(
    view.tree,
    (session, target) => {
      const edge = target.zone === "center" ? undefined : target.zone;
      const dir = edge && (edge === "left" || edge === "right" ? "row" : "col");
      const all = gridSize();
      const crowded = dir && all && !dropRoom(view.tree, session, target.pane, dir, all.width, all.height);
      if (crowded) setNotice(TOO_SMALL);
      const next = crowded ? null : drop(view, session, target.pane, target.zone);
      if (next) {
        setMaximized(false);
        setView(next);
        if (sessionStatus(runs[session]) === "idle") void start(session);
      }
      setFocusTick((n) => n + 1);
    },
    // 끌기를 시작하며 옮겨 간 초점을 터미널로 되돌린다.
    () => setFocusTick((n) => n + 1),
    // 사이드바의 세션·묶음 위에 놓으면 묶는다.
    (session, hit) => groupDrop(session, hit),
  );
  /** 세션을 묶음 자리(`hit`)에 넣고 저장한다. 사이드바 끌어놓기와 새 세션 창이 함께 쓴다.
   *  새 세션 창(`fromNew`)이면 바뀔 것이 없어도(그사이 대상이 사라짐) 묶지 못했다고 알리고, 초점은 새 세션에 둔다. */
  function groupDrop(session: string, hit: Hit, fromNew = false) {
    const failPrefix = fromNew ? "세션은 만들었지만 묶지 못했어요: " : "";
      dropQueue.current = dropQueue.current.then(async () => {
        const now = stateRef.current;
        if (!now) return;
        const out = dropOnto(now.groups ?? [], now.sessions, session, hit, newGroupId);
        if (!out) return fromNew ? setNotice(`${failPrefix}묶을 세션이나 묶음이 없어졌어요`) : setFocusTick((n) => n + 1);
        if ("error" in out) return setNotice(failPrefix + out.error);
        const before = groupOf(now.groups ?? [], session);
        // 그 묶음이 지금 화면에 펼쳐져 있었는지(저장하는 동안 화면이 바뀌어도 저장 전 모습으로 판단한다).
        const showing = () => {
          const shown = leaves(viewRef.current.tree).filter((s): s is string => s !== null);
          return !!before && before.members.length === shown.length && before.members.every((m) => shown.includes(m));
        };
        const wasShown = showing();
        try {
          const next = setState(await api.setGroups(out.groups));
          const made = out.focus && next.groups?.find((g) => g.id === out.focus!.group);
          if (made) openGroup(made, fromNew ? session : out.focus!.session);
          else if (before && wasShown && showing()) { // 저장하는 동안 다른 화면으로 옮겼다면 건드리지 않는다
            // 묶음에서 빠졌으면 펼쳐진 분할도 줄어든다(남은 멤버가 둘 이상이면 그 묶음, 하나면 단일 화면).
            const left = next.groups?.find((g) => g.id === before.id);
            if (left) openGroup(left);
            else openSingle(before.members.filter((m) => m !== session)[0]);
          }
        } catch (error) {
          setNotice(failPrefix + String(error));
        }
      });
  }

  // 승인 단추·Alt+1~3 공통. 답한 요청은 다음 훅을 기다리지 않고 화면에서도 바로 대기를 푼다.
  const approve = useCallback((id: string, run: number, request: string, choice: 1 | 2 | 3) => {
    api
      .approve(id, run, request, choice)
      .then(() =>
        setHooks((all) => {
          const h = all[id];
          if (h?.run !== run || h.live?.type !== "waiting" || h.live.request !== request) return all;
          return { ...all, [id]: { ...h, live: undefined } };
        }),
      )
      .catch((error) => setNotice(String(error)));
  }, []);

  /** 변경 사항을 볼 프로젝트: 초점 패널의 세션 → 화면에 보이는 세션 → 첫 프로젝트. 메뉴의 설명 글에 이름을 적어 둔다. */
  const shownIds = leaves(view.tree);
  const projectOf = (id: string | null | undefined) => {
    const session = state?.sessions.find((s) => s.id === id);
    return state?.projects.find((p) => p.id === session?.projectId);
  };
  const changesProject = projectOf(shownIds[view.focus]) ?? shownIds.map(projectOf).find(Boolean) ?? state?.projects[0];
  const closeChanges = useCallback(() => {
    setChangesId(undefined);
    // 터미널로 돌아오면 바로 칠 수 있게 하고, 다른 화면이면 초점이 사라지지 않게 연 단추에 둔다.
    if (inChat || screen !== "term") document.querySelector<HTMLElement>("[data-changes-anchor]")?.focus();
    else setFocusTick((n) => n + 1);
  }, [inChat, screen]);
  /** 한 번 더 누르면 보던 화면으로 돌아간다. */
  const openChanges = useCallback(() => {
    if (changesOpen) closeChanges();
    else showChanges(changesProject?.id);
  }, [changesOpen, changesProject, closeChanges, showChanges]);

  // 터미널보다 먼저 받아, 앱 단축키는 셸에 보내지 않는다. 판정은 설정 화면의 표와 같은 `appShortcut`이다.
  useEffect(() => {
    if (!state) return; // 저장한 배치를 읽기 전에는 바꾸지 않는다
    const focusedId = leaves(view.tree)[view.focus] ?? undefined;
    // 실행 중인 세션의 지금 실행 훅 상태만 본다(이전 실행·끝난 세션의 승인 대기는 무효).
    const liveOf = (id: string | undefined) =>
      id && hooks[id] && sessionStatus(runs[id]) === "running" && hooks[id].run === runs[id]?.started?.run
        ? hooks[id].live
        : undefined;
    const count = leaves(view.tree).length;
    const exec = (shortcut: AppShortcut) => {
      const session = state.sessions.find((s) => s.id === focusedId);
      const order = () => sidebarOrder(state).map((s) => s.id);
      const reveal = (id: string | undefined) => {
        if (!id) return;
        goScreen("term");
        setView((v) => show(v, id));
        setFocusTick((n) => n + 1);
        if (sessionStatus(runs[id]) === "idle") void start(id);
      };
      switch (shortcut.type) {
        case "settings":
          return setModal({ type: "settings" });
        case "changes":
          return openChanges();
        case "newSession": {
          const project = state.projects.find((p) => p.id === session?.projectId) ?? state.projects[0];
          return setModal(project ? { type: "session", projectId: project.id } : { type: "project" });
        }
        case "quickSwitch":
          return setModal({ type: "quick" });
        case "sidebar":
          return foldSidebar((h) => !h);
        case "closePane":
          return removePane();
        case "cycle":
          return reveal(nextIn(order(), focusedId, shortcut.step));
        case "nextWaiting": {
          const waiting = order().filter((id) => liveOf(id)?.type === "waiting");
          if (!waiting.length) return setNotice("승인을 기다리는 세션이 없어요");
          return reveal(nextIn(waiting, focusedId, 1));
        }
        case "equalize":
          setView((v) => ({ ...v, tree: equalize(v.tree) }));
          return setFocusTick((n) => n + 1);
        case "approve": {
          // 승인 단추(onApprove)와 같은 호출.
          const live = liveOf(focusedId);
          const run = runs[focusedId!]?.started?.run;
          if (live?.type !== "waiting" || !run) return;
          approve(focusedId!, run, live.request, shortcut.choice);
          return;
        }
        case "compact": {
          if (!session) return;
          // 다음 지시 대기열로 넣는다. 쉬는 중 확인·세션별 잠금·승인 질문 시 Enter 거절을 그 경로가 맡는다.
          api
            .queueAdd(session.id, "/compact")
            .then(() => setNotice("/compact를 다음 지시로 넣었어요(쉬는 중이 되면 보내요)"))
            .catch((error) => setNotice(String(error)));
          return;
        }
      }
      if (shortcut.type === "leave" && document.activeElement?.closest(".pane")) {
        // 레이아웃 단추로 나간다. 거기서 Tab으로 경계선·사이드바에 갈 수 있다.
        // 직접 나눈 배치에는 눌린 프리셋이 없으므로 첫 단추로 간다.
        (
          document.querySelector<HTMLElement>('.layout-bar [aria-pressed="true"]') ??
          document.querySelector<HTMLElement>(".layout-bar button")
        )?.focus();
        return;
      }
      if (shortcut.type === "leave") {
        // 밖에서 다시 누르면 초점 패널로 돌아온다.
      } else if (shortcut.type === "maximize") {
        if (count > 1) setMaximized((m) => !m);
      } else if (shortcut.type === "swap") {
        const mine = leaves(view.tree)[view.focus];
        if (!mine || shortcut.index === view.focus) return;
        const next = drop(view, mine, shortcut.index, "center");
        if (next) setView(next);
      } else if (shortcut.type === "focus") {
        focusPane(shortcut.index);
      } else {
        if (!canSplit(view, shortcut.dir)) return setNotice(TOO_SMALL);
        goScreen("term"); // 덮은 화면에서 ＋를 누르면 나뉜 화면이 보이게 한다
        setMaximized(false);
        setView(split(view, shortcut.dir));
      }
      setFocusTick((n) => n + 1);
    };
    execRef.current = exec;
    const onKey = (e: KeyboardEvent) => {
      // 터미널과 겹치는 키(표의 terminalFirst)는 터미널에 포커스가 있으면 터미널로 보낸다.
      const shortcut = appShortcut(e, focusOf(document.activeElement));
      if (!shortcut) return;
      if (shortcutCovered(shortcut.type, pageOpen)) {
        // 덮인 터미널에 초점이 남아 있어도 승인 키가 그대로 흘러가지 않게 한다.
        if (shortcut.type === "approve") {
          e.preventDefault();
          e.stopPropagation();
        }
        return;
      }
      // Lmux가 답할 수 있는 승인 대기(요청 식별자가 있음)가 아니면 Alt+1~3은 터미널로 보낸다.
      if (shortcut.type === "approve") {
        const live = liveOf(focusedId);
        if (live?.type !== "waiting" || !live.request) return;
      }
      // Claude 세션이 아니면 Ctrl+Shift+K도 터미널로 보낸다.
      if (shortcut.type === "compact" && state.sessions.find((s) => s.id === focusedId)?.agent !== "claude") return;
      // 없는 패널 번호는 셸이 쓰도록 터미널로 보낸다.
      if ((shortcut.type === "focus" || shortcut.type === "swap") && shortcut.index >= count) return;
      e.preventDefault();
      e.stopPropagation();
      if (e.repeat) return;
      exec(shortcut);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [state, view, focusPane, removePane, goScreen, openChanges, hooks, runs, start, approve, pageOpen]);

  if (!state) {
    return (
      <div className="app">
        {/* 상태를 읽지 못해도 창을 옮기고 닫을 수 있어야 한다 */}
        <div className="titlebar" data-tauri-drag-region>
          <div className="topbar" data-tauri-drag-region />
          <WindowButtons onError={setNotice} />
        </div>
        <div className="empty muted">{notice ?? "불러오는 중"}</div>
      </div>
    );
  }

  const open = (id: string) => {
    goScreen("term");
    setView((v) => show(v, id));
    setFocusTick((n) => n + 1);
    if (sessionStatus(runs[id]) === "idle") void start(id);
  };
  /** 묶이지 않은 세션: 칸 하나로 보여 준다. */
  const openSingle = (id: string) => openWith(id, () => single(id));
  /** 사이드바에서 고른 세션: 빈 칸을 만들어 두었으면 거기에, 아니면 칸 하나로 보여 준다. */
  const openPicked = (id: string) => openWith(id, (v) => pick(v, id));
  const openWith = (id: string, next: (v: View) => View) => {
    goScreen("term");
    setMaximized(false);
    setView(next);
    setFocusTick((n) => n + 1);
    if (sessionStatus(runsRef.current[id]) === "idle") void start(id); // 저장이 끝난 뒤에도 불리므로 최신 실행 상태를 본다
  };
  /** 묶음 이름 바꾸기. 끌어놓기 저장과 같은 줄에 서서, 그 사이에 바뀐 멤버를 옛 값으로 덮어쓰지 않는다. */
  const renameGroup = (group: SessionGroup, name: string) => {
    dropQueue.current = dropQueue.current.then(async () => {
      const now = stateRef.current;
      if (!now?.groups?.some((g) => g.id === group.id)) return;
      try {
        setState(await api.setGroups(now.groups.map((g) => (g.id === group.id ? { ...g, name } : g))));
      } catch (error) {
        setNotice(String(error));
      }
    });
  };
  const deleteGroup = (group: SessionGroup) => {
    // 끌어놓기 저장과 같은 줄에 세운다(저장 응답이 오기 전의 옛 멤버를 지우지 않게). 그 뒤 백엔드에서 지금 묶음을
    // 다시 읽어, 확인창을 연 뒤 바뀐 멤버·이미 없어진 묶음을 정확히 따른다.
    dropQueue.current = dropQueue.current.then(async () => {
      const gone: string[] = [];
      let next: StoredState | undefined;
      try {
        const fresh = setState((await api.appState()).state);
        const current = fresh.groups?.find((g) => g.id === group.id);
        if (!current) return;
        for (const id of current.members) {
          next = setState(await api.deleteSession(id));
          gone.push(id);
        }
      } catch (error) {
        const left = gone.length ? " (이미 지운 세션은 목록에서 빠졌어요. 남은 세션은 따로 지울 수 있어요)" : "";
        setNotice(`${String(error)}${left}`);
      } finally {
        // 중간에 실패해도 이미 지운 것은 화면에서 뺀다.
        if (gone.length && next) forget(gone, next);
      }
    });
  };
  // 사이드바 위에서 끄는 중이면 놓을 자리와 결과 문구를 보여 준다.
  const side = drag?.side;
  const sideOutcome = side && drag ? dropOnto(state.groups ?? [], state.sessions, drag.session, side, () => "preview") : null;
  const mark = side && sideOutcome ? { hit: side, bad: "error" in sideOutcome } : undefined;
  const dropNote =
    side && drag && sideOutcome
      ? { text: describeDrop(state.groups ?? [], state.sessions, drag.session, side) ?? "", bad: "error" in sideOutcome }
      : undefined;
  // 지금 세션이 있는 곳(Windows·WSL)의 계정만 헤더에 보인다.
  const shownUsages = usagesFor(usages, state.sessions);
  const visible = leaves(view.tree).filter((s) => s !== null);
  const selected = leaves(view.tree)[view.focus] ?? undefined;
  // 두 칸일 때는 사이드바에 어느 쪽에 보이는지 적는다.
  const places: Record<string, string> = {};
  if (view.tree.type === "split" && leaves(view.tree).length === 2) {
    const sides = view.tree.dir === "row" ? ["왼쪽", "오른쪽"] : ["위", "아래"];
    leaves(view.tree).forEach((id, i) => {
      if (id) places[id] = sides[i];
    });
  }
  const arrange = (next: (v: View) => View) => {
    goScreen("term"); // 덮은 화면에서 배치 단추를 누르면 바뀐 화면이 보이게 한다
    setMaximized(false);
    setView(next);
    setFocusTick((n) => n + 1);
  };
  const pressMenu = (to: Page) => {
    setHomeFocus(undefined);
    setChangesId(undefined);
    // 변경 사항에 덮인 화면의 메뉴는 끄는 것이 아니라 다시 보이는 것이다.
    setPlace((p) => press({ ...p, at: changesOpen ? "term" : screen }, to, noteDirty));
    setFocusTick((n) => n + 1); // 터미널로 돌아오면 바로 칠 수 있게 한다
  };
  /** 방향키로 옮길 때는 초점을 탭에 둔다. */
  const goSpace = (to: Space, byKey = false) => {
    setSpace(to);
    if (to === "work" && !byKey) setFocusTick((n) => n + 1);
  };
  const close = () => {
    setModal(undefined);
    setFocusTick((n) => n + 1);
  };
  const forget = (ids: string[], next: StoredState) => {
    const adopted = setState(next); // 다음 끌어놓기가 삭제 전 상태를 읽지 않게 바로 반영한다(옛 응답이면 더 새 상태)
    setRuns((all) => Object.fromEntries(Object.entries(all).filter(([id]) => !ids.includes(id))));
    setHooks((all) => Object.fromEntries(Object.entries(all).filter(([id]) => !ids.includes(id))));
    setStalls((all) => Object.fromEntries(Object.entries(all).filter(([id]) => !ids.includes(id))));
    const left = adopted.sessions.map((s) => s.id);
    setView((v) => ({ ...v, tree: prune(v.tree, left) }));
  };
  const pane = (id: string | null, focused: boolean, index: number) => {
    const session = state.sessions.find((s) => s.id === id);
    const project = state.projects.find((p) => p.id === session?.projectId);
    if (!session || !project) {
      const none = state.projects.length === 0;
      return (
        <div className="empty">
          <p className="muted">
            {none ? "작업할 폴더를 추가해 주세요" : "세션을 고르거나 새로 열어 주세요"}
          </p>
          <button
            className="btn primary"
            onClick={() => setModal(none ? { type: "project" } : { type: "session", inPane: true })}
          >
            {none ? "프로젝트 추가" : "새 세션"}
          </button>
          {shownIds.length > 1 && (
            <button className="btn ghost icon-btn pane-x" aria-label="패널 닫기" title="패널 닫기" onClick={() => removePane(index)}>
              <CloseIcon />
            </button>
          )}
        </div>
      );
    }
    const conflictFiles = conflicts.get(session.id) ?? [];
    return (
      <SessionPanel
        project={project}
        session={session}
        shell={shellName(shells, session.shell)}
        run={runs[session.id]}
        hook={hooks[session.id]}
        hidden={minimized}
        busy={busy[session.id] ?? false}
        focused={focused}
        onDragStart={begin(session.id)}
        onStart={() => void start(session.id)}
        onExited={onExited}
        onRestart={() => restart(session.id).catch((error) => setNotice(String(error)))}
        onDelete={() => setModal({ type: "delete-session", session })}
        onClosePane={() => removePane(index)}
        onApprove={(choice) => {
          const h = hooks[session.id];
          const run = runs[session.id]?.started?.run;
          if (!h || !run || h.live?.type !== "waiting" || !h.live.request) return;
          approve(session.id, run, h.live.request, choice);
        }}
        conflictFiles={conflictFiles}
        onOpenChanges={() => showChanges(project.id)}
      />
    );
  };

  const noticeBanner = notice && (
    <div className="banner" role="alert">
      <span className="grow">{notice}</span>
      <button className="btn ghost" onClick={() => setNotice(undefined)}>
        닫기
      </button>
    </div>
  );

  const attention = attentionItems(state.sessions, runs, hooks, stalls);
  const turns = wfEnabled ? workflowTurns(wfRuns) : [];
  const needN = attention.length + turns.length + chat.asks.length;
  const openWaiting = (s: SessionRecord) => {
    close();
    // 이미 화면에 있으면 나눈 배치를 그대로 두고 그 칸으로만 간다.
    const at = leaves(view.tree).indexOf(s.id);
    if (at >= 0) {
      goScreen("term");
      return focusPane(at);
    }
    const group = state.groups?.find((g) => g.members.includes(s.id));
    if (group) openGroup(group, s.id);
    else openSingle(s.id);
  };
  const openRun = (run: WorkflowRun) => {
    close();
    goScreen("home");
    setHomeFocus((f) => ({ key: run.key, tick: (f?.tick ?? 0) + 1 }));
  };
  const openRoom = (id: string) => {
    close();
    setSpace("chat");
    goChat({ at: "room", id });
  };
  /** 전체를 덮는 창 뒤의 화면은 누르거나 Tab으로 갈 수 없게 한다. */
  const covered = modal?.type === "settings" || modal?.type === "accounts";
  const quickCommands = (): QuickCommand[] => {
    const app = (shortcut: AppShortcut, label: string, keys?: string): QuickCommand[] =>
      pageOpen && PAGE_BLOCKED.includes(shortcut.type)
        ? []
        : [{ id: `${shortcut.type}:${label}`, section: "명령", label, keys, run: () => execRef.current(shortcut) }];
    const cmd = (id: string, section: QuickCommand["section"], label: string, run: () => void): QuickCommand => ({ id, section, label, run });
    return [
      ...state.projects.map((p) => cmd(`project:${p.id}`, "프로젝트", `${p.name}에 새 세션`, () => setModal({ type: "session", projectId: p.id }))),
      cmd("project:add", "프로젝트", "프로젝트 추가", () => setModal({ type: "project" })),
      cmd("home", "명령", "홈 열기", () => goScreen("home")),
      ...(menus ? [cmd("wf", "명령", "워크플로 열기", () => goScreen("wf")), cmd("ob", "명령", "옵시디언 열기", () => goScreen("ob"))] : []),
      ...app({ type: "newSession" }, "새 세션", "Ctrl+N"),
      ...app({ type: "nextWaiting" }, "승인 기다리는 세션으로 가기", "Ctrl+J"),
      ...app({ type: "split", dir: "row" }, "오른쪽으로 분할", "Ctrl+\\"),
      ...app({ type: "split", dir: "col" }, "아래로 분할", "Ctrl+Shift+\\"),
      ...app({ type: "maximize" }, "지금 패널 크게 보기 · 되돌리기", "Ctrl+Shift+Enter"),
      ...app({ type: "equalize" }, "패널 크기 똑같이 맞추기", "Ctrl+Shift+="),
      ...app({ type: "closePane" }, "패널 닫기(세션은 계속 실행)", "Ctrl+W"),
      ...app({ type: "changes" }, "변경 사항 보기", "Ctrl+Shift+G"),
      ...app({ type: "sidebar" }, "사이드바 접기 · 펴기", "Ctrl+B"),
      ...chat.rooms.map((r) => cmd(`room:${r.id}`, "대화방", r.name, () => openRoom(r.id))),
      ...(chat.bots.length ? [cmd("room:new", "대화방", "새 대화방", () => { setSpace("chat"); setModal({ type: "room" }); })] : []),
      ...chat.bots.map((b) => cmd(`bot:${b.id}`, "봇", `${b.name} 설정`, () => { setSpace("chat"); goChat({ at: "bot", id: b.id }); })),
      cmd("bot:new", "봇", "새 봇", () => { setSpace("chat"); goChat({ at: "bot" }); }),
      cmd("accounts", "명령", "계정 사용량 · 전환", () => setModal({ type: "accounts" })),
      cmd("layouts", "명령", "저장된 화면 관리", () => setModal({ type: "layouts" })),
      ...state.savedLayouts.map((l) =>
        cmd(`layout:${l.id}`, "명령", `화면 불러오기: ${l.name}`, () =>
          arrange(() => ({ tree: prune(l.tree, state.sessions.map((s) => s.id)), focus: 0 })),
        ),
      ),
      ...SETTINGS_TABS.map((t) => cmd(`settings:${t.id}`, "설정", `설정 · ${t.label}`, () => setModal({ type: "settings", tab: t.id }))),
    ];
  };

  return (
    <div className="app">
      <div className={`frame${sidebarHidden ? " no-sidebar" : ""}`} style={{ "--side-w": `${sideWidth}px` } as CSSProperties}>
      <div className="side-col">
        {/* 끌기 영역은 누른 요소 자신에만 적용된다. 안쪽이 inert인 동안은 바깥 틀이 받는다. */}
        <div className="side-top" data-tauri-drag-region>
          <div className="side-top-in" inert={covered} data-tauri-drag-region>
            <SideHead open onHome={() => goScreen("home")} onToggle={() => foldSidebar(true)} />
          </div>
        </div>
        <div className="side-body" inert={covered}>
        <SpaceTabs space={space} unread={chat.unread} onSpace={goSpace} />
        {inChat && (
          <ChatSidebar
            chat={chat}
            waiting={attention.filter((a) => a.kind === "waiting")}
            turns={turns}
            onOpenSession={openWaiting}
            onOpenRun={openRun}
            onNewRoom={() => setModal({ type: "room" })}
            onFind={() => setModal({ type: "quick" })}
          />
        )}
        <div className="side-work" hidden={inChat}>
        <WorkMenu
          screen={changesOpen ? "term" : screen}
          menus={menus}
          onNewSession={() => execRef.current({ type: "newSession" })}
          onFind={() => setModal({ type: "quick" })}
          onScreen={pressMenu}
        />
        <Sidebar
          state={state}
          runs={runs}
          hooks={hooks}
          shells={shells}
          selected={selected}
          visible={visible}
          workflowRuns={wfEnabled ? wfRuns : []}
          seen={minimized || pageOpen ? [] : maximized ? (selected ? [selected] : []) : visible}
          onDragStart={begin}
          dragging={drag?.session}
          places={places}
          mark={mark}
          dropNote={dropNote}
          onSelect={(s) => openPicked(s.id)}
          onSelectGroup={openGroup}
          onDeleteGroup={deleteGroup}
          onRenameGroup={renameGroup}
          onAddProject={() => setModal({ type: "project" })}
          onNewSession={(projectId) => setModal({ type: "session", projectId })}
          onRemoveProject={(project) => setModal({ type: "remove-project", project })}
          onDeleteSession={(session) => setModal({ type: "delete-session", session })}
          accountInfos={switchInfos}
          onEditSession={(session) => setModal({ type: "edit-session", session })}
          onChangeAccount={(session) => setModal({ type: "account-restart", session })}
          onRenameProject={(project, name) =>
            api.renameProject(project.id, name).then(setState, (error) => setNotice(String(error)))
          }
          onRenameSession={(session, name) =>
            api.renameSession(session.id, name).then(setState, (error) => setNotice(String(error)))
          }
          onToggleWorktree={(project, enabled) =>
            api.setProjectWorktree(project.id, enabled).then(setState, (error) => setNotice(String(error)))
          }
        />
        </div>
        </div>
      </div>
      <SidebarGrip width={sideWidth} onWidth={setSideWidth} />
      <div className="work-col">
      <div className="titlebar" data-tauri-drag-region>
      <header className="topbar" inert={covered} data-tauri-drag-region>
        {sidebarHidden && <SideHead open={false} onHome={() => goScreen("home")} onToggle={() => foldSidebar(false)} />}
        {!inChat && (
          <LayoutBar
            tree={view.tree}
            maximized={maximized}
            saved={state.savedLayouts.map((s) => ({
              ...s,
              tree: prune(
                s.tree,
                state.sessions.map((x) => x.id),
              ),
            }))}
            onPreset={(n) => arrange((v) => preset(v, n))}
            onTranspose={() => arrange((v) => ({ ...v, tree: transpose(v.tree) }))}
            onOpenSaved={() => setModal({ type: "layouts" })}
            canSplit={(dir) => canSplit(view, dir)}
            onSplit={(dir) => execRef.current({ type: "split", dir })}
            shortcuts={!pageOpen}
          />
        )}
        <div className="topbar-spacer" data-tauri-drag-region />
        <TopActions need={needN} changesOf={changesProject?.name} open={!!changesOpen} onNeed={() => setModal({ type: "need" })} onChanges={openChanges} />
      </header>
      <WindowButtons onError={setNotice} />
      </div>
      {modal?.type !== "accounts" && noticeBanner && <div inert={covered}>{noticeBanner}</div>}
        <main className={`main${pageOpen ? " page-open" : ""}`} inert={covered}>
          {(screen !== "term" || noteDirty) && (
            <HomeView
              screen={screen === "term" ? "ob" : screen}
              hidden={inChat || screen === "term" || !!changesOpen}
              leaving={place.leaving}
              onLeave={(discard) => setPlace((p) => ({ at: discard ? (p.leaving ?? p.at) : "ob" }))}
              focusRun={homeFocus}
              onDirtyChange={setNoteDirty}
              state={state}
              runs={runs}
              hooks={hooks}
              stalls={stalls}
              workflowRuns={wfRuns}
              workflowEnabled={wfEnabled}
              newEnv={complete && !shellForEnv("WSL", shells) ? "Windows" : "WSL"}
              onReload={reloadRuns}
              onOpenTerminal={(run) => {
                const id = run.key.slice(2);
                const group = run.key.startsWith("g:") ? state.groups?.find((g) => g.id === id) : undefined;
                if (group) openGroup({ ...group, members: runMembers(group, run.sessions, state.sessions) });
                else if (state.sessions.some((x) => x.id === id)) openSingle(id);
              }}
            />
          )}
          {(inChat || chat.dirty) && (
            <ChatMain
              chat={chat}
              hidden={!inChat || !!changesOpen}
              projects={state.projects}
              runs={wfRuns}
              flowEnabled={wfEnabled}
              onNewRoom={() => setModal({ type: "room" })}
              onStartFlow={async (order) => {
                const { state: next, sessionIds, groupId, unlinked } = await startFlow(order, chat.bots, shells);
                const adopted = setState(next);
                reloadRuns();
                if (unlinked) setNotice(unlinked);
                if (spaceRef.current !== "chat" || changesOpenRef.current) {
                  // 기다리는 동안 "작업"이나 변경 사항으로 옮겼으면 보던 화면을 바꾸지 않고 뒤에서 시작한다.
                  for (const id of sessionIds) void start(id);
                  if (!unlinked) setNotice((now) => [now, "대화방에서 부탁한 워크플로를 시작했어요"].filter(Boolean).join(" · "));
                  return;
                }
                const group = groupId ? adopted.groups?.find((g) => g.id === groupId) : undefined;
                if (group) openGroup(group);
                else openSingle(sessionIds[0]);
                setSpace("chat"); // 터미널은 뒤에서 돌고, 진행은 이 방에서 본다
              }}
            />
          )}
          {state.projects.filter((p) => changesSeen.includes(p.id)).map((p) => (
            <ChangesPanel
              key={p.id}
              project={p}
              hidden={p.id !== changesOpen?.id}
              sessions={state.sessions.filter((s) => s.projectId === p.id)}
              onClose={closeChanges}
              onHide={(rules) => api.setProjectHidden(p.id, rules).then((s) => { setState(s); })}
              onNotice={(text) => setNotice((now) => [now, text].filter(Boolean).join(" · "))}
            />
          ))}
          {/* 다른 화면이 덮고 있는 동안 뒤 터미널로 초점·입력이 가지 않게 한다 */}
          <div style={{ display: "contents" }} inert={pageOpen}>
          <PaneGrid
            view={view}
            maximized={maximized}
            focusTick={focusTick}
            drag={drag}
            onFocus={focusPane}
            onResize={(path, ratio) =>
              setView((v) => ({ ...v, tree: resize(v.tree, path, ratio) }))
            }
          >
            {pane}
          </PaneGrid>
          </div>
        </main>
      </div>
      </div>
      <StatusBar
        usages={shownUsages}
        mobileActive={mobileActive}
        inert={covered}
        onOpenAccounts={() => setModal({ type: "accounts" })}
        onPhone={() => setModal({ type: "settings", tab: "mobile" })}
        onSettings={() => setModal({ type: "settings" })}
        update={update.status.type === "ready" || update.status.type === "available" ? update.status.version : undefined}
        onUpdate={() => setModal({ type: "settings", tab: "about" })}
      />

      {drag && (
        <div className="drag-ghost" style={{ left: drag.x + 14, top: drag.y + 14 }} aria-hidden="true">
          {state.sessions.find((s) => s.id === drag.session)?.name}
        </div>
      )}
      {modal?.type === "project" && (
        <NewProject
          shells={shells}
          onClose={close}
          onAdded={({ id, state }) => {
            setState(state);
            setModal({ type: "session", projectId: id });
          }}
        />
      )}
      {modal?.type === "session" && state.projects.length > 0 && (
        <NewSession
          state={state}
          runs={runs}
          shells={shells}
          shellsComplete={complete}
          projectId={modal.projectId}
          onClose={close}
          onCreated={({ id, state }, hit) => {
            setState(state);
            close();
            // 분할 화면의 빈 칸에서 만들면 그 칸에, 그 밖에는 1칸 화면으로 연다. 묶음을 골랐으면 저장 뒤 그 묶음을 펼친다.
            if (modal.inPane) open(id);
            else openSingle(id);
            if (hit) groupDrop(id, hit, true);
          }}
          workflowEnabled={wfEnabled}
          onWorkflowStarted={({ state: next, sessionIds, groupId }) => {
            const adopted = setState(next);
            close();
            reloadRuns();
            const group = groupId ? adopted.groups?.find((g) => g.id === groupId) : undefined;
            if (group) openGroup(group);
            else openSingle(sessionIds[0]);
          }}
        />
      )}
      {modal?.type === "layouts" && (
        <LayoutDialog
          saved={state.savedLayouts}
          onClose={close}
          onSave={async (name) => {
            setState(await api.saveLayout(name, view.tree));
            close();
            setFocusTick((n) => n + 1);
          }}
          onLoad={(layout) => {
            close();
            const ids = state.sessions.map((s) => s.id);
            arrange(() => ({ tree: prune(layout.tree, ids), focus: 0 }));
          }}
          onDelete={async (id) => void setState(await api.deleteLayout(id))}
        />
      )}
      {modal?.type === "edit-session" && (
        <EditSession
          session={modal.session}
          infos={switchInfos}
          onSave={async (edit) => {
            const { session } = modal;
            if (edit.name.trim() !== session.name) setState(await api.renameSession(session.id, edit.name));
            let reopen = false;
            try {
              const [afterAgent, agentChanged] = await api.sessionSetAgent(session.id, edit.agent, edit.customCommand);
              setState(afterAgent);
              reopen = agentChanged;
              if (edit.agent === "claude" && (edit.account ?? "") !== (session.account?.toLowerCase() ?? "")) {
                try {
                  setState(await api.sessionSetAccount(session.id, edit.account, "edit"));
                  reopen = true;
                } catch (error) {
                  // 에이전트는 이미 바뀌고 옛 세션은 멈췄다: 창을 닫고 새 에이전트로 열되, 계정은 그대로임을 알린다.
                  if (!agentChanged) throw error;
                  setNotice(`에이전트는 바꿨지만 계정은 바꾸지 못해 지금 계정으로 열어요: ${error}`);
                }
              }
            } finally {
              // 계정이 거절돼도 에이전트는 이미 바뀌고 옛 프로세스는 멈췄으니 새 설정으로 다시 연다.
              if (reopen) restart(session.id).catch((error) => setNotice(String(error)));
            }
          }}
          onClose={close}
        />
      )}
      {modal?.type === "account-restart" && (
        <AccountRestart
          session={modal.session}
          infos={switchInfos}
          onSave={async (account) => void setState(await api.sessionSetAccount(modal.session.id, account, "restart"))}
          onRestart={() => restart(modal.session.id).catch((error) => setNotice(String(error)))}
          onClose={close}
        />
      )}
      {modal?.type === "delete-session" && (
        <Dialog
          title="세션 삭제"
          description={`"${modal.session.name}" 세션의 셸을 끝내고 목록에서 지워요. ${modal.session.worktreePath ? "작업 폴더(worktree)는 커밋하지 않은 변경이나 남은 파일이 없을 때만 함께 정리해요." : "폴더의 파일은 그대로예요."}`}
          submit="삭제"
          danger
          onClose={close}
          onSubmit={async () => {
            forget([modal.session.id], await api.deleteSession(modal.session.id));
            close();
          }}
        />
      )}
      {modal?.type === "accounts" && (
        <LiveAccountsPanel
          usages={shownUsages}
          tickAt={tickAt}
          onClose={close}
          // 백엔드가 계정 목록을 새로 만들고 카운트다운을 처음부터 다시 센 뒤 usage-tick을 보낸다.
          onRefresh={() => api.accountRefresh().catch(() => loadUsages())}
        >
          {/* 창이 본문의 안내를 가리므로 전환 결과·거절 사유는 여기에 보인다 */}
          {noticeBanner}
          <ClaudeSwitch onNotice={setNotice} />
          <CodexSwitch onNotice={setNotice} />
        </LiveAccountsPanel>
      )}
      {modal?.type === "quick" && (
        <QuickSwitch
          sessions={sidebarOrder(state)}
          projects={state.projects}
          onPick={(id) => {
            close();
            open(id);
          }}
          groups={state.groups ?? []}
          onOpenGroup={(g) => openGroup(g)}
          commands={quickCommands()}
          onClose={close}
        />
      )}
      {modal?.type === "room" && <NewRoom chat={chat} onClose={close} />}
      {modal?.type === "need" && (
        <NeedList
          items={attention}
          turns={turns}
          onOpenSession={openWaiting}
          onOpenRun={openRun}
          asks={chat.asks}
          onOpenRoom={openRoom}
          onClose={close}
        />
      )}
      <SkillPrompt onOpenSettings={() => setModal({ type: "settings", tab: "skills" })} />
      {modal?.type === "settings" && (
        <SettingsPanel
          onClose={close}
          shells={shells}
          initialTab={modal.tab}
          onSaved={(s) => setWfEnabled(s.workflowEnabled !== false)}
        />
      )}
      {modal?.type === "remove-project" && (
        <Dialog
          title="프로젝트 삭제"
          description={`"${modal.project.name}"${josa(modal.project.name, "과", "와")} 그 세션을 목록에서 지워요. 폴더의 파일은 건드리지 않아요.${state.sessions.some((s) => s.projectId === modal.project.id && s.worktreePath) ? " 세션의 작업 폴더(worktree)는 커밋하지 않은 변경이나 남은 파일이 없을 때만 정리해요." : ""}`}
          submit="삭제"
          danger
          onClose={close}
          onSubmit={async () => {
            const ids = state.sessions
              .filter((s) => s.projectId === modal.project.id)
              .map((s) => s.id);
            forget(ids, await api.removeProject(modal.project.id));
            close();
          }}
        />
      )}
      <StartUpdate update={update} hold={!!modal || !!pairRequest} onNotice={setNotice} />
      {pairRequest && (
        <Dialog
          title="새 기기 연결 요청"
          description={`"${pairRequest.deviceName}" 기기가 연결을 요청했어요. 아래 6자리 코드가 휴대폰 화면과 같은지 확인하세요.`}
          submit="승인"
          onClose={() => {
            api.mobileRejectPairing(pairRequest.pairId).catch(() => {});
            setPairRequest(null);
          }}
          onSubmit={async () => {
            await api.mobileApprovePairing(pairRequest.pairId);
            setPairRequest(null);
          }}
        >
          <div style={{ fontSize: 36, letterSpacing: "0.3em", fontWeight: 700, color: "var(--accent)", textAlign: "center", padding: "16px 0" }}>
            {pairRequest.code6}
          </div>
        </Dialog>
      )}
    </div>
  );
}
