// @vitest-environment jsdom
import { act, render, cleanup, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { Sidebar } from "./Sidebar";
import type { StoredState } from "./api";

afterEach(() => cleanup());

const state: StoredState = {
  projects: [
    { id: "p1", name: "알파", path: "C:\\a", kind: "git", defaultShell: "pwsh", defaultAgent: "claude", worktree: false },
    { id: "p2", name: "베타", path: "C:\\b", kind: "folder", defaultShell: "pwsh", defaultAgent: "claude", worktree: false },
  ],
  sessions: [
    { id: "s1", projectId: "p1", name: "첫째", shell: "pwsh", agent: "claude", customCommand: "" },
    { id: "s2", projectId: "p1", name: "둘째", shell: "pwsh", agent: "claude", customCommand: "" },
    { id: "s3", projectId: "p2", name: "셋째", shell: "pwsh", agent: "claude", customCommand: "" },
  ],
  layout: null,
  savedLayouts: [],
};

function show(extra: Partial<React.ComponentProps<typeof Sidebar>> = {}) {
  const props = {
    state,
    runs: {},
    hooks: {},
    shells: [],
    visible: [],
    places: {},
    onDragStart: () => () => {},
    onSelect: () => {},
    onAddProject: () => {},
    onNewSession: () => {},
    onRemoveProject: () => {},
    onDeleteSession: () => {},
    onRenameProject: vi.fn(),
    onRenameSession: vi.fn(),
    onToggleWorktree: vi.fn(),
    ...extra,
  };
  const view = render(<Sidebar {...props} />);
  return { props, container: view.container };
}

test("세션은 자기 프로젝트의 들여쓰기 묶음 안에 있다", () => {
  const { container } = show();
  const groups = [...container.querySelectorAll(".project")].map((p) =>
    [...p.querySelectorAll(".project-children > .sess-wrap .sess-name")].map((n) => n.textContent),
  );
  expect(groups).toEqual([["첫째", "둘째"], ["셋째"]]);
});

test("프로젝트 이름: 연필 단추 → 입력 → Enter로 저장", () => {
  const { props } = show();
  fireEvent.click(screen.getByRole("button", { name: "알파 이름 바꾸기" }));
  const input = screen.getByRole("textbox", { name: "알파 이름" }) as HTMLInputElement;
  expect(input.value).toBe("알파");
  fireEvent.change(input, { target: { value: "  새 알파 " } });
  fireEvent.keyDown(input, { key: "Enter" });
  expect(props.onRenameProject).toHaveBeenCalledWith(expect.objectContaining({ id: "p1" }), "새 알파");
  expect(screen.queryByRole("textbox")).toBeNull();
});

test("세션 이름: Enter로 저장", () => {
  const { props } = show();
  fireEvent.click(screen.getByRole("button", { name: "둘째 이름 바꾸기" }));
  const input = screen.getByRole("textbox", { name: "둘째 이름" });
  fireEvent.change(input, { target: { value: "검증용" } });
  fireEvent.keyDown(input, { key: "Enter" });
  expect(props.onRenameSession).toHaveBeenCalledWith(expect.objectContaining({ id: "s2" }), "검증용");
});

test("Esc는 취소, 비우거나 그대로면 저장하지 않는다", () => {
  const { props } = show();
  fireEvent.click(screen.getByRole("button", { name: "알파 이름 바꾸기" }));
  let input = screen.getByRole("textbox", { name: "알파 이름" });
  fireEvent.change(input, { target: { value: "바꿈" } });
  fireEvent.keyDown(input, { key: "Escape" });
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(screen.getByText("알파")).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "알파 이름 바꾸기" }));
  input = screen.getByRole("textbox", { name: "알파 이름" });
  fireEvent.change(input, { target: { value: "   " } });
  fireEvent.keyDown(input, { key: "Enter" });
  fireEvent.click(screen.getByRole("button", { name: "첫째 이름 바꾸기" }));
  fireEvent.keyDown(screen.getByRole("textbox", { name: "첫째 이름" }), { key: "Enter" });
  expect(props.onRenameProject).not.toHaveBeenCalled();
  expect(props.onRenameSession).not.toHaveBeenCalled();
});

test("입력칸을 벗어나면 바뀐 이름을 저장한다", () => {
  const { props } = show();
  fireEvent.click(screen.getByRole("button", { name: "셋째 이름 바꾸기" }));
  const input = screen.getByRole("textbox", { name: "셋째 이름" });
  fireEvent.change(input, { target: { value: "셋째-2" } });
  fireEvent.blur(input);
  expect(props.onRenameSession).toHaveBeenCalledWith(expect.objectContaining({ id: "s3" }), "셋째-2");
});

test("Git 프로젝트에만 worktree 방식 토글이 있고 누르면 반대 값으로 알린다", () => {
  const { props } = show();
  expect(screen.queryByLabelText("베타 worktree 방식 켜기")).toBeNull();
  fireEvent.click(screen.getByLabelText("알파 worktree 방식 켜기"));
  expect(props.onToggleWorktree).toHaveBeenCalledWith(expect.objectContaining({ id: "p1" }), true);
});

