import { useState } from "react";
import type { SessionRecord } from "./api";
import { exitCode, type RunState, type SessionHookState } from "./model";

/** Tauri 이벤트 `session-stalled`(`stall.rs`). 해제될 때 `stalled`가 false로 온다. */
export type SessionStalled = { id: string; run: number; idle_ms: number; stalled: boolean };

export type AttentionItem = { session: SessionRecord; kind: "waiting" | "exited" | "stalled"; text: string };

/** 손이 필요한 세션: 승인 대기 → 비정상 종료(코드 ≠ 0) → 멈춤 순. 승인 대기·멈춤은 지금 실행의 훅 상태만, 멈춤은 그 실행이 아직 작업 중일 때만 본다. */
export function attentionItems(
  sessions: SessionRecord[],
  runs: Record<string, RunState>,
  hooks: Record<string, SessionHookState>,
  stalls: Record<string, number>,
): AttentionItem[] {
  const waiting: AttentionItem[] = [];
  const exited: AttentionItem[] = [];
  const stalled: AttentionItem[] = [];
  for (const session of sessions) {
    // 이전 실행의 훅 상태는 새 실행(계정 전환 등으로 다시 시작)에 이어지지 않는다.
    const hook = runs[session.id]?.started?.run === hooks[session.id]?.run ? hooks[session.id] : undefined;
    const code = exitCode(runs[session.id]);
    if (code !== undefined) {
      if (code !== 0) exited.push({ session, kind: "exited", text: `종료 (코드 ${code})` });
    } else if (hook?.live?.type === "waiting") {
      waiting.push({ session, kind: "waiting", text: "승인 대기" });
    } else if (hook?.live?.type === "working" && stalls[session.id] === hook.run) {
      stalled.push({ session, kind: "stalled", text: "출력 없음" });
    }
  }
  return [...waiting, ...exited, ...stalled];
}

type Props = {
  sessions: SessionRecord[];
  runs: Record<string, RunState>;
  hooks: Record<string, SessionHookState>;
  /** 멈춤으로 표시된 세션 → 그 실행 번호. */
  stalls: Record<string, number>;
  onOpen: (session: SessionRecord) => void;
};

/** 사이드바 맨 위 "확인 필요" 목록. 접힌 프로젝트·묶음·숨긴 세션도 모두 모은다. 비었으면 그리지 않는다. */
export function AttentionList({ sessions, runs, hooks, stalls, onOpen }: Props) {
  const [open, setOpen] = useState(true);
  const items = attentionItems(sessions, runs, hooks, stalls);
  if (items.length === 0) return null;
  return (
    <section className="attention" aria-label="확인 필요">
      <button className="attention-head" aria-expanded={open} onClick={() => setOpen(!open)}>
        <span>확인 필요</span>
        <span className="attention-count">{items.length}</span>
      </button>
      {open && (
        <div className="attention-items">
          {items.map((item) => (
            <button key={item.session.id} className={`attention-item ${item.kind}`} onClick={() => onOpen(item.session)}>
              <span className={`dot ${item.kind === "exited" ? "failed" : item.kind}`} />
              <span className="attention-name">{item.session.name}</span>
              <span className="attention-why">{item.text}</span>
            </button>
          ))}
        </div>
      )}
    </section>
  );
}
