// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { StoredState, WorkflowRun } from "./api";
import { HomeView } from "./HomeView";

const listen = vi.fn(() => Promise.resolve(() => {}));
const invoke = vi.fn(() => Promise.resolve([]));
vi.mock("@tauri-apps/api/event", () => ({ listen: (...a: unknown[]) => (listen as (...x: unknown[]) => unknown)(...a) }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => (invoke as (...x: unknown[]) => unknown)(...a) }));
afterEach(() => { cleanup(); listen.mockClear(); invoke.mockClear(); });

const nd = (id: string, agent: "claude" | "codex" | "user", title: string) => ({
  id, title, agent, model: "", account: "", skills: [], readonly: false, prompt: "", x: 0, y: 0,
});
const run: WorkflowRun = {
  key: "g:g1", workflowId: "w", projectId: "p", round: 2, hold: false, lastReportAt: Date.now() - 3 * 60_000, startedAt: 0, lessonsOn: true,
  sessions: ["s1", "s2", "s3"], nodeState: { a: "done", c: "run" },
  workflow: {
    id: "w", name: "버그 수정", env: "WSL", maxRounds: 3,
    nodes: [nd("a", "claude", "분석"), nd("b", "claude", "수정"), nd("c", "codex", "검증")],
    edges: [{ from: "a", to: "b", loop: false }, { from: "b", to: "c", loop: false }, { from: "c", to: "b", loop: true }],
  },
};
const sess = (id: string) => ({ id, projectId: "p", name: id, shell: "pwsh", agent: "claude" as const, customCommand: "" });
const state: StoredState = {
  projects: [{ id: "p", name: "포털", path: "C:\\p", kind: "svn", defaultShell: "pwsh", defaultAgent: "claude", worktree: false }],
  sessions: [sess("s1"), sess("s2"), sess("s3")], layout: null, savedLayouts: [],
  groups: [{ id: "g1", projectId: "p", name: "로그인 수정", members: ["s1", "s2", "s3"] }],
};
const base = { screen: "home" as const, state, runs: {}, hooks: {}, stalls: {}, workflowRuns: [run], onReload: () => {}, onOpenTerminal: () => {}, onLeave: () => {}, onDirtyChange: () => {} };

test("카드: 이름·상태·회차·순서 불일치·마지막 보고·완료 수", () => {
  const { container } = render(<HomeView {...base} />);
  expect(screen.getByText("버그 수정")).toBeTruthy();
  expect(screen.getByText(/로그인 수정 · WSL/)).toBeTruthy(); // 워크플로 이름 · 묶음 이름 · 환경만
  expect(screen.queryByText(/세션 2개/)).toBeNull();
  expect(screen.getByText("진행 중")).toBeTruthy();
  expect(screen.getByText("2회차 / 최대 3")).toBeTruthy();
  expect(screen.getByText("순서 불일치 1")).toBeTruthy(); // c: 앞 b 미완료
  expect(screen.getByText("마지막 보고 3분 전")).toBeTruthy();
  expect(screen.getByText(/완료 1\/3 · 진행 중: 검증/)).toBeTruthy();
  expect(container.querySelector(".wf-ge.loop")).toBeTruthy(); // 되돌림 점선
  expect(container.querySelectorAll("g[data-node]")).toHaveLength(3);
});

test("그 묶음 세션이 승인 대기이면 승인 대기로 표시", () => {
  const hooks = { s2: { run: 1, live: { type: "waiting" as const, request: "r" }, context: undefined } };
  const runs = { s2: { started: { run: 1, osBuild: 0 } } };
  render(<HomeView {...base} hooks={hooks} runs={runs} />);
  expect(screen.getByText("승인 대기")).toBeTruthy();
});

test("홈의 버튼은 터미널 링크·지우기·다음 단계 보내기뿐이고, lmux-runs 구독은 홈이 아니라 App이 한다", () => {
  const onOpen = vi.fn();
  render(<HomeView {...base} onOpenTerminal={onOpen} />);
  expect(listen).not.toHaveBeenCalled();
  expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual(["터미널 ›", "진행 기록 지우기", "다음 단계 보내기"]);
  fireEvent.click(screen.getByText("터미널 ›"));
  expect(onOpen).toHaveBeenCalledWith(run);
});

