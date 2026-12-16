// @vitest-environment jsdom
import { render, cleanup, fireEvent, screen, within } from "@testing-library/react";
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

test("확인 필요: 접힌 프로젝트·묶음 안 세션도 모으고, 누르면 세션(묶음이면 묶음)을 연다", () => {
  localStorage.setItem("lmux.collapsedProjects", JSON.stringify(["p1"]));
  const grouped = { ...state, groups: [{ id: "g1", projectId: "p1", name: "묶음 1", members: ["s1", "s2"] }] };
  const onSelect = vi.fn();
  const onSelectGroup = vi.fn();
  const live = (type: "waiting" | "working") => ({ run: 1, live: type === "waiting" ? { type, request: "" } : { type }, context: undefined });
  show({
    state: grouped,
    hooks: { s2: live("waiting"), s3: live("working") },
    runs: { s2: { started: { run: 1, osBuild: 0 } }, s3: { started: { run: 1, osBuild: 0 } } },
    stalls: { s3: 1 },
    onSelect,
    onSelectGroup,
  });
  localStorage.removeItem("lmux.collapsedProjects");
  const list = screen.getByRole("region", { name: "확인 필요" });
  fireEvent.click(within(list).getByRole("button", { name: /둘째/ }));
  expect(onSelectGroup).toHaveBeenCalledWith(expect.objectContaining({ id: "g1" }), "s2");
  fireEvent.click(within(list).getByRole("button", { name: /셋째/ }));
  expect(onSelect).toHaveBeenCalledWith(expect.objectContaining({ id: "s3" }));
});
