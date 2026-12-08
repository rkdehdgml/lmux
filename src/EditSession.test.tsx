// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type React from "react";
import { afterEach, expect, test, vi } from "vitest";
import type { ClaudeSwitchInfo, SessionRecord } from "./api";
import { EditSession } from "./EditSession";
import { Sidebar } from "./Sidebar";

HTMLDialogElement.prototype.showModal = function () { this.setAttribute("open", ""); };
HTMLDialogElement.prototype.close = function () { this.removeAttribute("open"); };
afterEach(cleanup);

const info = (scope: string, current: string | null, saved: string[]): ClaudeSwitchInfo => ({
  scope, current, saved, pending: null, sessions: 0, switching: false, waiting: 0,
});
const infos = [info("default", "me@x.com", ["me@x.com", "work@x.com"])];
const sess = (o: Partial<SessionRecord> = {}): SessionRecord => ({
  id: "s1", projectId: "p1", name: "첫째", shell: "pwsh", agent: "claude", customCommand: "", ...o,
});

function open(session = sess()) {
  const onSave = vi.fn().mockResolvedValue(undefined);
  const onClose = vi.fn();
  render(<EditSession session={session} infos={infos} onSave={onSave} onClose={onClose} />);
  return { onSave, onClose };
}

test("현재 값으로 채워지고 바뀐 게 없으면 '저장'이다(다시 시작 아님)", () => {
  open(sess({ name: "작업", account: "work@x.com" }));
  expect((screen.getByLabelText("세션 이름") as HTMLInputElement).value).toBe("작업");
  expect((screen.getByLabelText("에이전트") as HTMLSelectElement).value).toBe("claude");
  expect((screen.getByLabelText("계정") as HTMLSelectElement).value).toBe("work@x.com");
  expect(screen.getByRole("button", { name: "저장" })).toBeTruthy();
});

test("이름만 바꿔 저장하면 에이전트·계정은 그대로 넘긴다", async () => {
  const { onSave, onClose } = open(sess({ account: "work@x.com" }));
  fireEvent.change(screen.getByLabelText("세션 이름"), { target: { value: "새 이름" } });
  fireEvent.click(screen.getByRole("button", { name: "저장" }));
  await waitFor(() => expect(onClose).toHaveBeenCalled());
  expect(onSave).toHaveBeenCalledWith({ name: "새 이름", agent: "claude", customCommand: "", account: "work@x.com" });
});

test("에이전트를 Codex로 바꾸면 계정 선택이 사라지고 계정은 null, 단추는 '저장하고 다시 시작'", async () => {
  const { onSave } = open(sess({ account: "work@x.com" }));
  fireEvent.change(screen.getByLabelText("에이전트"), { target: { value: "codex" } });
  expect(screen.queryByLabelText("계정")).toBeNull();
  expect(screen.getByText(/이전 대화는 이어받지 못해요/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "저장하고 다시 시작" }));
  await waitFor(() => expect(onSave).toHaveBeenCalled());
  expect(onSave).toHaveBeenCalledWith({ name: "첫째", agent: "codex", customCommand: "", account: null });
});

test("직접 입력은 명령칸이 나오고 명령을 넘긴다", async () => {
  const { onSave } = open(sess({ agent: "none" }));
  fireEvent.change(screen.getByLabelText("에이전트"), { target: { value: "custom" } });
  fireEvent.change(screen.getByLabelText("실행할 명령"), { target: { value: "aider" } });
  fireEvent.click(screen.getByRole("button", { name: "저장하고 다시 시작" }));
  await waitFor(() => expect(onSave).toHaveBeenCalled());
  expect(onSave).toHaveBeenCalledWith({ name: "첫째", agent: "custom", customCommand: "aider", account: null });
});

test("저장이 거절되면 창을 닫지 않는다", async () => {
  const onSave = vi.fn().mockRejectedValue("거절");
  const onClose = vi.fn();
  render(<EditSession session={sess()} infos={infos} onSave={onSave} onClose={onClose} />);
  fireEvent.click(screen.getByRole("button", { name: "저장" }));
  await waitFor(() => expect(onSave).toHaveBeenCalled());
  expect(onClose).not.toHaveBeenCalled();
});

test("사이드바: onEditSession이 있으면 세션 연필이 수정 창을 열고 이름 입력은 열리지 않는다", () => {
  const onEditSession = vi.fn();
  const session = sess();
  render(
    <Sidebar
      {...(({
        state: { projects: [{ id: "p1", name: "알파", path: "C:\\a", kind: "git", defaultShell: "pwsh", defaultAgent: "claude", worktree: false }], sessions: [session], layout: null, savedLayouts: [] },
        runs: {}, hooks: {}, shells: [], visible: [], places: {}, selected: undefined, onEditSession,
        onRenameProject: vi.fn(), onRenameSession: vi.fn(), onSelect: vi.fn(), onDeleteSession: vi.fn(),
        onDragStart: () => () => {},
      }) as unknown as React.ComponentProps<typeof Sidebar>)}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "첫째 이름 바꾸기" }));
  expect(onEditSession).toHaveBeenCalledWith(expect.objectContaining({ id: "s1" }));
  expect(screen.queryByRole("textbox")).toBeNull();
});
