import { expect, test } from "vitest";
import { attentionItems } from "./AttentionList";
import type { SessionRecord } from "./api";
import type { RunState, SessionHookState } from "./model";

const sess = (id: string, name: string): SessionRecord => ({
  id, projectId: "p1", name, shell: "pwsh", agent: "claude", customCommand: "",
});
const sessions = [sess("s1", "첫째"), sess("s2", "둘째"), sess("s3", "셋째"), sess("s4", "넷째")];
const running = (run: number, code?: number): RunState => ({
  started: { run, osBuild: 0 },
  ...(code === undefined ? {} : { exit: { run, code } }),
});
const hook = (run: number, type: "working" | "waiting" | "done"): SessionHookState => ({
  run,
  live: type === "waiting" ? { type, request: "" } : { type },
  context: undefined,
});

test("승인 대기·비정상 종료·멈춤을 차례로 모은다(멈춤은 같은 실행이고 작업 중일 때만)", () => {
  const items = attentionItems(
    sessions,
    { s1: running(1), s2: running(2, 1), s3: running(3), s4: running(4, 0) },
    { s1: hook(1, "waiting"), s3: hook(3, "working"), s4: hook(4, "working") },
    { s3: 3, s4: 9, s1: 1 },
  );
  expect(items.map((i) => [i.session.id, i.kind])).toEqual([
    ["s1", "waiting"],
    ["s2", "exited"],
    ["s3", "stalled"],
  ]);
  expect(attentionItems(sessions, { s3: running(3) }, { s3: hook(3, "done") }, { s3: 3 })).toEqual([]);
});

test("훅의 실행 번호가 지금 실행과 다르면(백엔드가 다시 시작) 승인 대기·멈춤으로 보지 않는다", () => {
  expect(
    attentionItems(
      sessions,
      { s1: running(2), s3: running(5) },
      { s1: hook(1, "waiting"), s3: hook(4, "working") },
      { s3: 4 },
    ),
  ).toEqual([]);
});