test("진행 기록 지우기: 확인 후 run_remove 호출·새로고침, 취소하면 호출 없음", async () => {
  const onReload = vi.fn();
  render(<HomeView {...base} onReload={onReload} />);
  onReload.mockClear();
  fireEvent.click(screen.getByText("진행 기록 지우기"));
  fireEvent.click(screen.getByText("취소"));
  expect(invoke).not.toHaveBeenCalledWith("run_remove", expect.anything());
  fireEvent.click(screen.getByText("진행 기록 지우기"));
  fireEvent.click(screen.getByText("지우기"));
  await waitFor(() => expect(onReload).toHaveBeenCalledTimes(1));
  expect(invoke).toHaveBeenCalledWith("run_remove", { key: "g:g1" });
});

test("진행 기록 지우기 실패하면 오류를 보이고 확인 상태를 유지", async () => {
  invoke.mockImplementationOnce(() => Promise.reject("boom"));
  render(<HomeView {...base} />);
  fireEvent.click(screen.getByText("진행 기록 지우기"));
  fireEvent.click(screen.getByText("지우기"));
  expect((await screen.findByRole("alert")).textContent).toContain("boom");
});

test("세션이 오류 상태면 시작 실패 힌트", () => {
  const { rerender } = render(<HomeView {...base} />);
  expect(screen.queryByText(/시작되지 않았을 수 있어요/)).toBeNull();
  rerender(<HomeView {...base} runs={{ s1: { error: "spawn" } }} />);
  expect(screen.getByText(/시작되지 않았을 수 있어요/)).toBeTruthy();
});

test("고른 화면만 보이고 탭 줄은 없다", async () => {
  const { rerender } = render(<HomeView {...base} />);
  expect(screen.queryByRole("tab")).toBeNull();
  expect(screen.getByRole("region", { name: "홈" })).toBeTruthy();
  expect(screen.getByText("버그 수정")).toBeTruthy();
  rerender(<HomeView {...base} screen="wf" />);
  expect(screen.getByRole("region", { name: "워크플로" })).toBeTruthy();
  expect(await screen.findByText("＋ 추가")).toBeTruthy();
  expect(screen.queryByText("버그 수정")).toBeNull();
  rerender(<HomeView {...base} screen="ob" />);
  expect(screen.getByRole("region", { name: "옵시디언" })).toBeTruthy();
  expect(await screen.findByText("보관함(Vault) 경로")).toBeTruthy();
});

test("최대 회차 초과로 멈춘(hold) 묶음은 모두 완료여도 사용자 확인 대기", () => {
  const done = { ...run, hold: true, nodeState: { a: "done" as const, b: "done" as const, c: "done" as const } };
  render(<HomeView {...base} workflowRuns={[done]} />);
  expect(screen.getByText("사용자 확인 대기")).toBeTruthy();
});

test("진행 중인 워크플로가 없으면 안내", () => {
  render(<HomeView {...base} workflowRuns={[]} />);
  expect(screen.getByText("진행 중인 워크플로가 없어요. 워크플로 화면에서 만든 뒤 새 세션 창에서 고르면 시작돼요.")).toBeTruthy();
});

test("워크플로를 꺼 두면 없는 시작 방법 대신 켜는 곳을 알린다", () => {
  render(<HomeView {...base} workflowRuns={[]} workflowEnabled={false} />);
  expect(screen.getByText("진행 중인 워크플로가 없어요. 설정의 워크플로에서 꺼 두었어요.")).toBeTruthy();
});

test("묶음에서 빠져도 Run 구성원이면 승인 대기를 반영하고(5~8번째 세션), 묶음이 없으면 해체 표시", () => {
  const hooks = { s2: { run: 1, live: { type: "waiting" as const, request: "r" }, context: undefined } };
  const runs = { s2: { started: { run: 1, osBuild: 0 } } };
  const left = { ...state, groups: [{ id: "g1", projectId: "p", name: "로그인 수정", members: ["s1"] }] };
  const { unmount } = render(<HomeView {...base} state={left} hooks={hooks} runs={runs} />);
  expect(screen.getAllByText("승인 대기").length).toBeGreaterThan(0);
  unmount();
  render(<HomeView {...base} state={{ ...state, groups: [] }} hooks={hooks} runs={runs} />);
  expect(screen.queryByText("승인 대기")).toBeNull();
  expect(screen.getByText(/묶음이 해체됐어요/)).toBeTruthy();
  expect(screen.queryByText("터미널 ›")).toBeNull();
});

