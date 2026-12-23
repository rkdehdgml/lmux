import { type CSSProperties, type PointerEventHandler, useEffect, useRef, useState } from "react";
import { AGENTS, type Project, type SessionRecord } from "./api";
import ConflictBanner from "./ConflictBanner";
import NextQueue from "./NextQueue";
import { CloseIcon, TrashIcon } from "./icons";
import {
  contextColor,
  contextPercent,
  exitCode,
  formatContext,
  hookStatusText,
  type RunState,
  type SessionHookState,
  sessionStatus,
  statusText,
} from "./model";
import { TerminalView } from "./TerminalView";

type Props = {
  project: Project;
  session: SessionRecord;
  shell: string;
  run?: RunState;
  hook?: SessionHookState;
  /** 창이 최소화되면 터미널을 만들지 않는다. */
  hidden: boolean;
  busy: boolean;
  focused: boolean;
  /** 머리글을 끌어 다른 패널에 놓는다. */
  onDragStart: PointerEventHandler;
  onStart: () => void;
  onExited: (id: string, run: number, code: number) => void;
  onRestart: () => void;
  onDelete: () => void;
  /** 패널만 닫는다(세션은 계속 돈다). */
  onClosePane: () => void;
  onApprove: (choice: 1 | 2 | 3) => void;
  conflictFiles?: string[];
  onOpenChanges?: () => void;
};

/** WSL 세션의 tmux 표시. 실행 중이 아니면(아직 pane이 없다) 판단하지 않는다. */
export function tmuxBadge(session: SessionRecord, status: string): "tmux" | "tmux 없음" | null {
  if (!session.shell.startsWith("wsl:")) return null;
  if (session.tmuxPaneId) return "tmux";
  return status === "running" ? "tmux 없음" : null;
}

