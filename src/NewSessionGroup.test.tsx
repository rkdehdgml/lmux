// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { SessionRecord, StoredState } from "./api";
import { dropOnto, type Hit } from "./groups";
import { NewSession } from "./NewSession";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
HTMLDialogElement.prototype.showModal = function () { this.setAttribute("open", ""); };
HTMLDialogElement.prototype.close = function () { this.removeAttribute("open"); };
afterEach(() => {
  cleanup();
  invoke.mockReset();
});

const sess = (id: string, projectId = "p1"): SessionRecord => ({
  id, projectId, name: `이름${id}`, shell: "pwsh", agent: "claude", customCommand: "",
});
const project = (id: string) => ({
  id, name: id, path: `C:\\${id}`, kind: "git" as const, defaultShell: "pwsh", defaultAgent: "claude" as const, worktree: false,
});
const state: StoredState = {
  projects: [project("p1"), project("p2")],
  sessions: [sess("a"), sess("b"), sess("c"), sess("d"), sess("e"), sess("f"), ...["g", "h", "i", "j"].map((x) => sess(x)), sess("u"), sess("x", "p2")],
  groups: [
    { id: "g1", projectId: "p1", name: "묶음 1", members: ["a", "b"] },
    { id: "g2", projectId: "p1", name: "묶음 2", members: ["c", "d", "e", "f", "g", "h", "i", "j"] },
  ],
  layout: null, savedLayouts: [],
};

function open(onCreated: (c: unknown, hit?: Hit) => void) {
  invoke.mockImplementation((cmd: string) =>
    cmd === "claude_switch_list" ? Promise.resolve([]) : Promise.resolve({ id: "n", state }),
  );
  render(
    <NewSession state={state} runs={{}} shells={[{ id: "pwsh", name: "PowerShell" }]} shellsComplete projectId="p1"
      onClose={() => {}} onCreated={onCreated} />,
  );
}

test("묶음 선택지: 자리가 남은 같은 프로젝트 묶음과 묶이지 않은 세션만", () => {
  open(() => {});
  const names = screen.getAllByRole("option").map((o) => o.textContent);
  expect(names).toContain("묶지 않음");
  expect(names).toContain("묶음 1에 넣기 (3분할)");
  expect(names).toContain('"이름u"과(와) 새 묶음 만들기');
  expect(names.some((n) => n?.startsWith("묶음 2"))).toBe(false); // 8개로 가득 참
  expect(names.some((n) => n?.includes("이름a"))).toBe(false); // 이미 묶인 세션
  expect(names.some((n) => n?.includes("이름x"))).toBe(false); // 다른 프로젝트
});

test("고른 묶음 자리를 onCreated로 넘기고, 그 자리로 묶을 수 있다", async () => {
  const onCreated = vi.fn();
  open(onCreated);
  fireEvent.change(screen.getByLabelText("묶음"), { target: { value: "g:g1" } });
  fireEvent.click(screen.getByText("세션 열기"));
  await waitFor(() => expect(onCreated).toHaveBeenCalled());
  const hit = onCreated.mock.calls[0][1] as Hit;
  expect(hit).toEqual({ kind: "group", group: "g1" });
  const out = dropOnto(state.groups!, [...state.sessions, sess("n")], "n", hit, () => "new");
  expect(out && "groups" in out && out.groups.find((g) => g.id === "g1")?.members).toEqual(["a", "b", "n"]);
});

test("묶지 않음이면 자리를 넘기지 않는다", async () => {
  const onCreated = vi.fn();
  open(onCreated);
  fireEvent.click(screen.getByText("세션 열기"));
  await waitFor(() => expect(onCreated).toHaveBeenCalled());
  expect(onCreated.mock.calls[0][1]).toBeUndefined();
});

test("프로젝트를 바꾸면 고른 묶음을 지운다", async () => {
  const onCreated = vi.fn();
  open(onCreated);
  fireEvent.change(screen.getByLabelText("묶음"), { target: { value: "g:g1" } });
  fireEvent.change(screen.getByLabelText("프로젝트"), { target: { value: "p2" } });
  fireEvent.change(screen.getByLabelText("프로젝트"), { target: { value: "p1" } });
  expect((screen.getByLabelText("묶음") as HTMLSelectElement).value).toBe("");
  fireEvent.click(screen.getByText("세션 열기"));
  await waitFor(() => expect(onCreated).toHaveBeenCalled());
  expect(onCreated.mock.calls[0][1]).toBeUndefined();
});

function openWith(worktree: boolean, sessions: SessionRecord[]) {
  invoke.mockResolvedValue([]);
  const runs = Object.fromEntries(sessions.map((s) => [s.id, { started: { run: 1, osBuild: 1 } }])) as never;
  render(
    <NewSession state={{ ...state, projects: [{ ...project("p1"), worktree }], sessions, groups: [] }} runs={runs}
      shells={[{ id: "pwsh", name: "PowerShell" }]} shellsComplete projectId="p1" onClose={() => {}} onCreated={() => {}} />,
  );
}

test("worktree 프로젝트는 별도 작업 폴더라고 안내하고 같은 파일 경고를 띄우지 않는다", () => {
  openWith(true, [sess("a")]);
  expect(screen.getByText(/이 세션만의 작업 폴더/)).toBeTruthy();
  expect(screen.queryByText(/프로젝트 폴더에서 바로 작업해요/)).toBeNull();
  expect(screen.queryByText(/같은 파일을 함께 고치지 않게/)).toBeNull();
});

test("프로젝트 폴더를 함께 쓰는 세션만 경고한다", () => {
  openWith(false, [{ ...sess("a"), worktreePath: "C:/p1.worktrees/a" }, sess("b")]);
  expect(screen.getByText(/이미 "이름b" 세션이 실행 중/).textContent).not.toContain("외 1개");
});
