import { type CSSProperties, type PointerEvent, type ReactNode, useRef, useState } from "react";
import type { ClaudeSwitchInfo, Project, SessionGroup, SessionRecord, Shell, StoredState } from "./api";
import { Dialog } from "./Dialog";
import { FULL_MESSAGE, type Hit } from "./groups";
import { CloseIcon, FolderIcon, PencilIcon, PlusIcon, SwapIcon, TrashIcon } from "./icons";
import { KindBadge } from "./KindBadge";
import { accountChoices, chipText } from "./sessionAccounts";
import {
  contextColor,
  contextPercent,
  groupByProject,
  hookStatusText,
  type RunState,
  type SessionHookState,
  sessionStatus,
  statusText,
} from "./model";

type Props = {
  state: StoredState;
  runs: Record<string, RunState>;
  hooks: Record<string, SessionHookState>;
  shells: Shell[];
  /** 초점 패널의 세션. */
  selected?: string;
  /** 지금 패널에 보이는 세션. */
  visible: string[];
  /** 끌고 있는 세션. */
  dragging?: string;
  /** 끌고 있는 세션이 놓일 자리(사이드바 안). `bad`면 놓을 수 없는 자리다. */
  mark?: { hit: Hit; bad: boolean };
  /** 끄는 동안 놓으면 어떻게 되는지(또는 왜 안 되는지). */
  dropNote?: { text: string; bad: boolean };
  /** 두 칸 배치에서 세션이 보이는 쪽. */
  places: Record<string, string>;
  /** 세션을 끌어 패널에 놓는다. */
  onDragStart: (session: string) => (event: PointerEvent) => void;
  onSelect: (session: SessionRecord) => void;
  /** 묶음을 연다. `focus`가 있으면 그 멤버를 초점으로 한다. */
  onSelectGroup?: (group: SessionGroup, focus?: string) => void;
  /** 묶음의 세션을 모두 지운다(확인한 뒤). */
  onDeleteGroup?: (group: SessionGroup) => Promise<void> | void;
  onAddProject: () => void;
  onNewSession: (projectId?: string) => void;
  onRemoveProject: (project: Project) => void;
  onDeleteSession: (session: SessionRecord) => void;
  /** 이름만 바꾼다. 저장하지 못하면 거절된다. */
  onRenameProject: (project: Project, name: string) => void;
  onRenameGroup?: (group: SessionGroup, name: string) => void;
  onRenameSession: (session: SessionRecord, name: string) => void;
  /** 있으면 세션의 연필 단추가 이름 입력 대신 이 수정 창을 연다. */
  onEditSession?: (session: SessionRecord) => void;
  /** Claude 계정 목록(위치별). 없으면 "계정 바꿔 다시 시작" 항목을 보이지 않는다. */
  accountInfos?: ClaudeSwitchInfo[];
  onChangeAccount?: (session: SessionRecord) => void;
  /** Git 프로젝트의 worktree 방식을 켜고 끈다. */
  onToggleWorktree: (project: Project, enabled: boolean) => void;
};

/** 이름 입력칸. Enter·벗어남은 저장, Esc는 취소. 비었거나 그대로면 저장하지 않는다. */
function NameInput(props: { name: string; onSave: (name: string) => void; onDone: () => void }) {
  const [value, setValue] = useState(props.name);
  const finished = useRef(false);
  const finish = (save: boolean) => {
    if (finished.current) return;
    finished.current = true;
    const next = value.trim();
    if (save && next && next !== props.name) props.onSave(next);
    props.onDone();
  };
  return (
    <input
      className="name-input"
      aria-label={`${props.name} 이름`}
      value={value}
      maxLength={60}
      autoFocus
      onFocus={(e) => e.currentTarget.select()}
      onChange={(e) => setValue(e.target.value)}
      onKeyDown={(e) => {
        if (e.nativeEvent.isComposing) return; // 한글 조합을 확정하는 Enter는 저장이 아니다
        if (e.key === "Enter") finish(true);
        if (e.key === "Escape") finish(false);
      }}
      onBlur={() => finish(true)}
    />
  );
}

export function shellName(shells: Shell[], id: string) {
  return shells.find((s) => s.id === id)?.name ?? id;
}

const AGENT_LABEL: Record<SessionRecord["agent"], string> = { claude: "Claude", codex: "Codex", custom: "사용자 명령", none: "셸" };

