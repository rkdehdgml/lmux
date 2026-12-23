// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { Workflow } from "./api";
import { HomeWorkflows } from "./HomeWorkflows";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
HTMLDialogElement.prototype.showModal = function () { this.setAttribute("open", ""); };
HTMLDialogElement.prototype.close = function () { this.removeAttribute("open"); };
afterEach(() => { cleanup(); invoke.mockReset(); });

const nd = (id: string, agent: "claude" | "codex" | "user", y: number) => ({
  id, title: `단계${id}`, agent, model: "", account: "", skills: [], readonly: false, prompt: "", x: 100, y,
});
const saved: Workflow = {
  id: "w1", name: "검증 흐름", env: "WSL", maxRounds: 3, nodes: [nd("a", "claude", 0), nd("b", "codex", 100)], edges: [{ from: "a", to: "b", loop: false }],
};
const OPTS = {
  claude: { models: [{ id: "opus", label: "Opus", note: "가장 강함" }], skills: [{ name: "grilling", desc: "질문으로 다듬기" }, { name: "pdf", desc: "PDF 처리" }], accounts: ["a@x.com"] },
  codex: { models: [{ id: "gpt-5", label: "GPT-5" }], skills: [] },
  warnings: ["일부 스킬을 읽지 못했어요"],
};
function setup(save: (w: Workflow) => unknown = (w) => [w]) {
  invoke.mockImplementation((cmd: string, args: { workflow?: Workflow }) => {
    if (cmd === "workflow_list") return Promise.resolve([saved]);
    if (cmd === "workflow_save") return Promise.resolve(save(args.workflow!));
    if (cmd === "claude_switch_list") return Promise.resolve([]);
    if (cmd === "agent_options") return Promise.resolve(OPTS);
    return Promise.resolve([]);
  });
  render(<HomeWorkflows />);
}
async function openEdit() {
  fireEvent.click(await screen.findByRole("button", { name: "수정" }));
  await screen.findByTestId("plan");
}

test("목록 항목 클릭 → 별도 모달에 편집기: 세션 안내·파일 보기", async () => {
  setup();
  expect(screen.queryByTestId("plan")).toBeNull(); // 모달을 열기 전에는 편집기가 없다
  await openEdit();
  expect(screen.getByTestId("plan").textContent).toContain("세션 2개를 띄워 2분할 묶음으로 묶어요");
  fireEvent.click(screen.getByText("📄 파일 보기"));
  expect(screen.getByText(/name: 검증 흐름/)).toBeTruthy();
});

test("파일 보기의 닫기는 그 창만 닫고 워크플로를 저장하지 않는다", async () => {
  const save = vi.fn((w: Workflow) => [w]);
  setup(save);
  await openEdit();
  fireEvent.click(screen.getByText("📄 파일 보기"));
  const viewer = screen.getByText(/name: 검증 흐름/).closest("dialog")!;
  fireEvent.click([...viewer.querySelectorAll("button")].find((b) => b.textContent === "닫기")!);
  await waitFor(() => expect(screen.queryByText(/name: 검증 흐름/)).toBeNull());
  expect(save).not.toHaveBeenCalled();
  expect(screen.getByTestId("plan")).toBeTruthy(); // 편집 창은 그대로
});

test("파일 보기의 Esc(cancel)는 편집 창을 닫지 않는다", async () => {
  setup();
  await openEdit();
  fireEvent.click(screen.getByText("📄 파일 보기"));
  const viewer = screen.getByText(/name: 검증 흐름/).closest("dialog")!;
  fireEvent(viewer, new Event("cancel", { cancelable: true }));
  await waitFor(() => expect(screen.queryByText(/name: 검증 흐름/)).toBeNull());
  expect(screen.getByTestId("plan")).toBeTruthy();
});

test("가져오기에서 파일 고르기를 취소해도 창은 남는다", async () => {
  setup();
  fireEvent.click(await screen.findByText("가져오기"));
  // 파일 입력의 cancel은 버블링된다(HTML 표준)
  fireEvent(screen.getByLabelText("파일 선택"), new Event("cancel", { bubbles: true }));
  expect(screen.getByText("워크플로 가져오기")).toBeTruthy();
});

