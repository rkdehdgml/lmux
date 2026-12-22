// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { StoredState, Workflow } from "./api";
import { NewSession } from "./NewSession";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
HTMLDialogElement.prototype.showModal = function () { this.setAttribute("open", ""); };
HTMLDialogElement.prototype.close = function () { this.removeAttribute("open"); };
afterEach(() => { cleanup(); invoke.mockReset(); });

const nd = (id: string, agent: "claude" | "codex" | "user", model = "") => ({
  id, title: id, agent, model, account: "", skills: [], readonly: false, prompt: "", x: 0, y: 0,
});
const wf = (id: string, name: string, nodes: ReturnType<typeof nd>[]): Workflow => ({ id, name, env: "WSL", maxRounds: 3, nodes, edges: [] });
const wfs = [
  wf("one", "하나", [nd("a", "claude"), nd("u", "user")]),
  wf("two", "둘", [nd("a", "claude"), nd("b", "codex")]),
  wf("five", "아홉", ["1", "2", "3", "4", "5", "6", "7", "8", "9"].map((m) => nd(`n${m}`, "claude", `m${m}`))),
];
const st: StoredState = {
  projects: [{ id: "p1", name: "알파", path: "C:\\a", kind: "git", defaultShell: "powershell", defaultAgent: "claude", worktree: false }],
  sessions: [], layout: null, savedLayouts: [], groups: [],
};
let rerenderNs: (e: boolean) => void = () => {};
function open(onWorkflowStarted = vi.fn(), workflowEnabled = true) {
  let k = 0;
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "workflow_list") return Promise.resolve(wfs);
    if (cmd === "claude_switch_list") return Promise.resolve([]);
    if (cmd === "session_create") return Promise.resolve({ id: `s${++k}`, state: st });
    if (cmd === "app_state") return Promise.resolve({ state: st, warning: null });
    if (cmd === "lessons_list") return Promise.resolve([]);
    if (cmd === "run_start") return Promise.resolve({});
    return Promise.resolve(st);
  });
  const ui = (enabled: boolean) => (
    <NewSession state={st} runs={{}} shells={[{ id: "powershell", name: "PowerShell" }, { id: "wsl:Ubuntu", name: "Ubuntu" }]} shellsComplete
      projectId="p1" onClose={() => {}} onCreated={() => {}} onWorkflowStarted={onWorkflowStarted} workflowEnabled={enabled} />
  );
  const r = render(ui(workflowEnabled));
  rerenderNs = (e: boolean) => r.rerender(ui(e));
  return onWorkflowStarted;
}

test("워크플로를 고르면 조합 안내: 1개 단독, 2개 묶음", async () => {
  open();
  const pick = await screen.findByLabelText(/워크플로/);
  fireEvent.change(pick, { target: { value: "one" } });
  expect(screen.getByTestId("wf-preview").textContent).toContain("세션 1개 · 묶음 없음");
  fireEvent.change(pick, { target: { value: "two" } });
  expect(screen.getByTestId("wf-preview").textContent).toContain("세션 2개를 띄워 2분할 묶음으로 묶어요");
  expect(screen.queryByLabelText("에이전트")).toBeNull();
});

test("5개 이상이면 경고하고 시작해도 세션을 만들지 않는다", async () => {
  open();
  fireEvent.change(await screen.findByLabelText(/워크플로/), { target: { value: "five" } });
  expect(screen.getByTestId("wf-preview").textContent).toContain("8개까지만");
  fireEvent.click(screen.getByText("워크플로 시작"));
  expect((await screen.findByRole("alert")).textContent).toContain("8개까지만");
  expect(invoke.mock.calls.some((c) => c[0] === "session_create")).toBe(false);
});

test("시작하면 환경(WSL)에 맞는 셸로 세션을 만들고 콜백을 부른다", async () => {
  const started = open();
  fireEvent.change(await screen.findByLabelText(/워크플로/), { target: { value: "two" } });
  fireEvent.click(screen.getByText("워크플로 시작"));
  await waitFor(() => expect(started).toHaveBeenCalled());
  const creates = invoke.mock.calls.filter((c) => c[0] === "session_create").map((c) => c[1]);
  expect(creates).toHaveLength(2);
  expect(creates.every((c) => c.shell === "wsl:Ubuntu")).toBe(true);
  expect(started.mock.calls[0][0].groupId).toBeTruthy();
});

test("워크플로 사용 안 함이면 선택을 숨기고 목록도 읽지 않는다", async () => {
  open(vi.fn(), false);
  await screen.findByLabelText("세션 이름", { exact: false });
  expect(screen.queryByLabelText(/워크플로/)).toBeNull();
  expect(invoke.mock.calls.some((c) => c[0] === "workflow_list")).toBe(false);
});

test("사용 -> 미사용 전환(마운트 유지)하면 선택·목록을 비우고 일반 세션으로 시작한다", async () => {
  open();
  fireEvent.change(await screen.findByLabelText(/워크플로/), { target: { value: "two" } });
  expect(screen.getByText("워크플로 시작")).toBeTruthy();
  rerenderNs(false);
  await waitFor(() => expect(screen.queryByLabelText(/워크플로/)).toBeNull());
  expect(screen.queryByTestId("wf-preview")).toBeNull();
  expect(screen.getByText("세션 열기")).toBeTruthy();
});

test("요청사항 입력칸은 없고 터미널 입력 안내가 보인다", async () => {
  open();
  fireEvent.change(await screen.findByLabelText(/워크플로/), { target: { value: "one" } });
  expect(screen.queryByLabelText("요청사항 (선택)")).toBeNull();
  expect(screen.getByText("세션이 뜨면 그 터미널에 요청을 입력하세요")).toBeTruthy();
  fireEvent.change(screen.getByLabelText(/워크플로/), { target: { value: "two" } });
  expect(screen.getByText("세션이 뜨면 [번호]가 1인 세션 터미널에 요청을 입력하세요")).toBeTruthy();
});

test("일반 세션도 첫 지시 입력칸 없이 열고 라벨은 세션 이름이다", async () => {
  open();
  await screen.findByLabelText(/워크플로/);
  expect(screen.getByLabelText("세션 이름")).toBeTruthy();
  expect(screen.queryByLabelText("첫 지시")).toBeNull();
  expect(screen.queryByText(/첫 지시/)).toBeNull();
  fireEvent.click(screen.getByText("세션 열기"));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("session_create", expect.objectContaining({ prompt: "" })));
  const args = invoke.mock.calls.find((c) => c[0] === "session_create")![1] as Record<string, unknown>;
  expect(args.rules).toBeUndefined(); // 일반 세션은 규칙 없음
});