/** 세션 이름 밑에 작게 보일 종류: 무엇이 돌고 있는지(Claude·Codex·셸)와 어떤 셸인지(PowerShell·WSL…). */
export function kindLabel(session: SessionRecord, shells: Shell[]): string {
  const tmux = session.tmuxPaneId ? " · tmux" : "";
  // 좁은 사이드바에서 잘리지 않게 "Windows PowerShell"은 "PowerShell"로 줄인다.
  return `${AGENT_LABEL[session.agent]} · ${shellName(shells, session.shell).replace(/^Windows /, "")}${tmux}`;
}

type Item = { group: SessionGroup; members: SessionRecord[] } | { session: SessionRecord };

/** 프로젝트의 세션 순서를 지키되, 묶음은 첫 멤버 자리에 카드 하나로 모은다. */
export function itemsOf(sessions: SessionRecord[], groups: SessionGroup[]): Item[] {
  const items: Item[] = [];
  const shown = new Set<string>();
  for (const session of sessions) {
    const group = groups.find((g) => g.members.includes(session.id));
    if (!group) {
      items.push({ session });
    } else if (!shown.has(group.id)) {
      shown.add(group.id);
      const members = group.members
        .map((id) => sessions.find((s) => s.id === id))
        .filter((s): s is SessionRecord => s !== undefined);
      items.push({ group, members });
    }
  }
  return items;
}

const COLLAPSED_KEY = "lmux.collapsedProjects";