test("노드를 고르고 수정하면 저장 단추가 켜지고 저장 명령에 반영된다", async () => {
  const save = vi.fn((w: Workflow) => [w]);
  setup(save);
  await openEdit();
  fireEvent.click(screen.getByTestId("node-b"));
  expect((screen.getByLabelText("읽기 전용(수정 금지)", { exact: false }) as HTMLInputElement).type).toBe("checkbox");
  fireEvent.click(screen.getByLabelText("읽기 전용(수정 금지)", { exact: false }));
  expect(screen.getAllByText("적용 확인 전").length).toBeGreaterThan(0);
  fireEvent.change(screen.getByLabelText("이름"), { target: { value: "교차검증" } });
  fireEvent.click(screen.getByText("저장"));
  await waitFor(() => expect(save).toHaveBeenCalled());
  const sent = save.mock.calls[0][0];
  expect(sent.nodes[1]).toMatchObject({ title: "교차검증", readonly: true });
});

test("포트 클릭 후 노드 클릭으로 연결하고, 뒤→앞은 되돌림", async () => {
  setup();
  await openEdit();
  fireEvent.pointerDown(screen.getByLabelText("단계b 연결 시작"));
  fireEvent.pointerUp(screen.getByLabelText("단계b 연결 시작"));
  fireEvent.click(screen.getByTestId("node-a"));
  expect(screen.getByText("↩ 되돌림 ← 단계b")).toBeTruthy();
  expect(screen.getByLabelText("되돌림 최대 회차")).toBeTruthy();
});

test("노드 추가와 5개 이상 조합 경고", async () => {
  setup();
  await openEdit();
  for (let i = 0; i < 4; i++) fireEvent.click(screen.getByText("＋ Claude"));
  expect(screen.getByTestId("plan").textContent).toContain("세션 6개"); // 단계마다 세션
  fireEvent.click(screen.getByText("＋ 사용자 확인"));
  expect(screen.getByTestId("plan").textContent).toContain("세션 6개");
});

test("저장 오류는 고치기 시작하면 사라진다", async () => {
  setup();
  fireEvent.click(await screen.findByRole("button", { name: "＋ 추가" }));
  fireEvent.click(await screen.findByRole("button", { name: "저장" }));
  expect((await screen.findByRole("alert")).textContent).toContain("하나 이상");
  fireEvent.click(screen.getByRole("button", { name: "＋ Claude" }));
  expect(screen.queryByRole("alert")).toBeNull();
});

test("저장 실패 이유를 보여 준다", async () => {
  setup(() => Promise.reject("이름이 겹쳐요"));
  await openEdit();
  fireEvent.change(screen.getByLabelText("워크플로 이름"), { target: { value: "다른 이름" } });
  fireEvent.click(screen.getByText("저장"));
  expect((await screen.findByRole("alert")).textContent).toContain("이름이 겹쳐요");
});

test("＋ 추가는 새 워크플로 모달을 열고 저장하면 목록에 보인다", async () => {
  const save = vi.fn((w: Workflow) => [saved, w]);
  setup(save);
  await screen.findByText("검증 흐름");
  fireEvent.click(screen.getByText("＋ 추가"));
  expect(await screen.findByText("워크플로 추가")).toBeTruthy();
  fireEvent.change(screen.getByLabelText("워크플로 이름"), { target: { value: "새것" } });
  fireEvent.click(screen.getByText("＋ Claude"));
  fireEvent.click(screen.getByText("저장"));
  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(await screen.findByText("새것")).toBeTruthy();
  expect(screen.queryByText("워크플로 추가")).toBeNull();
});

test("수정 모달에서 삭제하면 목록에서 사라진다", async () => {
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "workflow_list") return Promise.resolve([saved]);
    if (cmd === "workflow_delete") return Promise.resolve([]);
    return Promise.resolve([]);
  });
  render(<HomeWorkflows />);
  fireEvent.click(await screen.findByRole("button", { name: "수정" }));
  fireEvent.click(await screen.findByText("이 워크플로 삭제"));
  fireEvent.click(await screen.findByRole("button", { name: "삭제" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("workflow_delete", { id: "w1" }));
});

