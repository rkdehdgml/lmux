// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Project, Workflow, WorkflowRun } from "../api";
import type { Bot, Change, Message, Room } from "./api";

const fake = vi.hoisted(() => ({
  calls: [] as [string, Record<string, unknown>][],
  on: {} as Record<string, (args: never) => unknown>,
  emit: (() => {}) as (change: unknown) => void,
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (name: string, args: Record<string, unknown>) => {
    fake.calls.push([name, args]);
    return fake.on[name]?.(args as never) ?? null;
  },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (_: string, handler: (e: { payload: unknown }) => void) => {
    fake.emit = (payload) => handler({ payload });
    return () => {};
  },
}));

import { ChatMain } from "./ChatMain";
import { ChatSidebar } from "./ChatSidebar";
import type { FlowStart } from "./FlowTab";
import { NewRoom } from "./RoomDialogs";
import { type Chat, useChat } from "./useChat";

const bot = (id: string, name: string, more: Partial<Bot> = {}): Bot => ({ id, name, color: 0, agent: "claude", model: "", skills: [], rules: "", folder: "C:\\work", permission: "ask", ...more });
const message = (seq: number, kind: Message["kind"], text: string, more: Partial<Message> = {}): Message => ({ seq, at: 1_700_000_000_000 + seq * 1000, kind, color: 0, text, ...more });
const room = (id: string, name: string, bots: string[], more: Partial<Room> = {}): Room => ({ id, name, direct: false, bots, mode: "call", limit: 6, access: null, flow: null, runKey: "", read: 0, unread: 0, last: null, asks: [], live: null, ...more });
const projects: Project[] = [{ id: "p1", name: "알파", path: "C:\\work", kind: "git", defaultShell: "pwsh", defaultAgent: "claude", worktree: false }];
const wf = { id: "w1", name: "버그 수정", env: "Windows", maxRounds: 3, nodes: [{ id: "a", title: "설계", agent: "claude" }, { id: "u", title: "확인", agent: "user" }], edges: [{ from: "a", to: "u", loop: false }] } as unknown as Workflow;

let bots: Bot[];
let rooms: Room[];
let logs: Record<string, Message[]>;
let errors: string[];
let chat: Chat;
const sent = (name: string) => fake.calls.filter(([n]) => n === name).map(([, a]) => a);

type HarnessProps = { runs?: WorkflowRun[]; onStartFlow?: (s: FlowStart) => Promise<void>; creating?: boolean; flowEnabled?: boolean };
function Harness({ runs = [], onStartFlow = async () => {}, creating, flowEnabled = true }: HarnessProps) {
  chat = useChat(true, (e) => errors.push(e));
  return (
    <>
      <nav><ChatSidebar chat={chat} waiting={[]} turns={[]} onOpenSession={() => {}} onOpenRun={() => {}} onNewRoom={() => {}} onFind={() => {}} /></nav>
      <main><ChatMain chat={chat} hidden={false} projects={projects} runs={runs} flowEnabled={flowEnabled} onNewRoom={() => {}} onStartFlow={onStartFlow} /></main>
      {creating && <NewRoom chat={chat} onClose={() => {}} />}
    </>
  );
}
const show = async (props: HarnessProps = {}) => {
  const view = render(<Harness {...props} />);
  await waitFor(() => expect(chat.ready).toBe(true));
  await waitFor(() => expect(!chat.room || chat.log.loaded).toBe(true));
  return view;
};
const emit = (change: Change) => act(async () => fake.emit(change));
const openPanel = async (tab: string) => {
  fireEvent.click(screen.getByRole("button", { name: "대화방 설정" }));
  fireEvent.click(screen.getByRole("tab", { name: tab }));
};
const box = () => screen.getByRole<HTMLTextAreaElement>("textbox", { name: "메시지" });
const type = (text: string) => {
  fireEvent.change(box(), { target: { value: text, selectionStart: text.length } });
  box().setSelectionRange(text.length, text.length);
  fireEvent.select(box());
};

