// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { AccountRestart } from "./AccountRestart";
import type { ClaudeSwitchInfo, SessionRecord, StoredState } from "./api";
import { NewSession } from "./NewSession";
import { Sidebar } from "./Sidebar";
import { accountChoices } from "./sessionAccounts";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
HTMLDialogElement.prototype.showModal = function () { this.setAttribute("open", ""); };
HTMLDialogElement.prototype.close = function () { this.removeAttribute("open"); };
afterEach(() => {
  cleanup();
  invoke.mockReset();
});

const info = (scope: string, current: string | null, saved: string[]): ClaudeSwitchInfo => ({
  scope, current, saved, pending: null, sessions: 0, switching: false, waiting: 0,
});
const infos = [
  info("default", "Me@x.com", ["me@x.com", "Work@x.com"]),
  info("wsl:Ubuntu", "a@w.com", ["a@w.com", "b@w.com", "c@w.com"]),
];

test("선택지: 위치 키, 현재 로그인도 고정 선택지로, 소문자", () => {
  expect(accountChoices(infos, "pwsh")).toEqual({ current: "me@x.com", options: ["me@x.com", "work@x.com"], hasOther: true });
  expect(accountChoices(infos, "wsl:Ubuntu")).toEqual({ current: "a@w.com", options: ["a@w.com", "b@w.com", "c@w.com"], hasOther: true });
  expect(accountChoices(infos, "wsl:Debian").options).toEqual([]);
  expect(accountChoices([], "pwsh").current).toBeNull();
});

const sess = (o: Partial<SessionRecord> = {}): SessionRecord => ({
  id: "s1", projectId: "p1", name: "첫째", shell: "pwsh", agent: "claude", customCommand: "", ...o,
});
const state: StoredState = {
  projects: [{ id: "p1", name: "알파", path: "C:\\a", kind: "git", defaultShell: "pwsh", defaultAgent: "claude", worktree: false }],
  sessions: [], layout: null, savedLayouts: [],
};

function newSession(list: ClaudeSwitchInfo[]) {
  invoke.mockImplementation((cmd: string) =>
    cmd === "claude_switch_list" ? Promise.resolve(list) : Promise.resolve({ id: "n", state }),
  );
  render(
    <NewSession state={state} runs={{}} shells={[{ id: "pwsh", name: "PowerShell" }]} shellsComplete onClose={() => {}} onCreated={() => {}} />,
  );
}

test("새 세션: 선택지가 없으면 계정 선택이 없다", async () => {
  newSession([info("default", "me@x.com", ["me@x.com"])]);
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("claude_switch_list"));
  expect(screen.queryByLabelText("계정")).toBeNull();
});

test("새 세션: 선택지가 있으면 보이고 account를 넘긴다", async () => {
  newSession(infos);
  const select = await screen.findByLabelText("계정");
  expect(screen.getByRole("option", { name: "기본 계정 따라가기(지금 me@x.com)" })).toBeTruthy();
  expect(screen.getByRole("option", { name: "me@x.com 고정(지금 기본 로그인)" })).toBeTruthy();
  fireEvent.change(select, { target: { value: "work@x.com" } });
  fireEvent.click(screen.getByText("세션 열기"));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("session_create", expect.objectContaining({ account: "work@x.com" })));
});

test("새 세션: 기본 계정이면 account를 보내지 않는다", async () => {
  newSession(infos);
  await screen.findByLabelText("계정");
  fireEvent.click(screen.getByText("세션 열기"));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("session_create", expect.anything()));
  const args = invoke.mock.calls.find((c) => c[0] === "session_create")![1];
  expect("account" in args).toBe(false);
});

function sidebar(session: SessionRecord, accountInfos: ClaudeSwitchInfo[]) {
  const onChangeAccount = vi.fn();
  render(
    <Sidebar
      state={{ ...state, sessions: [session] }}
      runs={{}} hooks={{}} shells={[]} visible={[]} places={{}}
      onDragStart={() => () => {}} onSelect={() => {}} onAddProject={() => {}} onNewSession={() => {}}
      onRemoveProject={() => {}} onDeleteSession={() => {}} onRenameProject={() => {}} onRenameSession={() => {}}
      onToggleWorktree={() => {}} accountInfos={accountInfos} onChangeAccount={onChangeAccount}
    />,
  );
  return onChangeAccount;
}
const LABEL = "첫째 계정 바꿔 다시 시작…";

test("메뉴 항목: Claude이고 선택지가 있을 때만", () => {
  const cb = sidebar(sess(), infos);
  fireEvent.click(screen.getByLabelText(LABEL));
  expect(cb).toHaveBeenCalledOnce();
  cleanup();
  sidebar(sess(), [info("default", "me@x.com", ["me@x.com"])]);
  expect(screen.queryByLabelText(LABEL)).toBeNull();
  cleanup();
  sidebar(sess({ agent: "codex" }), infos);
  expect(screen.queryByLabelText(LABEL)).toBeNull();
  cleanup();
  sidebar(sess({ account: "work@x.com" }), []); // 개별 계정이면 되돌릴 수 있게 보인다
  expect(screen.getByLabelText(LABEL)).toBeTruthy();
});

test("칩: account가 있으면 @ 앞부분을 보인다", () => {
  sidebar(sess({ account: "work@x.com" }), infos);
  expect(screen.getByText("work").getAttribute("title")).toBe("work@x.com");
  cleanup();
  sidebar(sess(), infos);
  expect(document.querySelector(".acct-chip")).toBeNull();
});

test("확인 창: 저장 뒤 다시 시작 순서, 오류면 창 유지", async () => {
  const order: string[] = [];
  const onSave = vi.fn(async (a: string | null) => { order.push(`save:${a}`); });
  const onRestart = vi.fn(() => { order.push("restart"); });
  const onClose = vi.fn();
  render(<AccountRestart session={sess()} infos={infos} onSave={onSave} onRestart={onRestart} onClose={onClose} />);
  fireEvent.change(screen.getByLabelText("계정"), { target: { value: "work@x.com" } });
  fireEvent.click(screen.getByText("다시 시작"));
  await waitFor(() => expect(onRestart).toHaveBeenCalled());
  expect(order).toEqual(["save:work@x.com", "restart"]);
  expect(onClose).toHaveBeenCalled();

  cleanup();
  const fail = vi.fn().mockRejectedValue("저장 실패");
  const restart2 = vi.fn();
  render(<AccountRestart session={sess()} infos={infos} onSave={fail} onRestart={restart2} onClose={() => {}} />);
  fireEvent.click(screen.getByText("다시 시작")); // 기본 계정 → null
  expect((await screen.findByRole("alert")).textContent).toContain("저장 실패");
  expect(fail).toHaveBeenCalledWith(null);
  expect(restart2).not.toHaveBeenCalled();
});
