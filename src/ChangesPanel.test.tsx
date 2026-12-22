// @vitest-environment jsdom
import { vi, test, expect, afterEach } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";

import ChangesPanel from "./ChangesPanel";
import type { Project } from "./api";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn().mockResolvedValue({
    kind: "svn",
    revision: null,
    branch: null,
    files: [],
    addCount: 0,
    delCount: 0,
  }),
}));

afterEach(() => cleanup());

const proj: Project = {
  id: "p1",
  name: "web-portal",
  path: "C:/proj",
  kind: "svn",
  defaultShell: "pwsh",
  defaultAgent: "claude",
  worktree: false,
};

test("renders project name in header", () => {
  render(<ChangesPanel project={proj} sessions={[]} onClose={() => {}} />);
  expect(screen.getByText("변경 사항 · web-portal")).toBeTruthy();
});

test("shows loading state initially", () => {
  render(<ChangesPanel project={proj} sessions={[]} onClose={() => {}} />);
  expect(screen.getByRole("status")).toBeTruthy();
});

test("worktree 세션이 없으면 작업 폴더 선택을 보이지 않는다", () => {
  render(<ChangesPanel project={proj} sessions={[]} onClose={() => {}} />);
  expect(screen.queryByLabelText("작업 폴더")).toBeNull();
});

test("worktree 세션이 있으면 프로젝트 폴더와 세션 작업 폴더를 고를 수 있다", () => {
  const sessions = [
    { id: "s1", projectId: "p1", name: "첫째", shell: "pwsh", agent: "claude" as const, customCommand: "", worktreePath: "C:/proj.worktrees/s1" },
  ];
  render(<ChangesPanel project={{ ...proj, kind: "git", worktree: true }} sessions={sessions} onClose={() => {}} />);
  const select = screen.getByLabelText("작업 폴더") as HTMLSelectElement;
  expect([...select.options].map((o) => o.value)).toEqual(["C:/proj", "C:/proj.worktrees/s1"]);
});

// ---- 작업 폴더를 바꿀 때 이전 폴더의 선택·응답이 새 폴더에 섞이지 않아야 한다 ----

const file = (relPath: string) => ({ relPath, status: "modified", sessionIds: [], isConflict: false, additions: 1, deletions: 0 });
const summary = (...paths: string[]) => ({ kind: "git", revision: null, branch: "main", files: paths.map(file), addCount: 1, delCount: 0 });

const wtSessions = [
  { id: "s1", projectId: "p1", name: "첫째", shell: "pwsh", agent: "claude" as const, customCommand: "", worktreePath: "C:/proj.worktrees/s1" },
];
const gitProj: Project = { ...proj, kind: "git", worktree: true };

test("폴더를 바꾸면 이전 폴더의 선택은 사라지고 새 목록이 올 때까지 커밋할 수 없다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  const pending: Record<string, (v: unknown) => void> = {};
  (invoke as ReturnType<typeof vi.fn>).mockImplementation((cmd: string, args: { projectPath: string }) => {
    if (cmd === "get_changes") {
      if (args.projectPath === "C:/proj") return Promise.resolve(summary("a.txt"));
      return new Promise((resolve) => { pending[args.projectPath] = resolve; });
    }
    return Promise.resolve([]);
  });
  render(<ChangesPanel project={gitProj} sessions={wtSessions} onClose={() => {}} />);
  await screen.findByLabelText("a.txt 커밋에 포함");

  fireEvent.change(screen.getByLabelText("작업 폴더"), { target: { value: "C:/proj.worktrees/s1" } });
  expect(screen.queryByLabelText("a.txt 커밋에 포함")).toBeNull();
  expect((screen.getByRole("button", { name: /Git 커밋/ }) as HTMLButtonElement).disabled).toBe(true);

  await act(async () => pending["C:/proj.worktrees/s1"](summary("b.txt")));
  await screen.findByLabelText("b.txt 커밋에 포함");
  expect((screen.getByRole("button", { name: /Git 커밋/ }) as HTMLButtonElement).disabled).toBe(false);
});