beforeEach(() => {
  HTMLDialogElement.prototype.showModal = function () { this.open = true; };
  HTMLDialogElement.prototype.close = function () { this.open = false; };
  bots = [bot("b1", "기획이"), bot("b2", "구현이", { agent: "codex", permission: "read" })];
  rooms = [room("r1", "결제 팀", ["b1", "b2"])];
  logs = { r1: [message(1, "user", "안녕"), message(2, "bot", "@구현이 부탁해요", { from: "b1", name: "기획이", agent: "claude" })] };
  errors = [];
  fake.calls.length = 0;
  fake.on = {
    chat_state: () => structuredClone({ bots, rooms }),
    chat_agents: () => [{ agent: "claude", installed: true }, { agent: "codex", installed: false }],
    chat_messages: ({ room }: { room: string }) => ({ messages: logs[room] ?? [], more: false }),
    chat_bot_save: ({ bot: b }: { bot: Bot }) => {
      const saved = { ...b, id: b.id || "b9" };
      bots = [...bots.filter((x) => x.id !== saved.id), saved];
      return saved;
    },
    agent_options: () => ({ claude: { models: [], skills: [{ name: "review" }], accounts: [] }, codex: { models: [], skills: [] }, warnings: [] }),
    workflow_list: () => [wf],
  };
});
afterEach(cleanup);

test("대화를 보여 주고 부른 이름을 알아보며, 읽은 것으로 알린다", async () => {
  rooms = [room("r1", "결제 팀", ["b1", "b2"], { unread: 1 })];
  await show();
  expect(within(screen.getByRole("log")).getByText("@구현이").className).toBe("chat-at");
  await waitFor(() => expect(sent("chat_read")[0]).toEqual({ room: "r1", seq: 2 }));
});

test("봇의 답에 든 HTML은 글자로만 보인다", async () => {
  logs.r1 = [message(1, "bot", "<img src=x onerror=alert(1)>\n```js\n<b>1</b>\n```\n끝", { from: "b1", name: "기획이" })];
  await show();
  const log = screen.getByRole("log");
  expect(log.querySelector("img, .chat-bub b")).toBeNull();
  expect(log.querySelector(".chat-code")!.textContent).toBe("<b>1</b>");
});

test("Enter로 보내고, 조합 중이거나 Shift를 누르면 보내지 않으며, 실패하면 쓴 글이 남는다", async () => {
  await show();
  type("해 줘");
  fireEvent.keyDown(box(), { key: "Enter", isComposing: true });
  fireEvent.keyDown(box(), { key: "Enter", shiftKey: true });
  expect(sent("chat_send")).toEqual([]);
  fake.on.chat_send = () => { throw "보내지 못했어요"; };
  await act(async () => void fireEvent.keyDown(box(), { key: "Enter" }));
  expect(errors).toEqual(["보내지 못했어요"]);
  expect(box().value).toBe("해 줘");
  fake.on.chat_send = () => message(3, "user", "해 줘");
  await act(async () => void fireEvent.keyDown(box(), { key: "Enter" }));
  expect(sent("chat_send")).toEqual([{ room: "r1", text: "해 줘" }, { room: "r1", text: "해 줘" }]);
  expect(box().value).toBe("");
});

test("방을 열거나 다른 방으로 옮기면 바로 쓸 수 있게 메시지 칸에 초점이 간다", async () => {
  rooms = [room("r1", "결제 팀", ["b1", "b2"]), room("r2", "화면 팀", ["b1"])];
  await show();
  await waitFor(() => expect(document.activeElement).toBe(box()));
  box().blur();
  const first = box().placeholder;
  act(() => chat.go({ at: "room", id: first.startsWith("화면 팀") ? "r1" : "r2" }));
  await waitFor(() => expect(box().placeholder).not.toBe(first));
  expect(document.activeElement).toBe(box());
});

test("창이 열린 채 방이 나타나면 창이 닫힌 뒤에 초점을 준다", async () => {
  const modal = document.body.appendChild(document.createElement("dialog"));
  modal.setAttribute("open", "");
  await show();
  box().blur(); // jsdom은 창 뒤로도 초점을 준다
  modal.remove();
  modal.dispatchEvent(new Event("close"));
  expect(document.activeElement).toBe(box());
});

test("방향키로 탭을 옮겨 왔으면 초점을 탭에 둔다", async () => {
  const tab = document.body.appendChild(document.createElement("button"));
  tab.setAttribute("role", "tab");
  tab.focus();
  // jsdom은 초점을 키보드로 옮겼는지 모르므로 브라우저의 답을 흉내 낸다.
  vi.spyOn(tab, "matches").mockImplementation((selector) => selector === '[role="tab"]:focus-visible');
  await show();
  expect(document.activeElement).toBe(tab);
  tab.remove();
});

