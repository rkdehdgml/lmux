// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { Project, SessionRecord, StoredState } from "./api";
import QuickSwitch, { sidebarOrder } from "./QuickSwitch";

HTMLDialogElement.prototype.showModal = function () { this.setAttribute("open", ""); };
HTMLDialogElement.prototype.close = function () { this.removeAttribute("open"); };
afterEach(cleanup);

const sess = (id: string, name: string, projectId: string): SessionRecord =>
  ({ id, projectId, name, shell: "pwsh", agent: "claude", customCommand: "" }) as SessionRecord;
const projects = [{ id: "p1", name: "웹" }, { id: "p2", name: "서버" }] as Project[];
const sessions = [sess("a", "프런트", "p1"), sess("b", "빌드", "p1"), sess("c", "API", "p2")];

function open() {
  const onPick = vi.fn();
  const onClose = vi.fn();
  render(<QuickSwitch sessions={sessions} projects={projects} onPick={onPick} onClose={onClose} />);
  return { onPick, onClose, input: screen.getByLabelText("세션 찾기") };
}

test("이름이나 프로젝트로 거른다", () => {
  const { input } = open();
  expect(screen.getAllByRole("option")).toHaveLength(3);
  fireEvent.change(input, { target: { value: "서버" } });
  expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual([expect.stringContaining("API")]);
  fireEvent.change(input, { target: { value: "api" } });
  expect(screen.getAllByRole("option")).toHaveLength(1);
});

test("↑↓로 고르고 Enter로 연다", () => {
  const { input, onPick } = open();
  fireEvent.keyDown(input, { key: "ArrowDown" });
  fireEvent.keyDown(input, { key: "ArrowDown" });
  fireEvent.keyDown(input, { key: "ArrowUp" });
  fireEvent.keyDown(input, { key: "Enter" });
  expect(onPick).toHaveBeenCalledWith("b");
});

test("거른 뒤 Enter는 첫 항목, 결과가 없으면 아무것도 안 한다", () => {
  const { input, onPick } = open();
  fireEvent.change(input, { target: { value: "웹" } });
  fireEvent.keyDown(input, { key: "Enter" });
  expect(onPick).toHaveBeenCalledWith("a");
  onPick.mockClear();
  fireEvent.change(input, { target: { value: "zzz" } });
  fireEvent.keyDown(input, { key: "Enter" });
  expect(onPick).not.toHaveBeenCalled();
});

test("클릭으로 열고, Esc로 닫는다", () => {
  const { onPick, onClose } = open();
  fireEvent.click(screen.getByText("API"));
  expect(onPick).toHaveBeenCalledWith("c");
  fireEvent(screen.getByRole("dialog"), new Event("cancel", { cancelable: true }));
  expect(onClose).toHaveBeenCalled();
});

test("sidebarOrder: 프로젝트 순서, 묶음은 첫 멤버 자리에 멤버 순서대로", () => {
  const state = {
    projects,
    sessions: [sess("c", "API", "p2"), sess("a", "프런트", "p1"), sess("x", "기타", "p1"), sess("b", "빌드", "p1")],
    groups: [{ id: "g", name: "묶음", members: ["b", "a"] }],
  } as unknown as StoredState;
  expect(sidebarOrder(state).map((s) => s.id)).toEqual(["b", "a", "x", "c"]);
});

function openAll() {
  const log: string[] = [];
  const onPick = vi.fn();
  const cmd = (id: string, section: "프로젝트" | "명령" | "설정", label: string) =>
    ({ id, section, label, run: () => log.push(`run:${id}`) });
  render(
    <QuickSwitch
      sessions={sessions}
      projects={projects}
      onPick={onPick}
      onClose={() => log.push("close")}
      groups={[{ id: "g", projectId: "p1", name: "묶음 1", members: ["a", "b"] }]}
      onOpenGroup={(g) => log.push(`group:${g.id}`)}
      commands={[cmd("set", "설정", "모양"), cmd("new", "명령", "새 세션"), cmd("web", "프로젝트", "웹 열기")]}
    />,
  );
  return { log, onPick, input: screen.getByLabelText("세션 찾기") };
}

test("세션 → 묶음 → 프로젝트 → 명령 → 설정 순서, 빈 입력 Enter는 첫 세션", () => {
  const { input, onPick } = openAll();
  const names = screen.getAllByRole("option").map((o) => o.querySelector(".quick-switch-name")!.textContent);
  expect(names).toEqual(["프런트", "빌드", "API", "묶음 1", "웹 열기", "새 세션", "모양"]);
  expect(input.getAttribute("aria-activedescendant")).toBe(screen.getAllByRole("option")[0].id);
  fireEvent.keyDown(input, { key: "Enter" });
  expect(onPick).toHaveBeenCalledWith("a");
});

test("명령·묶음은 닫은 뒤에 실행한다", () => {
  const { input, log } = openAll();
  fireEvent.change(input, { target: { value: "세션 새" } });
  fireEvent.keyDown(input, { key: "Enter" });
  expect(log).toEqual(["close", "run:new"]);
  log.length = 0;
  fireEvent.change(input, { target: { value: "묶음" } });
  fireEvent.keyDown(input, { key: "Enter" });
  expect(log).toEqual(["close", "group:g"]);
});

test("한글 조합 중 Enter는 무시한다", () => {
  const { input, onPick, log } = openAll();
  fireEvent.keyDown(input, { key: "Enter", isComposing: true });
  expect(onPick).not.toHaveBeenCalled();
  expect(log).toEqual([]);
});