test("옵시디언 노트에 저장하지 않은 변경이 있으면 알리고 beforeunload를 걸며, 떠나려 하면 노트를 둔 채 묻는다", async () => {
  (invoke as unknown as ReturnType<typeof vi.fn>).mockImplementation(((cmd: string) => {
    if (cmd === "vault_get") return Promise.resolve({ root: "D:\\v", installed: true });
    if (cmd === "vault_list") return Promise.resolve([{ name: "시작.md", rel: "시작.md", isDir: false }]);
    if (cmd === "vault_read") return Promise.resolve({ rel: "시작.md", props: {}, raw: "원문", hash: "h", body: "본문" });
    return Promise.resolve([]);
  }) as never);
  const onDirtyChange = vi.fn();
  const onLeave = vi.fn();
  const props = { ...base, onDirtyChange, onLeave };
  const { rerender } = render(<HomeView {...props} screen="ob" />);
  fireEvent.click(await screen.findByText("시작.md"));
  fireEvent.click(await screen.findByText("편집"));
  fireEvent.change(screen.getByLabelText("노트 원문"), { target: { value: "바꿈" } });
  await waitFor(() => expect(onDirtyChange).toHaveBeenLastCalledWith(true));
  const ev = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(ev);
  expect(ev.defaultPrevented).toBe(true);
  expect(screen.queryByRole("alertdialog")).toBeNull();
  rerender(<HomeView {...props} screen="ob" leaving="home" />);
  expect(screen.getByRole("alertdialog").textContent).toContain("저장하지 않은 변경이 있어요");
  expect(document.activeElement).toBe(screen.getByText("계속 편집"));
  fireEvent.click(screen.getByText("계속 편집"));
  expect(onLeave).toHaveBeenLastCalledWith(false);
  expect((screen.getByLabelText("노트 원문") as HTMLTextAreaElement).value).toBe("바꿈");
  fireEvent.click(screen.getByText("버리고 이동"));
  expect(onLeave).toHaveBeenLastCalledWith(true);
  rerender(<HomeView {...props} screen="home" />);
  expect(await screen.findByText("버그 수정")).toBeTruthy();
  await waitFor(() => expect(onDirtyChange).toHaveBeenLastCalledWith(false));
  const after = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(after);
  expect(after.defaultPrevented).toBe(false);
});

test("다음 단계: '지금 N단계 · 제목 · 세션 [K]'를 보이고, 누르면 Run 키·단계 번호만 보낸다", async () => {
  invoke.mockImplementation(() => Promise.resolve(undefined) as never);
  const { rerender } = render(<HomeView {...base} />);
  const next = screen.getByTestId("next-step");
  expect(next.textContent).toContain("지금 2단계 · 수정 · 세션 [2]");
  fireEvent.click(screen.getByText("다음 단계 보내기"));
  // 화면은 Run 키·단계 번호만 보낸다(대상·본문은 백엔드가 계산)
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("wf_send", { key: "g:g1", no: 2, round: expect.any(Number) }));
  expect(await screen.findByText("세션 [2]에 2단계 시작을 보냈어요")).toBeTruthy();
  // 그 뒤 모두 끝났으면 "보냈어요"가 끝난 카드에 남지 않는다
  const nodeState = Object.fromEntries(run.workflow.nodes.map((n) => [n.id, "done" as const]));
  rerender(<HomeView {...base} workflowRuns={[{ ...run, nodeState }]} />);
  expect(screen.queryByText("세션 [2]에 2단계 시작을 보냈어요")).toBeNull();
});

test("대상이 작업 중이거나 승인 대기라 거절되면 이유를 보이고 자동으로 다시 보내지 않는다", async () => {
  invoke.mockImplementation(((cmd: string) => (cmd === "wf_send" ? Promise.reject("대상이 작업 중이라 보내지 않았어요") : Promise.resolve(undefined))) as never);
  render(<HomeView {...base} />);
  fireEvent.click(screen.getByText("다음 단계 보내기"));
  expect(await screen.findByText(/보내지 못했어요: 대상이 작업 중이라/)).toBeTruthy();
  await new Promise((r) => setTimeout(r, 50));
  expect(invoke.mock.calls.filter((c) => (c as unknown as [string])[0] === "wf_send")).toHaveLength(1);
});