test("@를 치면 봇을 골라 넣는다", async () => {
  await show();
  type("먼저 @구");
  expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual(["구구현이Codex"]);
  fireEvent.keyDown(box(), { key: "Enter" });
  expect(box().value).toBe("먼저 @구현이 ");
  expect(sent("chat_send")).toEqual([]);
  type("@");
  expect(screen.getAllByRole("option")).toHaveLength(3); // 봇 둘과 모두
  fireEvent.keyDown(box(), { key: "Escape" });
  expect(screen.queryAllByRole("option")).toHaveLength(0);
});

test("방을 옮겼다 돌아와도 쓰던 글이 남는다", async () => {
  rooms = [...rooms, room("r2", "회의록", ["b1"])];
  await show();
  fireEvent.click(screen.getByRole("button", { name: /^결제 팀/ }));
  type("쓰던 글");
  fireEvent.click(screen.getByRole("button", { name: /^회의록/ }));
  expect(box().value).toBe("");
  fireEvent.click(screen.getByRole("button", { name: /^결제 팀/ }));
  expect(box().value).toBe("쓰던 글");
});

test("새 글과 답하는 중 표시가 바로 나타난다", async () => {
  await show();
  rooms = [room("r1", "결제 팀", ["b1", "b2"], { live: { bot: "b2", since: 1, note: "파일을 읽고 있어요", waitingFolder: false, count: 2, total: 6 } })];
  await emit({ type: "message", room: "r1", message: message(3, "note", "안내예요") });
  expect(screen.getByText("안내예요")).toBeTruthy();
  await waitFor(() => expect(screen.getByText("파일을 읽고 있어요")).toBeTruthy());
  expect(document.querySelector(".chat-run")!.textContent).toContain("구현이 차례, 봇끼리 2/6번");
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "멈추기" })));
  expect(sent("chat_stop")).toEqual([{ room: "r1" }]);
});

test("허락 카드는 명령을 다 보여 주고, 짧은 명령만 왼쪽에서 허용할 수 있다", async () => {
  const short = message(3, "ask", "이 명령을 Bash로 실행하려고 해요.", { from: "b1", name: "기획이", code: "npm test", state: "waiting" });
  const long = { ...short, seq: 4, code: "npm test\nrm -rf dist" };
  rooms = [room("r1", "결제 팀", ["b1"], { asks: [short, long] })];
  logs.r1 = [short, long];
  await show();
  expect(screen.getByRole("log").textContent).toContain("rm -rf dist");
  const need = screen.getByRole("region", { name: "확인 필요 2" });
  expect(within(need).getAllByRole("button", { name: /허용/ })).toHaveLength(1);
  await act(async () => void fireEvent.click(within(need).getByRole("button", { name: /허용/ })));
  await act(async () => void fireEvent.click(within(screen.getByRole("log")).getAllByRole("button", { name: "거절" })[1]));
  expect(sent("chat_answer")).toEqual([{ room: "r1", seq: 3, allow: true }, { room: "r1", seq: 4, allow: false }]);
});

test("다시 시도, 더 하기, 확인하고 마치기", async () => {
  logs.r1 = [
    message(1, "fail", "한도예요", { from: "b1", name: "기획이", state: "waiting" }),
    message(2, "limit", "멈췄어요", { state: "waiting" }),
    message(3, "confirm", "3단계 차례예요", { state: "waiting", code: "3:1:1" }),
    message(4, "confirm", "지난 확인", { state: "done", code: "2:1:1" }),
  ];
  await show();
  for (const name of ["다시 시도", "6번 더 하기", "확인하고 마치기"]) await act(async () => void fireEvent.click(screen.getByRole("button", { name })));
  expect(sent("chat_retry")).toEqual([{ room: "r1", seq: 1 }]);
  expect(sent("chat_continue")).toEqual([{ room: "r1", seq: 2, more: true }]);
  expect(sent("chat_confirm")).toEqual([{ room: "r1", seq: 3 }]);
});

