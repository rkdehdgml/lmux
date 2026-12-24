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

const fileDiff = (text: string, over = {}) => ({ text, binary: false, partial: false, eolChanged: false, ...over });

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

test("Esc로 닫히지만 커밋 메시지를 쓰는 중에는 닫히지 않는다", () => {
  const onClose = vi.fn();
  render(<ChangesPanel project={proj} sessions={[]} onClose={onClose} />);
  expect(document.activeElement).toBe(screen.getByRole("region", { name: /변경 사항/ })); // 열면 바로 키가 듣는다
  fireEvent.keyDown(screen.getByLabelText("커밋 메시지"), { key: "Escape" });
  expect(onClose).not.toHaveBeenCalled();
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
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
    if (cmd === "get_diff") return Promise.resolve(fileDiff("@@ -0,0 +1 @@\n+내용\n"));
    return Promise.resolve([]);
  });
  render(<ChangesPanel project={gitProj} sessions={[]} onClose={() => {}} />);
  const box = (await screen.findByLabelText("a.txt 커밋에 포함")) as HTMLInputElement;
  expect(box.checked).toBe(true);

  fireEvent.click(screen.getByText("a.txt"));

  expect(await screen.findByText("내용")).toBeTruthy();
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
    if (cmd === "get_diff") return Promise.resolve(fileDiff("@@ -0,0 +1 @@\n+내용\n"));
    return Promise.resolve([]);
  });
  vi.spyOn(window, "confirm").mockResolvedValue(true as never);
  render(<ChangesPanel project={gitProj} sessions={[]} onClose={() => {}} />);
  fireEvent.click(await screen.findByText("a.txt"));
  await screen.findByText("내용");
  fireEvent.change(screen.getByLabelText("커밋 메시지"), { target: { value: "msg" } });

  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "파일 1개 Git 커밋" })); });

  expect(screen.queryByText("내용")).toBeNull();
});

const mockDiff = async (paths: string[], diff: unknown) => {
  const { invoke } = await import("@tauri-apps/api/core");
  const read: string[] = [];
  (invoke as ReturnType<typeof vi.fn>).mockImplementation((cmd: string, args: { filePath: string }) => {
    if (cmd === "get_changes") return Promise.resolve(summary(...paths));
    if (cmd === "get_diff") { read.push(args.filePath); return Promise.resolve(diff); }
    return Promise.resolve([]);
  });
  return read;
};

test("소스 파일을 누르면 왼쪽에 기존, 오른쪽에 바뀐 내용을 보인다", async () => {
  await mockDiff(["src/A.java"], fileDiff("@@ -1,3 +1,4 @@\n 처음\n-int a = 1;\n+int a = 2;\n+int b;\n 끝\n"));
  render(<ChangesPanel project={gitProj} sessions={[]} onClose={() => {}} />);
  fireEvent.click(await screen.findByText("A.java"));
  const left = await screen.findByRole("region", { name: /^기존/ });
  const right = screen.getByRole("region", { name: /^바뀐 내용/ });
  const lines = (el: HTMLElement) => [...el.querySelectorAll(".diff-row")].map((r) => r.textContent);
  expect(lines(left)).toEqual(["1처음", "2int a = 1;", "", "3끝"]);
  expect(lines(right)).toEqual(["1처음", "2int a = 2;", "3int b;", "4끝"]);
  expect([...right.querySelectorAll("mark")].map((m) => m.textContent)).toEqual(["2"]);
  expect(screen.getByText("차이 1 / 1")).toBeTruthy();
});

test("한글·엑셀 문서는 읽지 않고 안내만 하고, 이진으로 밝혀진 파일도 비교하지 않는다", async () => {
  const read = await mockDiff(["보고서.HWP", "표.xlsx", "data.x"], fileDiff("", { binary: true }));
  render(<ChangesPanel project={gitProj} sessions={[]} onClose={() => {}} />);
  for (const name of ["보고서.HWP", "표.xlsx", "data.x"]) {
    fireEvent.click(await screen.findByText(name));
    expect(await screen.findByText(/소스 파일만 비교해요/)).toBeTruthy();
  }
  expect(read).toEqual(["data.x"]);
});

test("새로 고쳐도 뺀 파일은 뺀 채로 두고 새 파일은 고른다", async () => {
  const paths = ["a.txt", "b.txt"];
  await mockDiff(paths, fileDiff(""));
  render(<ChangesPanel project={gitProj} sessions={[]} onClose={() => {}} />);
  fireEvent.click(await screen.findByLabelText("a.txt 커밋에 포함"));
  paths.push("c.txt");
  fireEvent.click(screen.getByRole("button", { name: "새로 고침" }));
  await screen.findByLabelText("c.txt 커밋에 포함");
  expect(paths.map((p) => screen.getByLabelText<HTMLInputElement>(`${p} 커밋에 포함`).checked)).toEqual([false, true, true]);
});

