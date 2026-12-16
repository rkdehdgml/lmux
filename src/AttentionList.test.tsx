// @vitest-environment jsdom
import { render, cleanup, fireEvent, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { AttentionList, attentionItems } from "./AttentionList";
import type { SessionRecord } from "./api";
import type { RunState, SessionHookState } from "./model";

afterEach(() => cleanup());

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

test("아무 일 없으면 목록을 숨긴다", () => {
  const { container } = render(
    <AttentionList sessions={sessions} runs={{ s1: running(1) }} hooks={{ s1: hook(1, "working") }} stalls={{}} onOpen={() => {}} />,
  );
  expect(container.innerHTML).toBe("");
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

test("개수 배지·접기·항목 클릭", () => {
  const onOpen = vi.fn();
  render(
    <AttentionList
      sessions={sessions}
      runs={{ s1: running(1), s3: running(3) }}
      hooks={{ s1: hook(1, "waiting"), s3: hook(3, "working") }}
      stalls={{ s3: 3 }}
      onOpen={onOpen}
    />,
  );
  expect(screen.getByText("2")).toBeTruthy();
  expect(screen.getByText("승인 대기")).toBeTruthy();
  expect(screen.getByText("출력 없음")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: /셋째/ }));
  expect(onOpen).toHaveBeenCalledWith(sessions[2]);
  const toggle = screen.getByRole("button", { name: /확인 필요/ });
  fireEvent.click(toggle);
  expect(toggle.getAttribute("aria-expanded")).toBe("false");
  expect(screen.queryByRole("button", { name: /셋째/ })).toBeNull();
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
