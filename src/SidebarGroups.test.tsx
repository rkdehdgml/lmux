// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { StoredState } from "./api";
import { Sidebar } from "./Sidebar";

afterEach(() => cleanup());

// jsdom에는 <dialog>의 showModal·close가 없다.
HTMLDialogElement.prototype.showModal = function () { this.setAttribute("open", ""); };
HTMLDialogElement.prototype.close = function () { this.removeAttribute("open"); };

const rec = (id: string, projectId: string, name: string) => ({
  id, projectId, name, shell: "pwsh", agent: "claude" as const, customCommand: "",
});
const more: StoredState = {
  projects: [
    { id: "p1", name: "알파", path: "C:\\a", kind: "git", defaultShell: "pwsh", defaultAgent: "claude", worktree: false },
    { id: "p2", name: "베타", path: "C:\\b", kind: "folder", defaultShell: "pwsh", defaultAgent: "claude", worktree: false },
  ],
  sessions: [
    rec("s1", "p1", "첫째"), rec("s2", "p1", "둘째"), rec("s3", "p2", "셋째"),
    rec("s4", "p1", "넷째"), rec("s5", "p1", "다섯째"),
  ],
  layout: null,
  savedLayouts: [],
  // 묶음 순서(s4, s1)는 세션 순서(s1, s4)와 다르다.
  groups: [{ id: "g1", projectId: "p1", name: "묶음 1", members: ["s4", "s1"] }],
};

function show(extra: Partial<React.ComponentProps<typeof Sidebar>> = {}) {
  const props = {
    state: more,
    runs: {},
    hooks: {},
    shells: [],
    visible: [],
    places: {},
    onDragStart: () => () => {},
    onSelect: vi.fn(),
    onAddProject: () => {},
    onNewSession: () => {},
    onRemoveProject: () => {},
    onDeleteSession: vi.fn(),
    onRenameProject: vi.fn(),
    onRenameSession: vi.fn(),
    onToggleWorktree: vi.fn(),
    ...extra,
  };
  const view = render(<Sidebar {...props} />);
  return { props, container: view.container };
}

test("묶음은 첫 멤버 자리에 카드 하나로, 멤버는 순서대로 한 줄씩 나오고 바깥에 중복되지 않는다", () => {
  const { container } = show();
  const project = container.querySelector(".project")!;
  const top = [...project.querySelectorAll(":scope > .project-children > *")].map((n) =>
    n.classList.contains("sess-group") ? "묶음" : n.querySelector(".sess-name")?.textContent,
  );
  expect(top).toEqual(["묶음", "둘째", "다섯째"]);
  const card = container.querySelector(".sess-group")!;
  expect([...card.querySelectorAll(".sess-wrap .sess-name")].map((n) => n.textContent)).toEqual(["넷째", "첫째"]);
  expect([...card.querySelectorAll(".sess-no")].map((n) => n.textContent)).toEqual(["1", "2"]);
  expect(card.textContent).toContain("2분할");
  expect(container.querySelectorAll(".sess-name").length).toBe(5); // 중복 없이 세션 수만큼
});

test("끌어놓기 대상 표식이 있다(세션 줄, 묶음 안 줄, 묶음 카드, 빈 영역)", () => {
  const { container } = show();
  expect(container.querySelector('[data-sess="s2"]')).not.toBeNull();
  expect(container.querySelector('[data-member="s4"][data-group="g1"]')).not.toBeNull();
  expect(container.querySelector('.sess-group[data-group="g1"]')).not.toBeNull();
  expect(container.querySelector('.project-head[data-free="p1"]')).not.toBeNull(); // 프로젝트 머리글 위가 "묶음에서 빼기"
  expect(container.querySelector('[data-sess="s1"]')).toBeNull(); // 묶인 세션은 단독 줄이 아니다
});

