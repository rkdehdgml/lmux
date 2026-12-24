// @vitest-environment jsdom
import { vi, test, expect, afterEach } from "vitest";
import { useState } from "react";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";

import ChangesPanel from "./ChangesPanel";
import type { Project } from "./api";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn().mockResolvedValue({
    kind: "svn",
    revision: null,
    branch: null,
    files: [],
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
const summary = (...paths: string[]) => ({ kind: "git", revision: null, branch: "main", files: paths.map(file) });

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
  ["svn", "되돌리기"],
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
  expect(screen.getByRole("status", { name: "차이 1 / 2" })).toBeTruthy();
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

// ---- 폴더 트리 · 숨기기 ----

const mockFiles = async (files: object[], all: string[] = []) => {
  const { invoke } = await import("@tauri-apps/api/core");
  const calls: [string, Record<string, unknown>][] = [];
  (invoke as ReturnType<typeof vi.fn>).mockImplementation((cmd: string, args: Record<string, unknown>) => {
    calls.push([cmd, args]);
    if (cmd === "get_changes") return Promise.resolve({ ...summary(), kind: "svn", files });
    if (cmd === "list_project_files") return Promise.resolve({ files: all, truncated: false });
    return Promise.resolve([]);
  });
  vi.spyOn(window, "confirm").mockResolvedValue(true as never);
  return calls;
};
const row = (relPath: string, status = "M", over = {}) => ({ relPath, status, sessionIds: [], isConflict: false, ...over });
/** App처럼 저장한 규칙을 프로젝트에 돌려준다. */
function Page({ start = [] }: { start?: string[] }) {
  const [rules, setRules] = useState(start);
  return <ChangesPanel project={{ ...proj, hiddenPaths: rules }} sessions={[]} onClose={() => {}} onHide={async (r) => setRules(r)} />;
}
const names = () => [...document.querySelectorAll(".changes-files .tree-open")].map((b) => b.textContent);

test("폴더 트리를 한꺼번에 펴고 접고, 전체 보기에서는 바뀌지 않은 파일도 보인다", async () => {
  const calls = await mockFiles([row("src\\web\\A.java"), row("logs\\a.log", "?")], ["src/web/A.java", "src/web/B.java", "lib/x.jar"]);
  render(<Page />);
  await screen.findByText("A.java");
  expect(names()).toEqual(["web-portal", "logs", "a.log", "src/web", "A.java"]);
  fireEvent.click(screen.getByRole("button", { name: "전체 접기" }));
  expect(names()).toEqual(["web-portal", "logs", "src/web"]);
  fireEvent.click(screen.getByRole("button", { name: "src/web" }));
  expect(names()).toContain("A.java");
  expect(calls.some(([c]) => c === "list_project_files")).toBe(false);
  fireEvent.click(screen.getByRole("button", { name: "전체 펼치기" }));
  fireEvent.click(screen.getByRole("button", { name: "변경된 것만 보기" }));
  await screen.findByText("B.java");
  expect(names()).toEqual(["web-portal", "lib", "x.jar", "logs", "a.log", "src/web", "A.java", "B.java"]);
  fireEvent.click(screen.getByText("B.java"));
  expect(screen.getByText("바뀐 내용이 없는 파일이에요.")).toBeTruthy();
});

test("폴더를 체크하면 안의 파일이 함께 바뀌고, 속성만 바뀐 폴더는 따로 고른다", async () => {
  const calls = await mockFiles([row(".", "M", { isDir: true, propOnly: true }), row("src\\a.js"), row("src\\b.js")]);
  render(<Page />);
  const all = await screen.findByLabelText<HTMLInputElement>("src/ 안의 변경 모두 커밋에 포함");
  fireEvent.click(screen.getByLabelText("src\\a.js 커밋에 포함"));
  expect([all.checked, all.indeterminate]).toEqual([false, true]);
  fireEvent.click(all);
  expect(all.checked).toBe(true);
  fireEvent.click(screen.getByLabelText(". 커밋에 포함"));
  fireEvent.click(screen.getByText("폴더 속성"));
  expect(screen.getByText(/SVN 속성만 바뀌었어요/)).toBeTruthy();
  fireEvent.change(screen.getByLabelText("커밋 메시지"), { target: { value: "m" } });
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "파일 2개 SVN 커밋" })); });
  expect(calls.find(([c]) => c === "svn_commit_cmd")![1].files).toEqual(["src\\a.js", "src\\b.js"]);
});