export function SessionPanel({ project, session, run, hook, ...props }: Props) {
  const status = sessionStatus(run);
  const live = hook?.live;
  const ctx = hook?.context;
  const pct = ctx ? contextPercent(ctx) : undefined;
  const color = pct !== undefined ? contextColor(pct) : undefined;
  const isWaiting = live?.type === "waiting";
  const tmux = tmuxBadge(session, status);
  // 다음 지시 대기열은 앱이 상태를 알아보는 Claude·Codex 세션에서만 쓴다.
  const queueable = session.agent === "claude" || session.agent === "codex";
  const [queueOpen, setQueueOpen] = useState(false);
  // 프로젝트·경로·셸은 이름을 누르면 뜨는 정보 카드로 옮겼다. 바깥을 누르거나 Esc로 닫는다.
  const [infoOpen, setInfoOpen] = useState(false);
  const head = useRef<HTMLElement>(null);
  useEffect(() => {
    if (!infoOpen) return;
    const down = (e: PointerEvent) => {
      if (!(e.target instanceof Element) || !head.current?.contains(e.target) || !e.target.closest(".ph-info, .name")) setInfoOpen(false);
    };
    const key = (e: KeyboardEvent) => {
      // 위에 뜬 창(찾기 등)이 있으면 그 창의 Esc다
      if (e.key !== "Escape" || e.isComposing || document.querySelector("dialog[open]")) return;
      e.preventDefault();
      e.stopPropagation(); // 에이전트를 중단시키는 Esc로 새지 않게 한다
      setInfoOpen(false);
    };
    window.addEventListener("pointerdown", down, true);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("pointerdown", down, true);
      window.removeEventListener("keydown", key, true);
    };
  }, [infoOpen]);
  const agent =
    session.agent === "custom"
      ? session.customCommand
      : AGENTS.find((a) => a.id === session.agent)?.name;
  return (
    <section
      ref={head}
      className={`panel${isWaiting ? " panel-waiting" : ""}`}
      aria-label={session.name}
    >
      <div className="ph" onPointerDown={props.onDragStart}>
        <div className="ph-text">
          <div className="ph-title">
            <span className={`dot ${live ? live.type : status}`} />
            <button
              type="button"
              className="name"
              aria-expanded={infoOpen}
              title={`${session.name}\n${project.name} · ${session.worktreePath ?? project.path}\n${props.shell} · ${agent}`}
              onClick={() => setInfoOpen((open) => !open)}
            >
              {session.name}
            </button>
            <span className={`state ${live ? live.type : status}`}>
              {hookStatusText(live) ?? statusText(run)}
            </span>
            {ctx !== undefined && pct !== undefined && (
              <span className="ctx-ring" title={`${formatContext(ctx)}${ctx.estimated ? " (추정)" : ""}`}>
                <svg viewBox="0 0 32 32" className="ctx-ring-svg">
                  <circle className="ctx-ring-bg" cx="16" cy="16" r="13" />
                  <circle
                    className={`ctx-ring-fill ctx-${color}`}
                    cx="16" cy="16" r="13"
                    style={{ "--pct": `${pct}` } as CSSProperties}
                  />
                </svg>
                <span className={`ctx-ring-num ctx-${color}`}>
                  {pct}%{ctx.estimated && <span className="ctx-est"> 추정</span>}
                </span>
              </span>
            )}
            {tmux === "tmux 없음" && (
              <span className="tmux-badge off" title="WSL에 tmux와 socat을 설치하면 재시작 후 화면이 이어져요">
                {tmux}
              </span>
            )}
          </div>
        </div>
        {(status === "failed" || exitCode(run) !== undefined) && (
          <button className="btn primary" onClick={props.onRestart} disabled={props.busy}>
            다시 시작
          </button>
        )}
        {queueable && (
          <button
            className={`btn ghost${queueOpen ? " pressed" : ""}`}
            aria-expanded={queueOpen}
            title="작업이 끝나면 차례로 보낼 지시"
            onPointerDown={(e) => e.stopPropagation()}
            onClick={() => setQueueOpen((open) => !open)}
          >
            다음 지시
          </button>
        )}
        <button className="btn ghost icon-btn" aria-label="세션 삭제" onClick={props.onDelete}>
          <TrashIcon />
        </button>
        <button className="btn ghost icon-btn pane-x" aria-label="패널 닫기" title="패널 닫기(세션은 계속 실행)" onClick={props.onClosePane}>
          <CloseIcon />
        </button>
      </div>
      {infoOpen && (
        <div className="ph-info" role="group" aria-label={`${session.name} 정보`}>
          <dl>
            <dt>프로젝트</dt>
            <dd>{project.name}</dd>
            <dt>경로</dt>
            <dd className="mono">{session.worktreePath ?? project.path}</dd>
            <dt>셸</dt>
            <dd>{props.shell}{tmux === "tmux" && " · tmux (Lmux를 닫아도 WSL에 남아 있어요)"}</dd>
            <dt>에이전트</dt>
            <dd>{agent}</dd>
            {session.account && (
              <>
                <dt>계정</dt>
                <dd>{session.account}</dd>
              </>
            )}
            {ctx !== undefined && (
              <>
                <dt>컨텍스트</dt>
                <dd>{formatContext(ctx)}{ctx.estimated && " (추정)"}</dd>
              </>
            )}
          </dl>
        </div>
      )}
      {queueable && queueOpen && <NextQueue sessionId={session.id} />}
      <ConflictBanner files={props.conflictFiles ?? []} onOpenChanges={props.onOpenChanges ?? (() => {})} />
      {isWaiting && live.request !== "" && (
        <div className="approve-row" role="group" aria-label="승인 선택">
          <button className="btn approve" onClick={() => props.onApprove(1)}>1 · 예</button>
          <button className="btn approve" onClick={() => props.onApprove(2)}>2 · 세션 동안 허용</button>
          <button className="btn approve ghost" onClick={() => props.onApprove(3)}>3 · 아니요</button>
        </div>
      )}
      {run?.error ? (
        <div className="term-error" role="alert">
          셸을 시작하지 못했어요: {run.error}
        </div>
      ) : run?.started && !props.hidden ? (
        <TerminalView
          key={`${session.id}:${run.started.run}`}
          sessionId={session.id}
          run={run.started.run}
          osBuild={run.started.osBuild}
          focused={props.focused}
          onExited={(r, code) => props.onExited(session.id, r, code)}
        />
      ) : (
        <div className="term-error dim">
          {run?.started ? (
            ""
          ) : props.busy ? (
            "시작하는 중"
          ) : (
            <button className="btn primary" onClick={props.onStart}>
              시작
            </button>
          )}
        </div>
      )}
    </section>
  );
}