test("늦게 도착한 이전 폴더의 응답은 버린다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  let lateB: (v: unknown) => void = () => {};
  (invoke as ReturnType<typeof vi.fn>).mockImplementation((cmd: string, args: { projectPath: string }) => {
    if (cmd === "get_changes") {
      if (args.projectPath === "C:/proj") return Promise.resolve(summary("a.txt"));
      return new Promise((resolve) => { lateB = resolve; });
    }
    return Promise.resolve([]);
  });
  render(<ChangesPanel project={gitProj} sessions={wtSessions} onClose={() => {}} />);
  await screen.findByLabelText("a.txt 커밋에 포함");
  const select = screen.getByLabelText("작업 폴더");
  fireEvent.change(select, { target: { value: "C:/proj.worktrees/s1" } });
  fireEvent.change(select, { target: { value: "C:/proj" } });
  await screen.findByLabelText("a.txt 커밋에 포함");
  await act(async () => lateB(summary("late.txt")));
  await waitFor(() => expect(screen.queryByLabelText("late.txt 커밋에 포함")).toBeNull());
  expect(screen.getByLabelText("a.txt 커밋에 포함")).toBeTruthy();
});

test("이전 폴더에서 시작한 커밋이 끝나도 지금 폴더의 화면을 되돌리지 않는다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  let finishCommit: (v: unknown) => void = () => {};
  const asked: string[] = [];
  (invoke as ReturnType<typeof vi.fn>).mockImplementation((cmd: string, args: { projectPath: string }) => {
    if (cmd === "get_changes") {
      asked.push(args.projectPath);
      return Promise.resolve(summary(args.projectPath === "C:/proj" ? "a.txt" : "b.txt"));
    }
    if (cmd === "git_commit_cmd") return new Promise((resolve) => { finishCommit = resolve; });
    return Promise.resolve([]);
  });
  vi.spyOn(window, "confirm").mockResolvedValue(true as never);
  render(<ChangesPanel project={gitProj} sessions={wtSessions} onClose={() => {}} />);
  await screen.findByLabelText("a.txt 커밋에 포함");
  fireEvent.change(screen.getByLabelText("커밋 메시지"), { target: { value: "msg" } });
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: /Git 커밋/ })); });

  fireEvent.change(screen.getByLabelText("작업 폴더"), { target: { value: "C:/proj.worktrees/s1" } });
  await screen.findByLabelText("b.txt 커밋에 포함");
  const before = asked.length;
  await act(async () => finishCommit("ok"));
  // 이전 폴더(A)의 커밋이 끝났다고 A를 다시 읽거나 화면을 A로 되돌리면 안 된다.
  expect(asked.slice(before)).not.toContain("C:/proj");
  expect(screen.getByLabelText("b.txt 커밋에 포함")).toBeTruthy();
  expect(screen.queryByLabelText("a.txt 커밋에 포함")).toBeNull();
});

test.each([
  ["git", /Git 커밋/],
  ["svn", /SVN 커밋/],
  ["svn", /svn revert/],
] as const)("확인을 취소하면 %s 작업(%s)을 실행하지 않는다", async (kind, button) => {
  const { invoke } = await import("@tauri-apps/api/core");
  const calls: string[] = [];
  (invoke as ReturnType<typeof vi.fn>).mockImplementation((cmd: string) => {
    calls.push(cmd);
    return Promise.resolve(cmd === "get_changes" ? { ...summary("a.txt"), kind } : []);
  });
  vi.spyOn(window, "confirm").mockResolvedValue(false as never);
  render(<ChangesPanel project={{ ...proj, kind }} sessions={[]} onClose={() => {}} />);
  await screen.findByLabelText("a.txt 커밋에 포함");
  fireEvent.change(screen.getByLabelText("커밋 메시지"), { target: { value: "msg" } });
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: button })); });
  expect(window.confirm).toHaveBeenCalled();
  expect(calls.filter((c) => /commit|revert/.test(c))).toEqual([]);
});

test("Esc로 닫힌다", () => {
  const onClose = vi.fn();
  render(<ChangesPanel project={proj} sessions={[]} onClose={onClose} />);
  fireEvent.keyDown(window, { key: "Escape" });
  expect(onClose).toHaveBeenCalledTimes(1);
});
