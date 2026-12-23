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

test("걸러 보던 세션의 파일이 모두 사라지면 남은 파일을 전체로 보여 준다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  let rows = [{ ...file("mine.txt"), sessionIds: ["s1"] }, file("other.txt")];
  (invoke as ReturnType<typeof vi.fn>).mockImplementation((cmd: string) => {
    if (cmd === "get_changes") return Promise.resolve({ ...summary(), files: rows });
    if (cmd === "git_commit_cmd") { rows = [file("other.txt")]; return Promise.resolve("ok"); }
    return Promise.resolve([]);
  });
  vi.spyOn(window, "confirm").mockResolvedValue(true as never);
  render(<ChangesPanel project={gitProj} sessions={wtSessions} onClose={() => {}} />);
  fireEvent.click(await screen.findByRole("button", { name: "첫째" }));
  expect(screen.queryByText("other.txt")).toBeNull();
  fireEvent.change(screen.getByLabelText("커밋 메시지"), { target: { value: "m" } });
  fireEvent.click(screen.getByRole("button", { name: /1개 Git 커밋/ }));
  await waitFor(() => expect(rows).toHaveLength(1)); // 커밋됨
  expect(await screen.findByText("other.txt")).toBeTruthy();
});

test("세션별로 걸러 보면 보이는 파일만 커밋한다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  const calls: string[][] = [];
  (invoke as ReturnType<typeof vi.fn>).mockImplementation((cmd: string, args: { files: string[] }) => {
    if (cmd === "get_changes") {
      const all = summary("a.txt", "b.txt");
      return Promise.resolve({ ...all, files: all.files.map((f, i) => ({ ...f, sessionIds: i === 0 ? ["s1"] : [] })) });
    }
    if (cmd === "git_commit_cmd") { calls.push(args.files); return Promise.resolve("ok"); }
    return Promise.resolve([]);
  });
  vi.spyOn(window, "confirm").mockResolvedValue(true as never);
  render(<ChangesPanel project={gitProj} sessions={wtSessions} onClose={() => {}} />);
  await screen.findByLabelText("b.txt 커밋에 포함");
  fireEvent.click(screen.getByRole("button", { name: "첫째" }));
  fireEvent.change(screen.getByLabelText("커밋 메시지"), { target: { value: "msg" } });
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "파일 1개 Git 커밋" })); });
  expect(calls).toEqual([["a.txt"]]);
});

test("diff를 읽지 못하면 변경 없음이 아니라 오류를 보여 준다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  (invoke as ReturnType<typeof vi.fn>).mockImplementation((cmd: string) => {
    if (cmd === "get_changes") return Promise.resolve(summary("a.txt"));
    if (cmd === "get_diff") return Promise.reject("git diff 오류: 시험");
    return Promise.resolve([]);
  });
  render(<ChangesPanel project={gitProj} sessions={[]} onClose={() => {}} />);
  fireEvent.click(await screen.findByText("a.txt"));
  expect((await screen.findByRole("alert")).textContent).toBe("git diff 오류: 시험");
});

test("내용을 보려고 파일 이름을 눌러도 커밋 선택은 그대로다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  (invoke as ReturnType<typeof vi.fn>).mockImplementation((cmd: string) => {
    if (cmd === "get_changes") return Promise.resolve(summary("a.txt", "b.txt"));
    if (cmd === "get_diff") return Promise.resolve("+내용");
    return Promise.resolve([]);
  });
  render(<ChangesPanel project={gitProj} sessions={[]} onClose={() => {}} />);
  const box = (await screen.findByLabelText("a.txt 커밋에 포함")) as HTMLInputElement;
  expect(box.checked).toBe(true);

  fireEvent.click(screen.getByText("a.txt"));

  expect(await screen.findByText("+내용")).toBeTruthy();
  expect(box.checked).toBe(true);
  fireEvent.click(box);
  expect(box.checked).toBe(false);
});

test("diff를 읽는 도중 폴더를 바꾸면 불러오는 중 표시가 남지 않는다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  (invoke as ReturnType<typeof vi.fn>).mockImplementation((cmd: string) => {
    if (cmd === "get_changes") return Promise.resolve(summary("a.txt"));
    if (cmd === "get_diff") return new Promise(() => {});
    return Promise.resolve([]);
  });
  render(<ChangesPanel project={gitProj} sessions={wtSessions} onClose={() => {}} />);
  fireEvent.click(await screen.findByText("a.txt"));
  expect(screen.getByText("불러오는 중…")).toBeTruthy();

  fireEvent.change(screen.getByLabelText("작업 폴더"), { target: { value: "C:/proj.worktrees/s1" } });

  await screen.findByText("a.txt");
  expect(screen.queryByText("불러오는 중…")).toBeNull();
});

test("커밋하면 보던 비교 내용을 닫는다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  (invoke as ReturnType<typeof vi.fn>).mockImplementation((cmd: string) => {
    if (cmd === "get_changes") return Promise.resolve(summary("a.txt"));
    if (cmd === "get_diff") return Promise.resolve("+내용");
    return Promise.resolve([]);
  });
  vi.spyOn(window, "confirm").mockResolvedValue(true as never);
  render(<ChangesPanel project={gitProj} sessions={[]} onClose={() => {}} />);
  fireEvent.click(await screen.findByText("a.txt"));
  await screen.findByText("+내용");
  fireEvent.change(screen.getByLabelText("커밋 메시지"), { target: { value: "msg" } });

  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "파일 1개 Git 커밋" })); });

  expect(screen.queryByText("+내용")).toBeNull();
});