test("새 봇: 이름이 틀리면 저장하지 않고, 설치되지 않은 에이전트와 맞지 않는 권한은 고를 수 없다", async () => {
  await show();
  fireEvent.click(screen.getByRole("button", { name: "새 봇" }));
  await waitFor(() => expect(screen.getByRole<HTMLInputElement>("radio", { name: /Codex/ }).disabled).toBe(true));
  fireEvent.change(screen.getByLabelText("이름"), { target: { value: "기획이" } });
  fireEvent.click(screen.getByRole("button", { name: "봇 만들기" }));
  expect(screen.getByText("같은 이름의 봇이 있어요.")).toBeTruthy();
  expect(sent("chat_bot_save")).toEqual([]);
  fireEvent.change(screen.getByLabelText("작업 폴더"), { target: { value: "" } });
  expect(screen.getByRole<HTMLInputElement>("radio", { name: /물어보고 하기/ }).disabled).toBe(true);
  expect(screen.getByRole<HTMLInputElement>("radio", { name: /읽기만/ }).checked).toBe(true);
  fireEvent.change(screen.getByLabelText("이름"), { target: { value: "문서지기" } });
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "봇 만들기" })));
  expect(sent("chat_bot_save")[0].bot).toMatchObject({ id: "", name: "문서지기", folder: "", permission: "read" });
  await waitFor(() => expect(screen.getByRole("heading", { name: "문서지기" })).toBeTruthy());
  expect(screen.getByText("봇을 만들었어요")).toBeTruthy();
  fireEvent.change(screen.getByLabelText("지침"), { target: { value: "짧게" } });
  expect(screen.queryByText("봇을 만들었어요")).toBeNull();
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "저장" })));
  expect(await screen.findByText("저장했어요")).toBeTruthy();
});

test("저장하지 않은 봇 설정이 있으면 옮기기 전에 묻는다", async () => {
  await show();
  fireEvent.click(screen.getByTitle("기획이 설정"));
  fireEvent.change(screen.getByLabelText("지침"), { target: { value: "짧게" } });
  fireEvent.click(screen.getByRole("button", { name: /^결제 팀/ }));
  expect(screen.getByLabelText<HTMLTextAreaElement>("지침").value).toBe("짧게");
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "버리고 이동" })));
  expect(screen.getByRole("log")).toBeTruthy();
  expect(chat.dirty).toBe(false);
});

test("복제한 봇은 겹치지 않는 이름을 받고, 지운 봇은 목록으로 돌아간다", async () => {
  await show();
  fireEvent.click(screen.getByTitle("기획이 설정"));
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "복제" })));
  expect(sent("chat_bot_save")[0].bot).toMatchObject({ id: "", name: "기획이2" });
  await waitFor(() => expect(screen.getByRole("heading", { name: "기획이2" })).toBeTruthy());
  expect(screen.getByText("복제했어요")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "삭제" }));
  await act(async () => void fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "삭제" })));
  expect(sent("chat_bot_delete")).toEqual([{ bot: "b9" }]);
  expect(screen.getByRole("log")).toBeTruthy();
});

test("1:1 대화의 제목 옆 글은 봇을 지운 뒤에도 조사가 맞는다", async () => {
  rooms = [room("r5", "기획이", ["b1"], { direct: true })];
  const view = await show();
  expect(screen.getByText("Claude Code와 1:1")).toBeTruthy();
  view.unmount();
  bots = [];
  await show();
  expect(screen.getByText("지운 봇과 1:1")).toBeTruthy();
});

test("봇 저장이 실패하면 초점을 있던 칸으로 돌려준다", async () => {
  await show();
  fireEvent.click(screen.getByTitle("기획이 설정"));
  const name = await screen.findByLabelText<HTMLInputElement>("이름");
  name.focus();
  fireEvent.change(name, { target: { value: "새이름" } });
  fake.on.chat_bot_save = () => {
    // jsdom은 `inert`로 초점이 빠지는 것을 흉내 내지 않는다.
    name.blur();
    throw "저장하지 못했어요";
  };
  await act(async () => void fireEvent.submit(name.form!));
  expect(screen.getByText("저장하지 못했어요")).toBeTruthy();
  expect(document.activeElement).toBe(name);
});

test("새 대화방은 이름과 봇이 있어야 만든다", async () => {
  const { rerender } = await show();
  rerender(<Harness creating />);
  const dialog = screen.getByRole("dialog");
  await act(async () => void fireEvent.click(within(dialog).getByRole("button", { name: "만들기" })));
  expect(dialog.textContent).toContain("방 이름을 적어 주세요");
  fireEvent.change(within(dialog).getByLabelText("방 이름"), { target: { value: " 장바구니 " } });
  fake.on.chat_room_save = () => "r9";
  await act(async () => void fireEvent.click(within(dialog).getByRole("button", { name: "만들기" })));
  expect(sent("chat_room_save")[0].room).toEqual({ name: "장바구니", bots: ["b1", "b2"], mode: "call", limit: 6 });
});