test("모델·계정 select와 스킬 체크 목록: 옵션 렌더, 직접 입력 전환, 목록 밖 값 유지", async () => {
  const save = vi.fn((w: Workflow) => [w]);
  invoke.mockImplementation((cmd: string, args: { workflow?: Workflow }) => {
    if (cmd === "workflow_list") return Promise.resolve([{ ...saved, nodes: [{ ...nd("a", "claude", 0), account: "old@x.com", skills: ["gone"] }, nd("b", "codex", 100)] }]);
    if (cmd === "agent_options") return Promise.resolve(OPTS);
    if (cmd === "workflow_save") return Promise.resolve(save(args.workflow!));
    return Promise.resolve([]);
  });
  render(<HomeWorkflows />);
  fireEvent.click(await screen.findByRole("button", { name: "수정" }));
  fireEvent.click(await screen.findByTestId("node-a"));
  expect(await screen.findByText(/일부 스킬을 읽지 못했어요/)).toBeTruthy();
  expect(invoke).toHaveBeenCalledWith("agent_options", { env: "WSL" });
  expect(screen.getByRole("option", { name: "Opus" })).toBeTruthy();
  expect(screen.getByText(/실시간 조회가 아니에요/)).toBeTruthy();
  expect(screen.getByRole("option", { name: "(목록에 없음) old@x.com" })).toBeTruthy();
  expect(screen.getByText("(목록에 없음)")).toBeTruthy(); // 스킬 gone
  fireEvent.click(screen.getByLabelText("pdf", { exact: false }));
  fireEvent.change(screen.getByLabelText("스킬 검색"), { target: { value: "grill" } });
  expect(screen.queryByLabelText("pdf", { exact: false })).toBeNull();
  expect(screen.queryByLabelText("모델 직접 입력")).toBeNull();
  fireEvent.change(screen.getByLabelText("모델", { exact: false, selector: "select" }), { target: { value: "__custom" } });
  fireEvent.change(screen.getByLabelText("모델 직접 입력"), { target: { value: "my-model" } });
  fireEvent.click(screen.getByText("저장"));
  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(save.mock.calls[0][0].nodes[0]).toMatchObject({ model: "my-model", account: "old@x.com", skills: ["gone", "pdf"] });
});

test("agent_options가 실패해도 편집은 되고 이유가 보인다", async () => {
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "workflow_list") return Promise.resolve([saved]);
    if (cmd === "agent_options") return Promise.reject("명령 없음");
    return Promise.resolve([]);
  });
  render(<HomeWorkflows />);
  fireEvent.click(await screen.findByRole("button", { name: "수정" }));
  fireEvent.click(await screen.findByTestId("node-a"));
  expect((await screen.findByTestId("opt-status")).textContent).toContain("명령 없음");
});

test("모든 노드에 입력점(첫 노드 포함)이 있다", async () => {
  setup();
  await openEdit();
  expect(screen.getByTestId("in-a")).toBeTruthy();
  expect(screen.getByTestId("in-b")).toBeTruthy();
});

test("가져오기: 거절 사례, 미리보기에 지시문 전문, 확정하면 새 id·겹치는 이름 바꿔 저장", async () => {
  const save = vi.fn((w: Workflow) => [saved, w]);
  setup(save);
  await screen.findByText("검증 흐름");
  fireEvent.click(screen.getByText("가져오기"));
  const paste = (v: string) => fireEvent.change(screen.getByLabelText("붙여넣기"), { target: { value: v } });
  paste("{not json");
  fireEvent.click(screen.getByText("미리보기"));
  expect((await screen.findByRole("alert")).textContent).toContain("JSON 형식");
  const file = {
    format: "lmux-workflow", version: 1,
    workflow: { name: "검증 흐름", env: "WSL", maxRounds: 3, nodes: [{ title: "첫", agent: "claude", model: "", account: "", skills: ["pdf"], readonly: false, prompt: "비밀 지시문 전문", x: 1, y: 1 }], edges: [] },
  };
  paste(JSON.stringify(file));
  fireEvent.click(screen.getByText("미리보기"));
  expect(await screen.findByText("비밀 지시문 전문")).toBeTruthy();
  expect(screen.getByText(/에이전트에게 그대로 전달돼요/)).toBeTruthy();
  expect(save).not.toHaveBeenCalled();
  fireEvent.click(within(screen.getByText("가져오기 미리보기").closest("dialog")!).getByRole("button", { name: "가져오기" }));
  await waitFor(() => expect(save).toHaveBeenCalled());
  const sent = save.mock.calls[0][0];
  expect(sent.name).toBe("검증 흐름 (2)");
  expect(sent.imported).toBe(true);
  expect(sent.id).not.toBe("w1");
  expect((await screen.findByText("검증 흐름 (2)")).closest(".on, [aria-current], [aria-selected=true], [aria-pressed=true]")).toBeTruthy();
});

test("내보내기: 클립보드 JSON에 id·계정이 없고, 계정 포함을 켜면 들어간다", async () => {
  const wf = { ...saved, nodes: [{ ...nd("a", "claude", 0), account: "me@x.com" }, nd("b", "codex", 100)] };
  invoke.mockImplementation((cmd: string) => Promise.resolve(cmd === "workflow_list" ? [wf] : []));
  const writeText = vi.fn(() => Promise.resolve());
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  render(<HomeWorkflows />);
  fireEvent.click(await screen.findByLabelText("검증 흐름 내보내기"));
  fireEvent.click(screen.getByText("클립보드로 복사"));
  await waitFor(() => expect(writeText).toHaveBeenCalledTimes(1));
  const a = (writeText.mock.calls[0] as unknown as [string])[0];
  expect(a).not.toContain("me@x.com");
  expect(a).not.toContain('"id"');
  expect(JSON.parse(a).format).toBe("lmux-workflow");
  fireEvent.click(screen.getByLabelText("계정 포함"));
  expect(screen.getByText(/개인정보/)).toBeTruthy();
  fireEvent.click(screen.getByText("클립보드로 복사"));
  await waitFor(() => expect(writeText).toHaveBeenCalledTimes(2));
  expect((writeText.mock.calls[1] as unknown as [string])[0]).toContain("me@x.com");
});