test("사용자 확인 단계면 버튼이 '확인 후 다음으로'가 되어 단계를 완료 처리하고 세션에는 보내지 않는다", async () => {
  invoke.mockImplementation(() => Promise.resolve("ok") as never);
  const u: WorkflowRun = {
    ...run, nodeState: { a: "done" },
    workflow: { ...run.workflow, nodes: [nd("a", "claude", "분석"), nd("u", "user", "사람 확인"), nd("b", "codex", "검증")], edges: [{ from: "a", to: "u", loop: false }, { from: "u", to: "b", loop: false }] },
  };
  render(<HomeView {...base} workflowRuns={[u]} />);
  expect(screen.getByTestId("next-step").textContent).toContain("지금 2단계 · 사람 확인");
  fireEvent.click(screen.getByText("확인 후 다음으로"));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("run_confirm", { key: "g:g1", no: 2, round: expect.any(Number) }));
  expect(invoke.mock.calls.some((c) => (c as unknown as [string])[0] === "wf_send")).toBe(false);
});

test("첫 단계는 사용자가 요청을 입력해야 하므로 보내기 버튼 대신 안내를 보인다", () => {
  const first: WorkflowRun = { ...run, round: 1, nodeState: { a: "run" } };
  render(<HomeView {...base} workflowRuns={[first]} />);
  expect(screen.getByTestId("next-step").textContent).toContain("지금 1단계 · 분석 · 세션 [1]");
  expect(screen.getByTestId("next-step").textContent).toContain("터미널에 요청을 입력하세요");
  expect(screen.queryByText("다음 단계 보내기")).toBeNull();
});

test("멈춤(hold)이거나 모두 끝났으면 다음 단계 줄이 없다", () => {
  const { rerender } = render(<HomeView {...base} workflowRuns={[{ ...run, hold: true }]} />);
  expect(screen.queryByTestId("next-step")).toBeNull();
  rerender(<HomeView {...base} workflowRuns={[{ ...run, nodeState: { a: "done", b: "done", c: "done" } }]} />);
  expect(screen.queryByTestId("next-step")).toBeNull();
});