test("방 설정: 방식·대표·내보내기·초대를 바로 저장한다", async () => {
  bots = [...bots, bot("b3", "문서지기")];
  await show();
  await openPanel("봇");
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "대표로" })));
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "구현이 내보내기" })));
  fireEvent.click(screen.getByRole("button", { name: "봇 초대" }));
  const dialog = screen.getByRole("dialog");
  fireEvent.click(within(dialog).getByRole("checkbox", { name: /문서지기/ }));
  await act(async () => void fireEvent.click(within(dialog).getByRole("button", { name: "초대하기" })));
  fireEvent.click(screen.getByRole("tab", { name: "방식" }));
  await act(async () => void fireEvent.click(screen.getByRole("radio", { name: /차례대로/ })));
  const saved = sent("chat_room_save").map((a) => a.room as Room);
  expect(saved.map((r) => r.bots)).toEqual([["b2", "b1"], ["b1"], ["b1", "b2", "b3"], ["b1", "b2"]]);
  expect(saved[3].mode).toBe("turn");
});

test("워크플로: 연결하고 담당을 정해 대화로 시작한다", async () => {
  rooms = [room("r1", "결제 팀", ["b1", "b2"], { flow: { workflowId: "w1", owners: { a: "b2" }, notify: true, confirm: true } })];
  const onStartFlow = vi.fn(async () => {});
  await show({ onStartFlow });
  await openPanel("워크플로");
  await waitFor(() => expect(screen.getByLabelText<HTMLSelectElement>("설계 담당").value).toBe("b2"));
  await act(async () => void fireEvent.change(screen.getByLabelText("설계 담당"), { target: { value: "b1" } }));
  expect((sent("chat_room_save")[0].room as Room).flow).toEqual({ workflowId: "w1", owners: { a: "b1" }, notify: true, confirm: true });
  expect(screen.getByLabelText<HTMLTextAreaElement>("첫 단계에 전할 내용").value).toBe("나: 안녕\n기획이: @구현이 부탁해요");
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "이 대화로 시작" })));
  expect(onStartFlow).toHaveBeenCalledWith(expect.objectContaining({ projectId: "p1", owners: { a: "b2" }, request: "나: 안녕\n기획이: @구현이 부탁해요" }));
});

test("고른 글만 워크플로로 보낼 수 있고, 진행 중이면 단계 상태를 보인다", async () => {
  rooms = [room("r1", "결제 팀", ["b1", "b2"], { runKey: "s:1", flow: { workflowId: "w1", owners: {}, notify: true, confirm: true } })];
  const { rerender } = await show();
  fireEvent.click(within(screen.getByRole("log")).getAllByRole("button", { name: "워크플로로 보내기" })[0]);
  await waitFor(() => expect(screen.getByLabelText<HTMLTextAreaElement>("첫 단계에 전할 내용").value).toBe("안녕"));
  const run = { key: "s:1", workflowId: "w1", workflow: wf, projectId: "p1", nodeState: { a: "done" }, round: 1, hold: false, sessions: ["s1"] } as unknown as WorkflowRun;
  rerender(<Harness runs={[run]} />);
  expect([...document.querySelectorAll(".chat-steps li")].map((l) => l.className)).toEqual(["done", "wait"]);
  expect(screen.queryByRole("button", { name: "이 대화로 시작" })).toBeNull();
});

test("워크플로를 꺼 두면 연결할 수 없다고 알린다", async () => {
  await show({ flowEnabled: false });
  await openPanel("워크플로");
  expect(screen.getByRole("tabpanel").textContent).toContain("켜면");
});

test("봇도 방도 없으면 첫 봇 만들기를 권한다", async () => {
  bots = [];
  rooms = [];
  await show();
  fireEvent.click(screen.getByRole("button", { name: "첫 봇 만들기" }));
  expect(screen.getByRole("heading", { name: "새 봇 만들기" })).toBeTruthy();
  expect(document.activeElement).toBe(screen.getByLabelText("이름"));
});

