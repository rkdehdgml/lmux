import { type CSSProperties, type PointerEvent, useRef, useState } from "react";
import type { Project, SessionRecord, Shell, StoredState } from "./api";
import { CloseIcon, FolderIcon, PencilIcon, PlusIcon, TrashIcon } from "./icons";
import { KindBadge } from "./KindBadge";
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
  /** 두 칸 배치에서 세션이 보이는 쪽. */
  places: Record<string, string>;
  /** 세션을 끌어 패널에 놓는다. */
  onDragStart: (session: string) => (event: PointerEvent) => void;
  onSelect: (session: SessionRecord) => void;
  onAddProject: () => void;
  onNewSession: (projectId?: string) => void;
  onRemoveProject: (project: Project) => void;
  onDeleteSession: (session: SessionRecord) => void;
  /** 이름만 바꾼다. 저장하지 못하면 거절된다. */
  onRenameProject: (project: Project, name: string) => void;
  onRenameSession: (session: SessionRecord, name: string) => void;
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

export function Sidebar(props: Props) {
  const { state, runs, hooks, shells, selected, visible } = props;
  // 이름을 고치고 있는 항목: "p:<프로젝트 id>" 또는 "s:<세션 id>"
  const [editing, setEditing] = useState<string>();
  return (
    <aside className="sidebar" aria-label="프로젝트와 세션">
      <div className="side-head">
        <span>프로젝트</span>
        <button className="btn ghost icon-btn" aria-label="프로젝트 추가" onClick={props.onAddProject}>
          <PlusIcon />
        </button>
      </div>
      <div className="side-list">
        {groupByProject(state).map(({ project, sessions }) => (
          <div className="project" key={project.id}>
            <div className="project-head" title={project.path}>
              <FolderIcon />
              {editing === `p:${project.id}` ? (
                <NameInput
                  name={project.name}
                  onSave={(name) => props.onRenameProject(project, name)}
                  onDone={() => setEditing(undefined)}
                />
              ) : (
                <span className="project-name">{project.name}</span>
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
            <div className="project-children">
            {sessions.map((session) => {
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
                  <div key={session.id} className="sess-wrap on">
                    <NameInput
                      name={session.name}
                      onSave={(name) => props.onRenameSession(session, name)}
                      onDone={() => setEditing(undefined)}
                    />
                  </div>
                );
              }
              return (
                <div
                  key={session.id}
                  className={`sess-wrap${shown ? " on" : ""}${props.dragging === session.id ? " dragged" : ""}`}
                >
                  <button
                    className="sess"
                    aria-current={session.id === selected ? "true" : undefined}
                    onClick={() => props.onSelect(session)}
                    onPointerDown={props.onDragStart(session.id)}
                  >
                    <span className={`dot ${dotClass}`} />
                    <span className="sess-text">
                      <span className="sess-name">{session.name}</span>
                      <span className="sess-sub muted">
                        {props.dragging === session.id ? (
                          "끌어서 패널에 놓기"
                        ) : (
                          <>
                            {subText}{session.worktreePath ? " · worktree" : ""} ·{" "}
                            {props.places[session.id] ??
                              (status === "running" && !shown ? "숨김" : shellName(shells, session.shell))}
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
                      setEditing(`s:${session.id}`);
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
                </div>
              );
            })}
            </div>
          </div>
        ))}
      </div>
      {state.sessions.some((s) => !visible.includes(s.id) && sessionStatus(runs[s.id]) === "running") && (
        <p className="side-note dim">숨긴 세션도 계속 돌아가요. 화면만 그리지 않아요.</p>
      )}
      <button
        className="btn primary wide"
        onClick={() => props.onNewSession()}
        disabled={state.projects.length === 0}
      >
        <PlusIcon />새 세션
      </button>
    </aside>
  );
}
