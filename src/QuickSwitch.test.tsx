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