test("보고 있는 방은 다른 방에 새 글이 와도 바뀌지 않고, 봇 설정을 닫으면 그 방으로 돌아온다", async () => {
  const at = (n: number) => message(1, "user", "글", { at: n });
  rooms = [room("r1", "결제 팀", ["b1"], { last: at(20) }), room("r2", "회의록", ["b1"], { last: at(10) })];
  await show();
  expect(chat.room?.id).toBe("r1");
  rooms = [rooms[0], { ...rooms[1], last: at(30) }];
  await emit({ type: "lists" });
  expect(chat.rooms[1].last?.at).toBe(30);
  expect(chat.room?.id).toBe("r1");
  fireEvent.click(screen.getByTitle("기획이 설정"));
  fireEvent.click(screen.getByRole("button", { name: "닫기" }));
  expect(chat.room?.id).toBe("r1");
});

test("허용을 두 번 눌러도 다음 명령까지 허용하지 않는다", async () => {
  const ask = (seq: number) => message(seq, "ask", "실행", { from: "b1", name: "기획이", code: `run ${seq}`, state: "waiting" });
  rooms = [room("r1", "결제 팀", ["b1"], { asks: [ask(3), ask(4)] })];
  await show();
  const allow = () => within(screen.getByRole("region", { name: /확인 필요/ })).getAllByRole<HTMLButtonElement>("button", { name: /허용/ });
  fake.on.chat_answer = () => { rooms = [{ ...rooms[0], asks: rooms[0].asks.slice(1) }]; return null; };
  await act(async () => {
    fireEvent.click(allow()[0], { detail: 1 });
  });
  await waitFor(() => expect(allow()).toHaveLength(1));
  await act(async () => void fireEvent.click(allow()[0], { detail: 2 }));
  expect(sent("chat_answer")).toEqual([{ room: "r1", seq: 3, allow: true }]);
});

test("방 설정을 빨리 이어 바꿔도 앞의 변경이 남는다", async () => {
  fake.on.chat_room_save = ({ room: r }: { room: Room }) => { rooms = rooms.map((x) => (x.id === r.id ? { ...x, ...r } : x)); return r.id; };
  await show();
  await openPanel("방식");
  await act(async () => {
    fireEvent.change(screen.getByLabelText("방 이름"), { target: { value: "새 이름" } });
    fireEvent.blur(screen.getByLabelText("방 이름"));
    fireEvent.click(screen.getByRole("radio", { name: /자유롭게/ }));
  });
  await waitFor(() => expect(sent("chat_room_save")).toHaveLength(2));
  expect(rooms[0]).toMatchObject({ name: "새 이름", mode: "free" });
});

test("워크플로를 시작하는 동안 옮겨도 다시 시작할 수 없고, 실패 이유가 남는다", async () => {
  rooms = [room("r1", "결제 팀", ["b1"], { flow: { workflowId: "w1", owners: {}, notify: true, confirm: true } })];
  let stop: (e: Error) => void = () => {};
  const onStartFlow = vi.fn(() => new Promise<void>((_, reject) => (stop = reject)));
  await show({ onStartFlow });
  await openPanel("워크플로");
  await waitFor(() => screen.getByRole("button", { name: "이 대화로 시작" }));
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "이 대화로 시작" })));
  fireEvent.click(screen.getByRole("tab", { name: "봇" }));
  fireEvent.click(screen.getByRole("tab", { name: "워크플로" }));
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>("button", { name: "시작하는 중" }).disabled).toBe(true));
  await act(async () => stop(new Error("세션을 만들지 못했어요")));
  expect(screen.getByRole("alert").textContent).toBe("세션을 만들지 못했어요");
  expect(errors).toEqual(["세션을 만들지 못했어요"]);
});

test("대화를 읽지 못하면 다시 읽을 수 있다", async () => {
  const ok = fake.on.chat_messages;
  fake.on.chat_messages = () => { throw "읽지 못했어요"; };
  render(<Harness />);
  await waitFor(() => screen.getByRole("button", { name: "다시 읽기" }));
  expect(sent("chat_messages")).toHaveLength(1);
  fake.on.chat_messages = ok;
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "다시 읽기" })));
  expect(within(screen.getByRole("log")).getByText("안녕")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "다시 읽기" })).toBeNull();
});