test("오른쪽 클릭으로 확장자를 숨기면 목록과 커밋에서 빠지고 되돌릴 수 있다", async () => {
  await mockFiles([row("logs\\a.log", "?"), row("logs\\b.log", "?"), row("a.js")]);
  render(<Page />);
  fireEvent.contextMenu(await screen.findByText("a.log"));
  expect(screen.getAllByRole("menuitem").map((m) => m.textContent)).toEqual(["이 파일 숨기기", "이 폴더 숨기기logs/", "이 확장자 숨기기*.log"]);
  await act(async () => { fireEvent.click(screen.getByRole("menuitem", { name: /확장자/ })); });
  expect(names()).toEqual(["web-portal", "a.js"]);
  expect(screen.getByRole("button", { name: "파일 1개 SVN 커밋" })).toBeTruthy();
  const toast = screen.getByRole("alert");
  expect(toast.textContent).toContain("*.log 숨김 · 2개");
  await act(async () => { fireEvent.click(toast.querySelector("button")!); });
  expect(names()).toContain("a.log");
});

test("숨길 파일 설정에서 상위 폴더를 고르면 하위가 모두 골라지고, 적용해야 바뀐다", async () => {
  HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) { this.open = true; };
  HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) { this.open = false; };
  await mockFiles([row("src\\up\\1.txt"), row("src\\a.js"), row("x.log")], ["src/up/1.txt", "src/up/2.txt", "src/a.js", "x.log"]);
  render(<Page />);
  await screen.findByText("a.js");
  const open = async () => { await act(async () => { fireEvent.click(screen.getByRole("button", { name: /숨긴 파일/ })); }); };
  const box = (key: string) => screen.getByLabelText<HTMLInputElement>(`${key} 숨기기`, { selector: "input" });
  await open();
  fireEvent.click(box("src/"));
  fireEvent.click(screen.getByRole("button", { name: "src 펼치기" }));
  fireEvent.click(screen.getByRole("button", { name: "up 펼치기" }));
  expect(["src/up/", "src/up/2.txt", "src/a.js"].map((k) => box(k).checked)).toEqual([true, true, true]);
  fireEvent.click(box("src/a.js"));
  expect([box("src/").checked, box("src/").indeterminate, box("src/up/").checked]).toEqual([false, true, true]);
  expect(screen.getByText(/규칙을 나눴어요/)).toBeTruthy();
  const typed = screen.getByLabelText("숨길 폴더나 확장자");
  fireEvent.change(typed, { target: { value: "a*b" } });
  fireEvent.keyDown(typed, { key: "Enter" });
  expect(screen.getByRole("alert").textContent).toContain("프로젝트 안의 경로로");
  fireEvent.change(typed, { target: { value: "*.log" } });
  fireEvent.keyDown(typed, { key: "Enter" });
  expect(screen.getByText("숨김 규칙 2개")).toBeTruthy();
  expect(names()).toContain("x.log");
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "취소" })); });
  expect(names()).toContain("x.log");
  await open();
  fireEvent.click(box("src/"));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "적용" })); });
  expect(names()).toEqual(["web-portal", "x.log"]);
  expect(screen.queryByRole("dialog")).toBeNull();
});

// ---- 도구가 없을 때의 설치 안내 ----

const tool = (over = {}) => ({ installed: false, winget: true, command: "winget install --id Slik.Subversion -e --source winget", page: "https://tortoisesvn.net/downloads.html", ...over });
/** 처음에는 도구가 없고, `ready`를 켜면 찾는다. */
async function withoutTool(over = {}) {
  HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) { this.open = true; };
  HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) { this.open = false; };
  const { invoke } = await import("@tauri-apps/api/core");
  const state = { ready: false, calls: [] as [string, unknown][] };
  (invoke as ReturnType<typeof vi.fn>).mockImplementation((cmd: string, args: unknown) => {
    state.calls.push([cmd, args]);
    if (cmd === "get_changes") return state.ready ? Promise.resolve({ ...summary("a.txt"), kind: "svn" }) : Promise.reject("svn 명령을 찾지 못했어요.");
    if (cmd === "vcs_tool_info") return Promise.resolve(tool(over));
    return Promise.resolve(null);
  });
  return state;
}