test("숨겼다 다시 열면 목록을 새로 읽되 쓰던 글과 뺀 파일은 그대로다", async () => {
  const paths = ["a.txt", "b.txt"];
  await mockDiff(paths, fileDiff(""));
  const page = (hidden: boolean) => <ChangesPanel project={gitProj} sessions={[]} hidden={hidden} onClose={() => {}} />;
  const view = render(page(false));
  fireEvent.click(await screen.findByLabelText("a.txt 커밋에 포함"));
  fireEvent.change(screen.getByLabelText("커밋 메시지"), { target: { value: "쓰던 글" } });
  view.rerender(page(true));
  paths.push("c.txt");
  view.rerender(page(false));
  await screen.findByLabelText("c.txt 커밋에 포함");
  expect(screen.getByLabelText<HTMLInputElement>("a.txt 커밋에 포함").checked).toBe(false);
  expect(screen.getByLabelText<HTMLTextAreaElement>("커밋 메시지").value).toBe("쓰던 글");
});

test("숨어 있는 동안 끝난 커밋은 알리고, 끝날 때까지 글을 고치거나 다시 커밋할 수 없다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  let finish: (v: unknown) => void = () => {};
  (invoke as ReturnType<typeof vi.fn>).mockImplementation((cmd: string) => {
    if (cmd === "get_changes") return Promise.resolve(summary("a.txt"));
    if (cmd === "git_commit_cmd") return new Promise((r) => { finish = r; });
    return Promise.resolve([]);
  });
  vi.spyOn(window, "confirm").mockResolvedValue(true as never);
  const onNotice = vi.fn();
  const page = (hidden: boolean) => <ChangesPanel project={gitProj} sessions={[]} hidden={hidden} onClose={() => {}} onNotice={onNotice} />;
  const view = render(page(false));
  await screen.findByLabelText("a.txt 커밋에 포함");
  const box = screen.getByLabelText<HTMLTextAreaElement>("커밋 메시지");
  fireEvent.change(box, { target: { value: "보낸 글" } });
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: /Git 커밋/ })); });
  view.rerender(page(true));
  view.rerender(page(false));
  expect(box.readOnly).toBe(true);
  expect(screen.getByRole<HTMLButtonElement>("button", { name: /Git 커밋/ }).disabled).toBe(true);
  view.rerender(page(true));
  await act(async () => finish("ok"));
  expect(onNotice).toHaveBeenCalledWith("web-portal: 커밋 완료!");
  expect([box.readOnly, box.value]).toEqual([false, ""]);
});

test("다시 읽지 못하면 옛 목록으로 커밋할 수 없다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  let fail = false;
  (invoke as ReturnType<typeof vi.fn>).mockImplementation((cmd: string) =>
    cmd !== "get_changes" ? Promise.resolve([]) : fail ? Promise.reject("읽기 오류") : Promise.resolve(summary("a.txt")));
  render(<ChangesPanel project={gitProj} sessions={[]} onClose={() => {}} />);
  await screen.findByLabelText("a.txt 커밋에 포함");
  fail = true;
  fireEvent.click(screen.getByRole("button", { name: "새로 고침" }));
  expect((await screen.findByRole("alert")).textContent).toBe("읽기 오류");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: /Git 커밋/ }).disabled).toBe(true);
});

test("너무 커서 담지 못한 비교를 변경 없음으로 보이지 않는다", async () => {
  await mockDiff(["a.js"], fileDiff("", { partial: true }));
  render(<ChangesPanel project={gitProj} sessions={[]} onClose={() => {}} />);
  fireEvent.click(await screen.findByText("a.js"));
  expect(await screen.findByText(/너무 커서/)).toBeTruthy();
});

test("앱 상태가 새 객체로 와도 다시 읽지 않고, 보던 worktree의 세션이 지워지면 프로젝트 폴더로 돌아간다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  const read: string[] = [];
  (invoke as ReturnType<typeof vi.fn>).mockImplementation((cmd: string, args: { projectPath: string }) => {
    if (cmd !== "get_changes") return Promise.resolve([]);
    read.push(args.projectPath);
    return Promise.resolve(summary("a.txt"));
  });
  const page = (sessions: typeof wtSessions) => <ChangesPanel project={{ ...gitProj }} sessions={sessions} onClose={() => {}} />;
  const view = render(page(wtSessions));
  await screen.findByLabelText("a.txt 커밋에 포함");
  view.rerender(page(wtSessions));
  expect(read).toEqual([gitProj.path]);
  const to = wtSessions.find((x) => x.worktreePath)!.worktreePath!;
  fireEvent.change(screen.getByLabelText("작업 폴더"), { target: { value: to } });
  await screen.findByLabelText("a.txt 커밋에 포함");
  view.rerender(page([]));
  await screen.findByLabelText("a.txt 커밋에 포함");
  expect(read).toEqual([gitProj.path, to, gitProj.path]);
});

test("다시 읽는 동안에도 보던 비교를 그대로 둔다", async () => {
  await mockDiff(["a.js"], fileDiff("@@ -1 +1 @@\n-a\n+b\n"));
  render(<ChangesPanel project={gitProj} sessions={[]} onClose={() => {}} />);
  fireEvent.click(await screen.findByText("a.js"));
  const pane = await screen.findByRole("region", { name: /^기존/ });
  fireEvent.click(screen.getByRole("button", { name: "새로 고침" }));
  await act(async () => {});
  expect(screen.getByRole("region", { name: /^기존/ })).toBe(pane);
});