test("켜져 있으면 끄기 토글이 보인다", () => {
  const on = { ...state, projects: state.projects.map((p) => (p.id === "p1" ? { ...p, worktree: true } : p)) };
  const { props } = show({ state: on });
  fireEvent.click(screen.getByLabelText("알파 worktree 방식 끄기"));
  expect(props.onToggleWorktree).toHaveBeenCalledWith(expect.objectContaining({ id: "p1" }), false);
});

test("worktree 폴더를 쓰는 세션은 표시한다", () => {
  const s = { ...state, sessions: state.sessions.map((x) => (x.id === "s1" ? { ...x, worktreePath: "C:\a.worktrees\s1" } : x)) };
  show({ state: s });
  expect(screen.getAllByText(/worktree/).length).toBeGreaterThan(0);
});

test("고정: 핀 단추로 맨 위 고정 구역에 올리고(원래 자리에도 남음) 다시 누르면 풀린다", () => {
  localStorage.removeItem("lmux.pinnedSessions");
  show();
  expect(screen.queryByRole("region", { name: "고정한 세션" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "셋째 맨 위에 고정" }));
  const pins = screen.getByRole("region", { name: "고정한 세션" });
  expect([...pins.querySelectorAll(".sess-name")].map((n) => n.textContent)).toEqual(["셋째"]);
  expect(screen.getAllByText("셋째")).toHaveLength(2);
  expect(JSON.parse(localStorage.getItem("lmux.pinnedSessions")!)).toEqual(["s3"]);
  fireEvent.click(screen.getAllByRole("button", { name: "셋째 고정 풀기" })[0]);
  expect(screen.queryByRole("region", { name: "고정한 세션" })).toBeNull();
  localStorage.removeItem("lmux.pinnedSessions");
});

test("안 읽은 완료: 화면에 없을 때 끝나면 표시하고, 화면에 띄우면 지운다", () => {
  const hook = (type: "working" | "done") => ({ s1: { run: 1, live: { type }, context: undefined } });
  const { props } = show({ hooks: hook("working") });
  cleanup();
  const view = render(<Sidebar {...props} hooks={hook("working")} />);
  view.rerender(<Sidebar {...props} hooks={hook("done")} />);
  const row = () => view.container.querySelector('[data-sess="s1"]')!;
  expect(row().classList.contains("unread")).toBe(true);
  view.rerender(<Sidebar {...props} hooks={hook("done")} visible={["s1"]} />);
  expect(row().classList.contains("unread")).toBe(false);
  // 화면에 보이는 동안 끝난 것은 처음부터 읽은 것
  view.rerender(<Sidebar {...props} hooks={hook("working")} visible={["s1"]} />);
  view.rerender(<Sidebar {...props} hooks={hook("done")} visible={["s1"]} />);
  expect(row().classList.contains("unread")).toBe(false);
  // 최대화로 다른 칸만 보이면(패널에는 있어도) 안 읽은 것
  view.rerender(<Sidebar {...props} hooks={hook("working")} visible={["s1"]} seen={[]} />);
  view.rerender(<Sidebar {...props} hooks={hook("done")} visible={["s1"]} seen={[]} />);
  expect(row().classList.contains("unread")).toBe(true);
});

test("정보 카드: 세션 줄에 머무르면 계정·작업 폴더를 보이고, 떠나면 닫힌다", () => {
  vi.useFakeTimers();
  try {
    const withAcct: StoredState = {
      ...state,
      sessions: state.sessions.map((s) => (s.id === "s1" ? { ...s, account: "me@x.com", worktreePath: "C:\\a.worktrees\\s1" } : s)),
    };
    const { container } = show({ state: withAcct });
    const row = container.querySelector('[data-sess="s1"]')!;
    fireEvent.mouseEnter(row);
    const cardOf = () => document.querySelector<HTMLElement>(".sess-card");
    expect(cardOf()).toBeNull();
    act(() => vi.advanceTimersByTime(450));
    const card = cardOf()!;
    expect(within(card).getByText("me@x.com")).toBeTruthy();
    expect(within(card).getByText("C:\\a.worktrees\\s1")).toBeTruthy();
    expect(within(card).getByText(/알파/)).toBeTruthy();
    fireEvent.mouseLeave(row);
    act(() => vi.advanceTimersByTime(200));
    expect(cardOf()).toBeNull();
    // 키보드: 초점이 오면 뜨고 Esc로 닫힌다
    fireEvent.focus(row.querySelector("button.sess")!);
    act(() => vi.advanceTimersByTime(450));
    expect(cardOf()).not.toBeNull();
    fireEvent.keyDown(row.querySelector("button.sess")!, { key: "ArrowRight" });
    expect(document.activeElement?.textContent).toBe("화면에 띄우기");
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    expect(cardOf()).toBeNull();
    expect(document.activeElement).toBe(row.querySelector("button.sess"));
    act(() => vi.advanceTimersByTime(450));
    expect(cardOf(), "돌아온 초점으로 다시 열지 않는다").toBeNull();
  } finally {
    vi.useRealTimers();
  }
});