test("svn이 없으면 목록 대신 설치 안내를 보이고 커밋 칸을 감춘다", async () => {
  await withoutTool();
  render(<ChangesPanel project={proj} sessions={[]} onClose={() => {}} />);
  expect(await screen.findByText("svn 명령이 설치되어 있지 않아요")).toBeTruthy();
  expect(screen.getByText("winget install --id Slik.Subversion -e --source winget")).toBeTruthy();
  expect(screen.getByRole("link", { name: /다운로드 페이지/ }).getAttribute("href")).toBe("https://tortoisesvn.net/downloads.html");
  expect(screen.queryByLabelText("커밋 메시지")).toBeNull();
});

test("설치하기는 명령을 보여 주고 확인받은 뒤에만, 도구 이름만 보내 실행한다", async () => {
  const state = await withoutTool();
  const ran = () => state.calls.filter(([c]) => c === "vcs_tool_install").map(([, a]) => a);
  render(<ChangesPanel project={proj} sessions={[]} onClose={() => {}} />);
  fireEvent.click(await screen.findByRole("button", { name: "설치하기" }));
  const dialog = screen.getByRole("dialog");
  expect(dialog.textContent).toContain("winget install --id Slik.Subversion");
  expect(dialog.textContent).toContain("관리자 권한");
  expect(ran()).toEqual([]);
  await act(async () => void fireEvent.submit(dialog.querySelector("form")!));
  expect(ran()).toEqual([{ tool: "svn" }]);
  expect(screen.getByRole("status").textContent).toContain("다시 확인");
});

test("다시 확인: 아직 없으면 알리고, 찾으면 목록을 보여 준다", async () => {
  const state = await withoutTool();
  render(<ChangesPanel project={proj} sessions={[]} onClose={() => {}} />);
  const again = await screen.findByRole("button", { name: "다시 확인" });
  await act(async () => void fireEvent.click(again));
  expect(screen.getByRole("status").textContent).toContain("아직 찾지 못했어요");
  state.ready = true;
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "다시 확인" })));
  expect(await screen.findByLabelText("a.txt 커밋에 포함")).toBeTruthy();
  expect(screen.queryByText("svn 명령이 설치되어 있지 않아요")).toBeNull();
});

test("winget이 없으면 설치하기 대신 다운로드 페이지만 보인다", async () => {
  await withoutTool({ winget: false });
  render(<ChangesPanel project={proj} sessions={[]} onClose={() => {}} />);
  await screen.findByText("svn 명령이 설치되어 있지 않아요");
  expect(screen.queryByRole("button", { name: "설치하기" })).toBeNull();
  expect(screen.getByRole("link", { name: /다운로드 페이지/ })).toBeTruthy();
});

test("도구는 있는데 읽지 못한 것이면 설치 안내가 아니라 오류를 보인다", async () => {
  await withoutTool({ installed: true });
  render(<ChangesPanel project={proj} sessions={[]} onClose={() => {}} />);
  expect((await screen.findByRole("alert")).textContent).toContain("찾지 못했어요");
  expect(screen.queryByText("svn 명령이 설치되어 있지 않아요")).toBeNull();
});

test("SVN도 Git도 아닌 폴더는 그렇다고 알리고 커밋 칸을 감춘다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  (invoke as ReturnType<typeof vi.fn>).mockResolvedValue({ ...summary(), kind: "folder" });
  render(<ChangesPanel project={{ ...proj, kind: "folder" }} sessions={[]} onClose={() => {}} />);
  expect(await screen.findByText(/SVN이나 Git으로 관리하는 폴더가 아니라서/)).toBeTruthy();
  expect(screen.queryByLabelText("커밋 메시지")).toBeNull();
  expect(screen.queryByText("변경된 파일이 없어요.")).toBeNull();
});