test("처음에 읽지 못하면 없다고 하지 않고, 다시 읽으면 보인다", async () => {
  const state = fake.on.chat_state;
  fake.on.chat_state = () => Promise.reject("파일이 잠겨 있어요");
  render(<Harness />);
  fireEvent.click(await screen.findByRole("button", { name: "다시 읽기" }));
  expect(screen.getByText("파일이 잠겨 있어요")).toBeTruthy();
  expect(screen.queryByText("봇이 없어요.")).toBeNull();
  fake.on.chat_state = state;
  fireEvent.click(screen.getByRole("button", { name: "다시 읽기" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "다시 읽기" })).toBeNull());
  await screen.findByRole("textbox", { name: "메시지" });
});

test("글을 쓰는 동안에는 예시를 감춰 쓴 글이 바뀌지 않게 한다", async () => {
  await show();
  expect(document.querySelector(".chat-tips button")).toBeTruthy();
  type("쓰던 글");
  expect(document.querySelector(".chat-tips")).toBeNull();
});

test("보내는 동안에는 칸이 비고, 실패하면 그 사이 쓴 글 앞에 되돌린다", async () => {
  let fail = (_: string) => {};
  fake.on.chat_send = () => new Promise((_, no) => { fail = no; });
  await show();
  type("첫 글");
  fireEvent.click(screen.getByRole("button", { name: "보내기" }));
  expect(box().value).toBe("");
  type("다음 글");
  await waitFor(() => expect(sent("chat_send")).toHaveLength(1));
  await act(async () => fail("보내지 못했어요"));
  expect(box().value).toBe("첫 글\n다음 글");
  expect(errors).toEqual(["보내지 못했어요"]);
});

test("스킬 검색에서 Enter를 눌러도 봇이 저장되지 않는다", async () => {
  await show();
  await act(async () => chat.go({ at: "bot" }));
  fireEvent.change(screen.getByRole("textbox", { name: "이름" }), { target: { value: "새봇" } });
  const search = screen.getByRole("textbox", { name: "스킬 검색" });
  expect(fireEvent.keyDown(search, { key: "Enter" })).toBe(false); // 브라우저가 폼을 보내지 않는다
  expect(fireEvent.keyDown(screen.getByRole("textbox", { name: "이름" }), { key: "Enter" })).toBe(true);
});

test("끝난 진행이 있어도 다른 워크플로를 고르면 새 단계의 담당을 정할 수 있다", async () => {
  const other = { ...wf, id: "w2", name: "검토", nodes: [{ id: "x", title: "읽기", agent: "claude" }], edges: [] } as unknown as Workflow;
  fake.on.workflow_list = () => [wf, other];
  rooms = [room("r1", "결제 팀", ["b1", "b2"], { runKey: "s:1", flow: { workflowId: "w2", owners: {}, notify: true, confirm: true } })];
  const run = { key: "s:1", workflow: wf, nodeState: { a: "done", u: "done" }, round: 1, startedAt: "t", sessions: ["1"] } as unknown as WorkflowRun;
  await show({ runs: [run] });
  await openPanel("워크플로");
  const owner = await screen.findByRole<HTMLSelectElement>("combobox", { name: "읽기 담당" });
  expect(owner.disabled).toBe(false);
  expect(screen.queryByText("설계")).toBeNull();
});

test("이전 대화를 못 읽으면 단추가 남아 다시 누를 수 있다", async () => {
  fake.on.chat_messages = ({ before }: { before?: number | null }) => (before ? Promise.reject("읽지 못했어요") : { messages: logs.r1, more: true });
  await show();
  fireEvent.click(screen.getByRole("button", { name: /이전 대화/ }));
  await waitFor(() => expect(errors).toEqual(["읽지 못했어요"]));
  expect(screen.getByRole("button", { name: /이전 대화/ })).toBeTruthy();
  expect(chat.log.failed).toBeFalsy();
});

test("설정을 닫으면 초점이 설정 단추로 돌아간다", async () => {
  await show();
  await openPanel("봇");
  fireEvent.click(screen.getByRole("button", { name: "대화방 설정 닫기" }));
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "대화방 설정" }));
});