test("편집 캔버스: 휠로 확대·축소하고 맞춤 버튼으로 되돌린다", async () => {
  setup();
  await screen.findByText("검증 흐름");
  fireEvent.click(screen.getByText("＋ 추가"));
  await screen.findByText("워크플로 추가");
  fireEvent.click(screen.getByText("＋ Claude"));
  const cv = document.querySelector(".wf-cv") as HTMLElement;
  const inner = document.querySelector(".wf-cvi") as HTMLElement;
  Object.defineProperty(cv, "clientWidth", { value: 800, configurable: true });
  Object.defineProperty(cv, "clientHeight", { value: 500, configurable: true });
  fireEvent.click(screen.getByText(/맞춤/)); // 칸 크기가 잡힌 뒤의 맞춤 배율
  const before = Number(inner.dataset.scale);
  fireEvent.wheel(cv, { deltaY: -200 });
  expect(Number(inner.dataset.scale)).toBeGreaterThan(before);
  fireEvent.wheel(cv, { deltaY: 100000 });
  expect(Number(inner.dataset.scale)).toBeGreaterThanOrEqual(0.1);
  fireEvent.click(screen.getByText(/맞춤/));
  expect(Number(inner.dataset.scale)).toBe(before);
});

test("이어진 노드의 시작 점을 누른 뒤 끝 노드를 누르면 선이 지워진다", async () => {
  setup();
  await screen.findByText("검증 흐름");
  fireEvent.click(screen.getByText("＋ 추가"));
  await screen.findByText("워크플로 추가");
  fireEvent.click(screen.getByText("＋ Claude"));
  fireEvent.click(screen.getByText("＋ Codex"));
  const [a, b] = Array.from(document.querySelectorAll<HTMLElement>("[data-nid]"));
  const port = (n: HTMLElement) => n.querySelector(".wf-port") as HTMLElement;
  const link = () => { fireEvent.pointerDown(port(a)); fireEvent.pointerUp(port(a)); fireEvent.click(b); };
  link();
  expect(document.querySelectorAll(".wf-edge:not(.tmp)")).toHaveLength(1);
  link();
  expect(document.querySelectorAll(".wf-edge:not(.tmp)")).toHaveLength(0);
});

test("출력 점 클릭 후 포인터를 움직이면 임시 선이 따라오고 Esc로 사라진다", async () => {
  setup();
  await screen.findByText("검증 흐름");
  fireEvent.click(screen.getByText("＋ 추가"));
  await screen.findByText("워크플로 추가");
  fireEvent.click(screen.getByText("＋ Claude"));
  const [a] = Array.from(document.querySelectorAll<HTMLElement>("[data-nid]"));
  const port = a.querySelector(".wf-port") as HTMLElement;
  fireEvent.pointerDown(port);
  fireEvent.pointerUp(port);
  expect(document.querySelector(".wf-edge.tmp")).toBeNull();
  fireEvent.pointerMove(window, { clientX: 300, clientY: 300 });
  await waitFor(() => expect(document.querySelector(".wf-edge.tmp")).not.toBeNull()); // 프레임당 한 번 갱신

  // 기본 동작을 막아야 dialog가 이 Esc로 닫히지 않는다
  expect(fireEvent.keyDown(window, { key: "Escape" })).toBe(false);
  expect(document.querySelector(".wf-edge.tmp")).toBeNull();
});

test("연결을 시작한 노드를 지우면 연결도 취소되어 없는 노드에서 선이 생기지 않는다", async () => {
  const save = vi.fn((w: Workflow) => [w]);
  setup(save);
  await openEdit();
  fireEvent.click(screen.getByTestId("node-a"));
  const port = screen.getByTestId("node-a").querySelector(".wf-port") as HTMLElement;
  fireEvent.pointerDown(port);
  fireEvent.pointerUp(port);
  fireEvent.click(screen.getByText("이 노드 삭제"));
  fireEvent.click(screen.getByTestId("node-b"));
  fireEvent.click(screen.getByText("저장"));
  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(save.mock.calls[0][0].edges).toEqual([]);
});

