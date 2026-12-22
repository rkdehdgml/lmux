// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { StoredState } from "./api";
import { Sidebar } from "./Sidebar";

afterEach(() => {
  cleanup();
  localStorage.clear();
});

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

test("묶음 안 칸은 세로 한 줄씩 쌓이고 앞·뒤는 항상 위·아래로 가른다", () => {
  const four = { ...more, groups: [{ id: "g1", projectId: "p1", name: "묶음 1", members: ["s1", "s2", "s4", "s5"] }] };
  const axes = (container: HTMLElement) => [...container.querySelectorAll("[data-member]")].map((n) => (n as HTMLElement).dataset.axis);
  const two = show();
  expect(two.container.querySelector(".sess-members.m2")).not.toBeNull();
  expect(axes(two.container)).toEqual(["y", "y"]);
  cleanup();
  const f = show({ state: four });
  expect(f.container.querySelector(".sess-members.m4")).not.toBeNull();
  expect(axes(f.container)).toEqual(["y", "y", "y", "y"]);
});

const live = (type: "working" | "waiting" | "done") => ({ run: 1, live: { type } as never, context: undefined });

test("상태 칩: 누르면 그 상태만 남고(접힌 프로젝트도 펴짐), 전체 칩과 Esc로 돌아온다", () => {
  const hooks = { s1: live("working"), s2: live("waiting"), s3: live("done") };
  const { container } = show({ hooks });
  const names = () => [...container.querySelectorAll(".sess-name")].map((n) => n.textContent);
  const all = names();
  fireEvent.click(screen.getByRole("button", { name: "알파 접기" }));
  fireEvent.click(screen.getByRole("button", { name: /^대기 1$/ }));
  expect(names()).toEqual(["둘째"]); // 맞는 세션만
  expect((container.querySelector(".project-children") as HTMLElement).hidden).toBe(false); // 거르는 동안 펴짐
  expect(container.querySelectorAll(".project").length).toBe(1); // 맞는 세션 없는 프로젝트는 숨김
  fireEvent.click(screen.getByRole("button", { name: "전체" }));
  expect(names()).toEqual(all);
  fireEvent.click(screen.getByRole("button", { name: /^작업 1$/ }));
  expect(names()).toEqual(["첫째"]);
  fireEvent.keyDown(screen.getByRole("complementary"), { key: "Escape" });
  expect(names()).toEqual(all);
  expect(screen.getByRole("button", { name: "전체" }).getAttribute("aria-pressed")).toBe("true");
});

test("필터 중에도 묶음 멤버 번호는 원래 순서를 지키고, 이름 입력 중 Esc는 필터를 건드리지 않는다", () => {
  const hooks = { s1: live("done") }; // s1은 묶음(s4, s1)의 두 번째 멤버
  const { container } = show({ hooks });
  fireEvent.click(screen.getByRole("button", { name: /^완료 1$/ }));
  expect([...container.querySelectorAll(".sess-no")].map((n) => n.textContent)).toEqual(["2"]); // 다시 1부터 매기지 않는다
  fireEvent.click(screen.getByRole("button", { name: "묶음 1 묶음 이름 바꾸기" }));
  fireEvent.keyDown(screen.getByLabelText("묶음 1 이름"), { key: "Escape" });
  expect(screen.getByRole("button", { name: /^완료 1$/ }).getAttribute("aria-pressed")).toBe("true");
});

test("세션 찾기 단추는 onQuickSwitch를 부르고, 없으면 그리지 않는다", () => {
  const onQuickSwitch = vi.fn();
  show({ onQuickSwitch });
  fireEvent.click(screen.getByRole("button", { name: "세션 찾기" }));
  expect(onQuickSwitch).toHaveBeenCalledTimes(1);
  cleanup();
  show();
  expect(screen.queryByRole("button", { name: "세션 찾기" })).toBeNull();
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
  expect(screen.getByText("최대 8개까지 세션을 묶을 수 있고 8개까지 분할이 가능합니다.")).toBeTruthy();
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

test("프로젝트를 누르면 접고 다시 누르면 펴며, 접힘은 다시 그려도 유지된다", () => {
  const { container } = show();
  const children = () => container.querySelector(".project-children") as HTMLElement;
  expect(children().hidden).toBe(false);
  fireEvent.click(screen.getByRole("button", { name: "알파 접기" }));
  expect(children().hidden).toBe(true);
  expect(screen.getByRole("button", { name: "알파 펴기" }).getAttribute("aria-expanded")).toBe("false");
  cleanup();
  const again = show();
  expect((again.container.querySelector(".project-children") as HTMLElement).hidden).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "알파 펴기" }));
  expect((again.container.querySelector(".project-children") as HTMLElement).hidden).toBe(false);
});

test("접힌 프로젝트는 승인 대기를 작업 중보다 먼저 점으로 보이고, 펴져 있거나 해당 없으면 점이 없다", () => {
  const live = (type: "working" | "waiting" | "done") => ({ run: 1, live: { type } as never, context: undefined });
  const hooks = { s1: live("working"), s2: live("waiting"), s3: live("done") };
  const { container } = show({ hooks });
  expect(container.querySelector(".project-toggle .dot")).toBeNull(); // 펴져 있으면 점 없음
  fireEvent.click(screen.getByRole("button", { name: "알파 접기" }));
  fireEvent.click(screen.getByRole("button", { name: "베타 접기" }));
  expect(screen.getByRole("img", { name: "승인 대기 세션 있음" }).className).toContain("waiting");
  expect(container.querySelectorAll(".project-toggle .dot").length).toBe(1); // 베타는 완료뿐이라 점 없음
});

test("화면에 띄운 세션이 든 묶음 카드만 shown 표시를 받는다", () => {
  const { container } = show({ visible: ["s1"] });
  expect(container.querySelector('.sess-group[data-group="g1"]')!.classList.contains("shown")).toBe(true);
  cleanup();
  const other = show({ visible: ["s2"] });
  expect(other.container.querySelector('.sess-group[data-group="g1"]')!.classList.contains("shown")).toBe(false);
});

test("거르는 동안 접기 단추는 저장된 접힘을 바꾸지 않고, 해제하면 접힘 그대로 돌아온다", () => {
  const hooks = { s1: live("working") };
  const { container } = show({ hooks });
  const children = () => container.querySelector(".project-children") as HTMLElement;
  fireEvent.click(screen.getByRole("button", { name: "알파 접기" }));
  expect(children().hidden).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: /^작업 1$/ }));
  expect(children().hidden).toBe(false); // 거르는 중에는 펴 보임
  fireEvent.click(screen.getByRole("button", { name: "알파 접기" }));
  expect(children().hidden).toBe(false); // 눌러도 변화 없음
  fireEvent.click(screen.getByRole("button", { name: "전체" }));
  expect(children().hidden).toBe(true); // 원래 접힘 상태로 복원
});

test("프로젝트 이름 편집 중에는 작업 단추가 없고, 도움말 단추는 설명과 연결된다", () => {
  const { container } = show();
  fireEvent.click(screen.getByRole("button", { name: "알파 이름 바꾸기" }));
  expect(container.querySelectorAll(".project-actions").length).toBe(1); // 베타만 남음
  const help = screen.getByRole("button", { name: "사이드바 도움말" });
  expect(container.querySelector(`#${help.getAttribute("aria-describedby")}`)?.getAttribute("role")).toBe("tooltip");
});