function loadCollapsed(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

function saveCollapsed(ids: string[]) {
  try {
    localStorage.setItem(COLLAPSED_KEY, JSON.stringify(ids));
  } catch {
    // 저장 못 해도 이번 실행에서는 접힌 채로 동작한다
  }
}

export function Sidebar(props: Props) {
  const { state, runs, hooks, shells, selected, visible } = props;
  const groups = state.groups ?? [];
  // 이름을 고치고 있는 항목: "p:<프로젝트 id>" 또는 "s:<세션 id>"
  const [editing, setEditing] = useState<string>();
  const [confirming, setConfirming] = useState<SessionGroup>();
  const [collapsed, setCollapsed] = useState<string[]>(loadCollapsed);
  const toggleProject = (id: string) =>
    setCollapsed((cur) => {
      const next = cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id];
      saveCollapsed(next);
      return next;
    });

  const markClass = (kind: Hit["kind"], id: string, base: string) => {
    const hit = props.mark?.hit;
    if (!hit || hit.kind !== kind) return "";
    const here =
      hit.kind === "session" || hit.kind === "member"
        ? hit.id === id
        : hit.kind === "group"
          ? hit.group === id
          : hit.project === id;
    if (!here) return "";
    if (props.mark?.bad) return " drop-bad";
    if (kind === "member") return hit.kind === "member" && hit.after ? " drop-after" : " drop-before";
    return ` ${base}`;
  };

  // Claude 세션이고 고를 계정이 있거나 이미 개별 계정이면 보인다.
  const canChange = (s: SessionRecord) => {
    if (s.agent !== "claude" || !props.onChangeAccount) return false;
    return !!s.account || accountChoices(props.accountInfos ?? [], s.shell).options.length > 0;
  };

  // 묶음 카드는 화면 분할 모양대로 놓인다(2개: 좌우, 3개: 왼쪽 1·오른쪽 2, 4개: 2×2). 좌우로 나란한 칸은 앞·뒤를 x로 가른다.
  const renderRow = (session: SessionRecord, member?: { group: SessionGroup; index: number; count: number }): ReactNode => {
    const status = sessionStatus(runs[session.id]);
    const hook = hooks[session.id];
    const live = hook?.live;
    const ctx = hook?.context;
    const pct = ctx ? contextPercent(ctx) : undefined;
    const dotClass = live ? live.type : status;
    const shown = visible.includes(session.id);
    const subText = hookStatusText(live) ?? statusText(runs[session.id]);
    if (editing === `s:${session.id}`) {
      return (
        <div key={session.id} className={`sess-wrap${shown ? " on" : ""}`}>
          <NameInput
            name={session.name}
            onSave={(name) => props.onRenameSession(session, name)}
            onDone={() => setEditing(undefined)}
          />
        </div>
      );
    }
    const mark = member
      ? markClass("member", session.id, "")
      : markClass("session", session.id, "drop-merge");
    const axis = member && (member.count === 2 || (member.count === 3 && member.index === 0)) ? "x" : "y";
    const marks = member
      ? { "data-member": session.id, "data-group": member.group.id, "data-axis": axis }
      : { "data-sess": session.id };
    return (
      <div
        key={session.id}
        {...marks}
        className={`sess-wrap${member ? " in-group" : ""}${shown ? " on" : ""}${props.dragging === session.id ? " dragged" : ""}${mark}`}
      >
        <button
          className="sess"
          aria-current={session.id === selected ? "true" : undefined}
          onClick={() => (member && props.onSelectGroup ? props.onSelectGroup(member.group, session.id) : props.onSelect(session))}
          onPointerDown={props.onDragStart(session.id)}
        >
          {member && <span className="sess-no">{member.index + 1}</span>}
          <span className={`dot ${dotClass}`} />
          <span className="sess-text">
            <span className="sess-name">{session.name}</span>
            <span className="sess-kind">
              {kindLabel(session, shells)}
              {session.account && (
                <span className="acct-chip" title={session.account}>
                  {chipText(session.account)}
                </span>
              )}
            </span>
            <span className="sess-sub muted">
              {props.dragging === session.id ? (
                "끌어서 놓기"
              ) : (
                <>
                  {subText}{session.worktreePath ? " · worktree" : ""}
                  {(props.places[session.id] ?? (status === "running" && !shown ? "숨김" : "")) &&
                    ` · ${props.places[session.id] ?? "숨김"}`}
                </>
              )}
            </span>
            {ctx !== undefined && pct !== undefined && (
              <span className="sess-ctx">
                <span
                  className={`ctx-bar ctx-${contextColor(pct)}`}
                  style={{ "--pct": `${pct}%` } as CSSProperties}
                />
                <span className={`ctx-pct ctx-${contextColor(pct)}`}>
                  {pct}%{ctx.estimated && " 추정"}
                </span>
              </span>
            )}
          </span>
        </button>
        <button
          className="btn ghost icon-btn quiet sess-del"
          aria-label={`${session.name} 이름 바꾸기`}
          onClick={(e) => {
            e.stopPropagation();
            if (props.onEditSession) props.onEditSession(session);
            else setEditing(`s:${session.id}`);
          }}
        >
          <PencilIcon />
        </button>
        <button
          className="btn ghost icon-btn quiet sess-del"
          aria-label={`${session.name} 세션 삭제`}
          onClick={(e) => {
            e.stopPropagation();
            props.onDeleteSession(session);
          }}
        >
          <TrashIcon />
        </button>
        {canChange(session) && (
          <button
            className="btn ghost icon-btn quiet sess-del"
            aria-label={`${session.name} 계정 바꿔 다시 시작…`}
            title="계정 바꿔 다시 시작…"
            onClick={(e) => {
              e.stopPropagation();
              props.onChangeAccount?.(session);
            }}
          >
            <SwapIcon />
          </button>
        )}
      </div>
    );
  };

  return (
    <aside
      className={`sidebar${props.mark?.hit.kind === "free" && !props.mark.hit.project && !props.mark.bad ? " drop-out" : ""}`}
      aria-label="프로젝트와 세션"
    >
      <div className="side-head">
        <span>프로젝트</span>
        <button className="btn ghost icon-btn" aria-label="프로젝트 추가" onClick={props.onAddProject}>
          <PlusIcon />
        </button>
      </div>
      <div className="side-list">
        {groupByProject(state).map(({ project, sessions }) => {
          const folded = collapsed.includes(project.id);
          // 접힌 동안 가려진 세션 중 승인 대기가 있으면 그것을, 없으면 작업 중을 보여준다.
          const types = sessions.map((s) => hooks[s.id]?.live?.type);
          const foldedDot = types.includes("waiting") ? "waiting" : types.includes("working") ? "working" : undefined;
          return (
          <div className="project" key={project.id}>
            <div
              className={`project-head${markClass("free", project.id, "drop-free")}`}
              data-free={project.id}
              title={project.path}
            >
              {editing === `p:${project.id}` ? (
                <>
                  <FolderIcon />
                  <NameInput
                    name={project.name}
                    onSave={(name) => props.onRenameProject(project, name)}
                    onDone={() => setEditing(undefined)}
                  />
                </>
              ) : (
                <button
                  className="project-toggle"
                  aria-expanded={!folded}
                  aria-label={`${project.name} ${folded ? "펴기" : "접기"}`}
                  onClick={() => toggleProject(project.id)}
                >
                  <FolderIcon />
                  <span className="project-name">{project.name}</span>
                  {folded && foldedDot && (
                    <span className={`dot ${foldedDot}`} role="img" aria-label={foldedDot === "waiting" ? "승인 대기 세션 있음" : "작업 중 세션 있음"} />
                  )}
                </button>
              )}
              <button
                className="btn ghost icon-btn quiet"
                aria-label={`${project.name} 이름 바꾸기`}
                onClick={() => setEditing(`p:${project.id}`)}
              >
                <PencilIcon />
              </button>
              {project.kind === "git" && (
                <button
                  className={`btn ghost icon-btn quiet${project.worktree ? " on" : ""}`}
                  aria-label={`${project.name} worktree 방식 ${project.worktree ? "끄기" : "켜기"}`}
                  aria-pressed={project.worktree}
                  title={
                    project.worktree
                      ? "worktree 방식 켜짐: 새 세션마다 별도 작업 폴더를 만들어요"
                      : "worktree 방식 꺼짐: 눌러서 켜기"
                  }
                  onClick={() => props.onToggleWorktree(project, !project.worktree)}
                >
                  <span className="mono" style={{ fontSize: 10, fontWeight: 700 }}>WT</span>
                </button>
              )}
              <button
                className="btn ghost icon-btn quiet"
                aria-label={`${project.name} 새 세션`}
                onClick={() => props.onNewSession(project.id)}
              >
                <PlusIcon />
              </button>
              <button
                className="btn ghost icon-btn quiet"
                aria-label={`${project.name} 프로젝트 삭제`}
                onClick={() => props.onRemoveProject(project)}
              >
                <CloseIcon />
              </button>
              <KindBadge kind={project.kind} />
            </div>
            <div className="project-children" hidden={folded}>
              {itemsOf(sessions, groups).map((item) =>
                "group" in item ? (
                  <div
                    key={item.group.id}
                    className={`sess-group${item.members.some((m) => visible.includes(m.id)) ? " shown" : ""}${markClass("group", item.group.id, "drop-join")}`}
                    data-group={item.group.id}
                  >
                    <div className="sess-group-bar">
                      {editing === `g:${item.group.id}` ? (
                        <NameInput
                          name={item.group.name}
                          onSave={(name) => props.onRenameGroup?.(item.group, name)}
                          onDone={() => setEditing(undefined)}
                        />
                      ) : (
                        <button
                          className="sess-group-head"
                          aria-label={`${item.group.name} 열기`}
                          onClick={() => props.onSelectGroup?.(item.group)}
                        >
                          <span className="sess-group-name">{item.group.name}</span>
                          <span className="sess-group-count">{item.members.length}분할</span>
                        </button>
                      )}
                      <button
                        className="btn ghost icon-btn quiet sess-del"
                        aria-label={`${item.group.name} 묶음 이름 바꾸기`}
                        onClick={() => setEditing(`g:${item.group.id}`)}
                      >
                        <PencilIcon />
                      </button>
                      <button
                        className="btn ghost icon-btn quiet sess-del"
                        aria-label={`${item.group.name} 묶음 삭제`}
                        onClick={() => setConfirming(item.group)}
                      >
                        <TrashIcon />
                      </button>
                    </div>
                    <div className={`sess-members m${item.members.length}`}>
                      {item.members.map((session, index) =>
                        renderRow(session, { group: item.group, index, count: item.members.length }),
                      )}
                    </div>
                  </div>
                ) : (
                  renderRow(item.session)
                ),
              )}
            </div>
          </div>
          );
        })}
      </div>
      {state.sessions.some((s) => !visible.includes(s.id) && sessionStatus(runs[s.id]) === "running") && (
        <p className="side-note dim">숨긴 세션도 계속 돌아가요. 화면만 그리지 않아요.</p>
      )}
      {props.dropNote && (
        <p className={`drop-note${props.dropNote.bad ? " bad" : ""}`} role="status">
          {props.dropNote.text}
        </p>
      )}
      <p className="side-note dim">{FULL_MESSAGE}</p>
      <button
        className="btn primary wide"
        onClick={() => props.onNewSession()}
        disabled={state.projects.length === 0}
      >
        <PlusIcon />새 세션
      </button>
      {confirming && (
        <Dialog
          title={`${confirming.name} 삭제`}
          description="묶여져 있는 세션 모두 삭제됩니다."
          submit="삭제"
          danger
          onSubmit={async () => {
            await props.onDeleteGroup?.(confirming);
            setConfirming(undefined);
          }}
          onClose={() => setConfirming(undefined)}
        />
      )}
    </aside>
  );
}