test("포트를 끄는 중 Esc를 누르면 이어지는 pointerup에서 연결이 만들어지지 않는다", async () => {
  setup();
  await screen.findByText("검증 흐름");
  fireEvent.click(screen.getByText("＋ 추가"));
  await screen.findByText("워크플로 추가");
  fireEvent.click(screen.getByText("＋ Claude"));
  fireEvent.click(screen.getByText("＋ Codex"));
  const [a, b] = Array.from(document.querySelectorAll<HTMLElement>("[data-nid]"));
  const port = a.querySelector(".wf-port") as HTMLElement;
  (document as unknown as { elementFromPoint: unknown }).elementFromPoint = () => b;
  try {
    fireEvent.pointerDown(port, { clientX: 0, clientY: 0 });
    fireEvent.pointerMove(port, { clientX: 50, clientY: 50 });
    await waitFor(() => expect(document.querySelector(".wf-edge.tmp")).not.toBeNull());
    expect(fireEvent.keyDown(window, { key: "Escape" })).toBe(false);
    expect(document.querySelector(".wf-edge.tmp")).toBeNull();
    fireEvent.pointerUp(port, { clientX: 50, clientY: 50 });
    expect(document.querySelectorAll(".wf-edge:not(.tmp)")).toHaveLength(0);
    // Esc 없이 놓으면 연결된다(대조)
    fireEvent.pointerDown(port, { clientX: 0, clientY: 0 });
    fireEvent.pointerMove(port, { clientX: 50, clientY: 50 });
    fireEvent.pointerUp(port, { clientX: 50, clientY: 50 });
    expect(document.querySelectorAll(".wf-edge:not(.tmp)")).toHaveLength(1);
  } finally {
    delete (document as unknown as { elementFromPoint?: unknown }).elementFromPoint;
  }
});

test("사용자 확인 노드는 지시문 칸이 '사용자에게 물을 내용'으로 바뀐다", async () => {
  setup();
  await openEdit();
  fireEvent.click(screen.getByTestId("node-b"));
  expect((screen.getByLabelText("지시문") as HTMLTextAreaElement).placeholder).toBe("이 단계에서 시킬 일");
  fireEvent.click(screen.getByText("＋ 사용자 확인")); // 새 노드가 선택된다
  const box = screen.getByLabelText("사용자에게 물을 내용") as HTMLTextAreaElement;
  expect(box.placeholder).toContain("이 결과로 진행할까요?");
  expect(screen.queryByLabelText("지시문")).toBeNull();
});

test("미리보기의 복제는 새 이름·새 id로 편집기를 열고, 삭제는 확인 뒤 지운다", async () => {
  const save = vi.fn((w: Workflow) => [saved, w]);
  setup(save);
  expect(await screen.findByLabelText("검증 흐름 흐름 미리보기")).toBeTruthy();
  fireEvent.click(screen.getByText("복제"));
  fireEvent.click(screen.getByText("저장"));
  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(save.mock.calls[0][0].name).toBe("검증 흐름 (2)");
  expect(save.mock.calls[0][0].id).not.toBe("w1");
  fireEvent.click(await screen.findByLabelText("검증 흐름 (2) 삭제"));
  fireEvent.click(screen.getByRole("button", { name: "삭제" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("workflow_delete", expect.anything()));
});

test("고친 내용이 있으면 닫기 전에 묻고, 고친 것이 없으면 바로 닫는다", async () => {
  setup();
  await openEdit();
  fireEvent.click(screen.getByRole("button", { name: "닫기" }));
  expect(screen.queryByTestId("plan")).toBeNull();
  await openEdit();
  fireEvent.click(screen.getByTestId("node-b"));
  fireEvent.change(screen.getByLabelText("이름"), { target: { value: "바꿈" } });
  fireEvent.click(screen.getByRole("button", { name: "닫기" }));
  expect(screen.getByTestId("plan")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "버리고 닫기" }));
  await waitFor(() => expect(screen.queryByTestId("plan")).toBeNull());
  expect(invoke).not.toHaveBeenCalledWith("workflow_save", expect.anything());
});

test("새 워크플로는 이 PC에 있는 실행 환경으로 시작한다", async () => {
  invoke.mockImplementation((cmd: string) => Promise.resolve(cmd === "agent_options" ? OPTS : []));
  render(<HomeWorkflows newEnv="Windows" />);
  fireEvent.click(await screen.findByRole("button", { name: "＋ 추가" }));
  expect(((await screen.findByLabelText("실행 환경")) as HTMLSelectElement).value).toBe("Windows");
});