test("회차 한도로 멈추면 한 번 더 반복하고 그 단계의 세션에 이어서 알린다", async () => {
  invoke.mockImplementation(((cmd: string) => Promise.resolve(cmd === "run_release" ? { message: "", no: 1, round: 3 } : undefined)) as never);
  render(<HomeView {...base} workflowRuns={[{ ...run, hold: true }]} />);
  expect(screen.getByTestId("hold").textContent).toContain("멈췄어요");
  fireEvent.click(screen.getByRole("button", { name: "한 번 더 반복" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("wf_send", { key: "g:g1", no: 1, round: 3 }));
  expect(invoke).toHaveBeenCalledWith("run_release", { key: "g:g1", round: 2, more: true });
});

test("회차 한도로 멈춘 진행을 이대로 넘기면 아무 세션에도 보내지 않는다", async () => {
  invoke.mockClear();
  invoke.mockImplementation(((cmd: string) => Promise.resolve(cmd === "run_release" ? { message: "2단계를 완료로 적고 넘어갔어요", no: null, round: 2 } : undefined)) as never);
  const { rerender } = render(<HomeView {...base} workflowRuns={[{ ...run, hold: true }]} />);
  fireEvent.click(screen.getByRole("button", { name: "이대로 넘어가기" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("run_release", { key: "g:g1", round: 2, more: false }));
  rerender(<HomeView {...base} workflowRuns={[{ ...run, hold: false, nodeState: { a: "done", b: "done", c: "done" } }]} />);
  await waitFor(() => expect(screen.getByRole("status").textContent).toContain("넘어갔어요"));
  rerender(<HomeView {...base} workflowRuns={[{ ...run, hold: true }]} />);
  expect(screen.queryByRole("status")).toBeNull();
  expect(invoke.mock.calls.some((c) => (c as unknown as [string])[0] === "wf_send")).toBe(false);
});

test("끝나지 않은 단계가 여럿일 때 넘어간 안내는 다 끝난 카드에 남기지 않는다", async () => {
  invoke.mockClear();
  invoke.mockImplementation(((cmd: string) => Promise.resolve(cmd === "run_release" ? { message: "멈춤을 풀었어요. 아직 끝나지 않은 단계 2, 3은(는) 그대로 이어져요", no: null, round: 2 } : undefined)) as never);
  const loops = [{ from: "b", to: "a", loop: true }, { from: "c", to: "a", loop: true }];
  const half: WorkflowRun = { ...run, workflow: { ...run.workflow, edges: [...run.workflow.edges.filter((e) => !e.loop), ...loops] }, nodeState: { a: "done", b: "run", c: "run" } };
  const { rerender } = render(<HomeView {...base} workflowRuns={[{ ...half, hold: true }]} />);
  fireEvent.click(screen.getByRole("button", { name: "이대로 넘어가기" }));
  rerender(<HomeView {...base} workflowRuns={[{ ...half, hold: false }]} />);
  await waitFor(() => expect(screen.getByRole("status").textContent).toContain("그대로 이어져요"));
  rerender(<HomeView {...base} workflowRuns={[{ ...half, hold: false, nodeState: { a: "done", b: "done", c: "done" } }]} />);
  expect(screen.queryByRole("status")).toBeNull();
});

test("되돌아온 첫 단계는 보내기 버튼으로 다시 시작시킬 수 있다", () => {
  render(<HomeView {...base} workflowRuns={[{ ...run, round: 2, nodeState: { a: "run" } }]} />);
  expect(screen.getByText("다음 단계 보내기")).toBeTruthy();
});

test("합류 단계에서 다른 선행이 미완료면 보내기 버튼을 막고 사유를 보인다", () => {
  const j: WorkflowRun = {
    ...run, nodeState: { c: "run", a: "done" },
    workflow: { ...run.workflow, nodes: [nd("c", "claude", "합류"), nd("a", "claude", "가"), nd("b", "codex", "나")], edges: [{ from: "a", to: "c", loop: false }, { from: "b", to: "c", loop: false }] },
  };
  render(<HomeView {...base} workflowRuns={[j]} />);
  expect((screen.getByText("다음 단계 보내기") as HTMLButtonElement).disabled).toBe(true);
  expect(screen.getByTestId("next-step").textContent).toContain("먼저 끝나야 할 단계 3");
});

test("닫힌 홈은 화면에서만 숨기고 내용은 남긴다", () => {
  const { container, rerender } = render(<HomeView {...base} />);
  const section = container.querySelector("section")!;
  rerender(<HomeView {...base} hidden />);
  expect(container.querySelector("section")).toBe(section);
  expect(section.style.display).toBe("none");
});

test("동시에 확인할 수 있는 사용자 단계가 둘이면 뒤쪽 것도 확인 단추가 있다", async () => {
  const w = { ...run.workflow, nodes: [nd("a", "claude", "분석"), nd("u1", "user", "문구"), nd("u2", "user", "화면")], edges: [{ from: "a", to: "u1", loop: false }, { from: "a", to: "u2", loop: false }] };
  const r = { ...run, workflow: w, sessions: ["s1"], nodeState: { a: "done" as const } };
  render(<HomeView {...base} workflowRuns={[r]} />);
  fireEvent.click(screen.getByRole("button", { name: "3단계 '화면' 확인 완료" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("run_confirm", expect.objectContaining({ key: "g:g1", no: 3, round: 2 })));
});

test("확인 필요에서 고른 Run은 홈의 그 카드로 간다", async () => {
  const seen = vi.fn();
  Element.prototype.scrollIntoView = function () { seen((this as HTMLElement).dataset.run); };
  const view = render(<HomeView {...base} screen="wf" />);
  view.rerender(<HomeView {...base} screen="wf" focusRun={{ key: "g:g1", tick: 1 }} />);
  expect(seen).not.toHaveBeenCalled(); // 카드는 홈이 그려진 뒤에야 있다
  view.rerender(<HomeView {...base} focusRun={{ key: "g:g1", tick: 1 }} />);
  await waitFor(() => expect(seen).toHaveBeenCalledWith("g:g1"));
  expect(view.container.querySelector(".home-card.hit")).toBeTruthy();
});
