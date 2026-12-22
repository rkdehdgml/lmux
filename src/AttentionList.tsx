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