test("보내는 동안 방을 옮겼다 돌아와도, 못 보낸 글이 새로 쓴 글과 함께 남는다", async () => {
  let fail = (_: string) => {};
  fake.on.chat_send = () => new Promise((_, no) => { fail = no; });
  rooms = [room("r1", "결제 팀", ["b1", "b2"]), room("r2", "다른 방", ["b1", "b2"])];
  await show();
  await act(async () => chat.go({ at: "room", id: "r1" }));
  type("첫 글");
  fireEvent.click(screen.getByRole("button", { name: "보내기" }));
  await act(async () => chat.go({ at: "room", id: "r2" }));
  await act(async () => chat.go({ at: "room", id: "r1" }));
  type("새 글");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "보내기" }).disabled).toBe(true);
  await act(async () => fail("보내지 못했어요"));
  expect(box().value).toBe("첫 글\n새 글");
});

const keepRooms = () => { fake.on.chat_room_save = ({ room: r }: { room: Room }) => { rooms = rooms.map((x) => (x.id === r.id ? { ...x, ...r } : x)); return r.id; }; };

test("Shift+Tab으로 작업 모드를 돌리고, 버튼으로도 고른다", async () => {
  keepRooms();
  await show();
  for (const want of ["ask", "edit", "plan", "auto", null]) {
    fireEvent.keyDown(box(), { key: "Tab", shiftKey: true });
    await waitFor(() => expect(rooms[0].access).toBe(want));
  }
  fireEvent.click(screen.getByRole("button", { name: "작업 모드: 봇 설정대로" }));
  await act(async () => void fireEvent.click(screen.getByRole("menuitemradio", { name: /^자동/ })));
  expect(await screen.findByRole("button", { name: "작업 모드: 자동" })).toBeTruthy();
  // 빨리 두 번 눌러도 두 칸 간다.
  await act(async () => { fireEvent.keyDown(box(), { key: "Tab", shiftKey: true }); fireEvent.keyDown(box(), { key: "Tab", shiftKey: true }); });
  await waitFor(() => expect(rooms[0].access).toBe("ask"));
});

test("봇이 모두 읽기만이면 작업 모드가 없고 Shift+Tab은 원래대로 움직인다", async () => {
  bots = bots.map((b) => ({ ...b, permission: "read" }));
  await show();
  expect(screen.queryByRole("button", { name: /작업 모드/ })).toBeNull();
  expect(fireEvent.keyDown(box(), { key: "Tab", shiftKey: true })).toBe(true);
  expect(sent("chat_room_save")).toEqual([]);
});

test("목록의 메뉴에서 대화방 이름을 바꾸고 지운다. 다른 방을 지워도 보던 방에 남는다", async () => {
  keepRooms();
  rooms = [room("r1", "결제 팀", ["b1"]), room("r2", "다른 방", ["b1"]), room("d1", "기획이", ["b1"], { direct: true })];
  await show();
  await act(async () => chat.go({ at: "room", id: "r1" }));
  fireEvent.click(screen.getByRole("button", { name: "대화방 메뉴: 다른 방" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "이름 바꾸기" }));
  fireEvent.change(screen.getByLabelText("방 이름"), { target: { value: " 새 이름 " } });
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "저장" })));
  await waitFor(() => expect(rooms[1].name).toBe("새 이름"));
  fireEvent.contextMenu(await screen.findByRole("button", { name: /^새 이름/ }));
  fireEvent.click(screen.getByRole("menuitem", { name: "대화방 삭제" }));
  fake.on.chat_room_delete = ({ room: id }: { room: string }) => { rooms = rooms.filter((r) => r.id !== id); };
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "삭제" })));
  await waitFor(() => expect(screen.queryByText("새 이름")).toBeNull());
  expect(chat.room?.id).toBe("r1");
  fireEvent.click(screen.getByRole("button", { name: "대화방 메뉴: 기획이" }));
  expect(screen.queryByRole("menuitem", { name: "이름 바꾸기" })).toBeNull();
});

test("모드를 바꾸자마자 보내도 저장이 끝난 뒤에 보낸다", async () => {
  let done = () => {};
  fake.on.chat_room_save = () => new Promise<string>((ok) => { done = () => ok("r1"); });
  await show();
  type("부탁해요");
  fireEvent.keyDown(box(), { key: "Tab", shiftKey: true });
  await waitFor(() => expect(sent("chat_room_save")).toHaveLength(1));
  await act(async () => void fireEvent.keyDown(box(), { key: "Enter" }));
  expect(sent("chat_send")).toEqual([]);
  await act(async () => done());
  await waitFor(() => expect(sent("chat_send")).toHaveLength(1));
});