test("묶음 머리글은 묶음을, 멤버 줄은 그 멤버를 초점으로 묶음을 연다. 단독 줄은 onSelect", () => {
  const { props } = show({ onSelectGroup: vi.fn() });
  fireEvent.click(screen.getByRole("button", { name: "묶음 1 열기" }));
  expect(props.onSelectGroup).toHaveBeenCalledWith(expect.objectContaining({ id: "g1" }));
  fireEvent.click(screen.getByText("첫째"));
  expect(props.onSelectGroup).toHaveBeenLastCalledWith(expect.objectContaining({ id: "g1" }), "s1");
  fireEvent.click(screen.getByText("둘째"));
  expect(props.onSelect).toHaveBeenCalledWith(expect.objectContaining({ id: "s2" }));
});

test("묶음 전체 삭제는 안내를 보이고 확인해야 실행한다. 멤버 개별 삭제는 기존 경로", async () => {
  const { props } = show({ onDeleteGroup: vi.fn(async () => {}) });
  fireEvent.click(screen.getByRole("button", { name: "묶음 1 묶음 삭제" }));
  expect(screen.getByText("묶여져 있는 세션 모두 삭제됩니다.")).toBeTruthy();
  expect(props.onDeleteGroup).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "삭제" }));
  await vi.waitFor(() => expect(props.onDeleteGroup).toHaveBeenCalledWith(expect.objectContaining({ id: "g1" })));
  fireEvent.click(screen.getByRole("button", { name: "넷째 세션 삭제" }));
  expect(props.onDeleteSession).toHaveBeenCalledWith(expect.objectContaining({ id: "s4" }));
});

test("묶음 이름 바꾸기: 연필 → 입력 → Enter로 저장, Esc·같은 이름·빈 이름은 저장하지 않음", () => {
  const { props } = show({ onRenameGroup: vi.fn() });
  const edit = () => fireEvent.click(screen.getByRole("button", { name: "묶음 1 묶음 이름 바꾸기" }));
  edit();
  const input = screen.getByLabelText("묶음 1 이름");
  fireEvent.change(input, { target: { value: "  검증 팀  " } });
  fireEvent.keyDown(input, { key: "Enter" });
  expect(props.onRenameGroup).toHaveBeenCalledWith(expect.objectContaining({ id: "g1" }), "검증 팀");
  expect(screen.queryByLabelText("묶음 1 이름")).toBeNull(); // 입력칸은 닫힘
  edit();
  fireEvent.keyDown(screen.getByLabelText("묶음 1 이름"), { key: "Escape" });
  edit();
  fireEvent.change(screen.getByLabelText("묶음 1 이름"), { target: { value: "   " } });
  fireEvent.keyDown(screen.getByLabelText("묶음 1 이름"), { key: "Enter" });
  expect(props.onRenameGroup).toHaveBeenCalledTimes(1);
});

test("하단에 묶음 규칙 문구", () => {
  show();
  expect(screen.getByText("최대 4개까지 세션을 묶을 수 있고 4개까지 분할이 가능합니다.")).toBeTruthy();
});

test("놓을 자리 표시: 세션 줄·멤버 앞뒤·묶음 카드·거부·빈 영역", () => {
  const cls = (mark: React.ComponentProps<typeof Sidebar>["mark"], q: string) => {
    const { container } = show({ mark });
    const found = container.querySelector(q)!.className;
    cleanup();
    return found;
  };
  expect(cls({ hit: { kind: "session", id: "s2" }, bad: false }, '[data-sess="s2"]')).toContain("drop-merge");
  expect(cls({ hit: { kind: "member", group: "g1", id: "s4", after: false }, bad: false }, '[data-member="s4"]')).toContain("drop-before");
  expect(cls({ hit: { kind: "member", group: "g1", id: "s4", after: true }, bad: false }, '[data-member="s4"]')).toContain("drop-after");
  expect(cls({ hit: { kind: "group", group: "g1" }, bad: false }, ".sess-group")).toContain("drop-join");
  expect(cls({ hit: { kind: "group", group: "g1" }, bad: true }, ".sess-group")).toContain("drop-bad");
  expect(cls({ hit: { kind: "free", project: "p1" }, bad: false }, '[data-free="p1"]')).toContain("drop-free");
});