test("고정 줄에서 고정을 풀면 사라진 줄의 정보 카드가 뜨거나 남지 않는다", () => {
  vi.useFakeTimers();
  try {
    localStorage.setItem("lmux.pinnedSessions", JSON.stringify(["s1"]));
    const { container } = show();
    const cardOf = () => document.querySelector(".sess-card");
    const pinRow = () => container.querySelector<HTMLElement>(".side-pinned .sess-wrap")!;
    const pin = () => container.querySelector<HTMLElement>(".side-pinned .sess-pin")!;
    // 카드가 뜨기 전에 푼다
    fireEvent.mouseEnter(pinRow());
    fireEvent.click(pin());
    act(() => vi.advanceTimersByTime(500));
    expect(pinRow()).toBeNull();
    expect(cardOf()).toBeNull();
    // 카드가 뜬 뒤에 푼다
    fireEvent.click(container.querySelector('[data-sess="s1"] .sess-pin')!);
    fireEvent.mouseEnter(pinRow());
    act(() => vi.advanceTimersByTime(500));
    expect(cardOf()).not.toBeNull();
    fireEvent.click(pin());
    expect(cardOf()).toBeNull();
  } finally {
    localStorage.removeItem("lmux.pinnedSessions");
    vi.useRealTimers();
  }
});

test("카드에서 고정하거나 풀면 초점이 원래 세션 줄로 돌아온다", () => {
  vi.useFakeTimers();
  try {
    localStorage.removeItem("lmux.pinnedSessions");
    const { container } = show();
    const row = () => container.querySelector<HTMLElement>('[data-sess="s1"] button.sess')!;
    const press = (from: HTMLElement, name: string) => {
      act(() => from.focus());
      act(() => vi.advanceTimersByTime(500));
      const card = document.querySelector<HTMLElement>(".sess-card")!;
      const button = within(card).getByRole("button", { name });
      act(() => button.focus());
      fireEvent.click(button);
      expect(document.activeElement).toBe(row());
      act(() => vi.advanceTimersByTime(500));
      expect(document.querySelector(".sess-card")).toBeNull();
    };
    press(row(), "고정");
    press(container.querySelector<HTMLElement>(".side-pinned button.sess")!, "고정 풀기");
    // 프로젝트를 접어 줄이 숨어 있으면 그 프로젝트의 펼침 단추로 보낸다
    const fold = container.querySelector<HTMLElement>(".project-toggle")!;
    fireEvent.click(container.querySelector('[data-sess="s1"] .sess-pin')!);
    fireEvent.click(fold);
    fireEvent.click(container.querySelector(".side-pinned .sess-pin")!);
    expect(document.activeElement).toBe(fold);
  } finally {
    localStorage.removeItem("lmux.pinnedSessions");
    vi.useRealTimers();
  }
});

test("카드가 뜬 채 상태가 바뀌어 줄이 필터에서 빠지면 카드도 닫힌다", () => {
  vi.useFakeTimers();
  try {
    const hook = (type: "working" | "done") => ({ s1: { run: 1, live: { type }, context: undefined } });
    const { props } = show({ hooks: hook("working") });
    cleanup();
    const view = render(<Sidebar {...props} hooks={hook("working")} />);
    fireEvent.click(screen.getByRole("button", { name: /^작업 / }));
    fireEvent.mouseEnter(view.container.querySelector('[data-sess="s1"]')!);
    act(() => vi.advanceTimersByTime(500));
    expect(document.querySelector(".sess-card")).not.toBeNull();
    view.rerender(<Sidebar {...props} hooks={hook("done")} />);
    expect(view.container.querySelector('[data-sess="s1"]')).toBeNull();
    expect(document.querySelector(".sess-card")).toBeNull();
  } finally {
    vi.useRealTimers();
  }
});

test("워크플로 이름표 `이름 · 완료/전체`. 홈은 왼쪽 메뉴로 옮겨 여기에 없다", () => {
  const nd = (id: string) => ({ id, title: id, agent: "claude" as const, model: "", account: "", skills: [], readonly: false, prompt: "", x: 0, y: 0 });
  const run = {
    key: "s:s1", workflowId: "w", projectId: "p1", round: 1, hold: false, lastReportAt: 0, startedAt: 0, lessonsOn: false, sessions: ["s1"],
    nodeState: { a: "done" as const },
    workflow: { id: "w", name: "버그 수정 흐름", env: "WSL" as const, maxRounds: 3, nodes: [nd("a"), nd("b"), nd("c")], edges: [] },
  };
  show({ workflowRuns: [run] });
  expect(screen.getByText("버그 · 1/3")).toBeTruthy();
  expect(screen.queryByText(/홈/)).toBeNull();
});
