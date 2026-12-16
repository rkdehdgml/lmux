// @vitest-environment jsdom
import { act, cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Hit } from "./groups";
import type { Node } from "./layout";
import { hitAt, useSessionDrag } from "./useSessionDrag";

const tree: Node = { type: "pane", session: "s1" };
const onDrop = vi.fn();
const onCancel = vi.fn();
const onDropSide = vi.fn();
let at: Element | null = null;
let last: ReturnType<typeof useSessionDrag>["drag"];

function Harness() {
  const { drag, begin } = useSessionDrag(tree, onDrop, onCancel, onDropSide);
  last = drag;
  return (
    <div>
      <button id="grip" onPointerDown={begin("sX")}>끌기</button>
      <div id="pane" data-pane="0" />
      <aside className="sidebar">
        <div id="blank" />
        <button id="newbtn">새 세션</button>
      </aside>
      <div id="p1" data-free="p1">
        <button id="addbtn">추가</button>
        <div id="row" data-sess="s2" />
        <div id="card" data-group="g1">
          <div id="head" />
          <div id="m1" data-member="s4" data-group="g1" />
        </div>
      </div>
    </div>
  );
}

const $ = (id: string) => document.getElementById(id)!;
const mouse = (type: "pointerdown" | "pointermove" | "pointerup", x: number, y: number, buttons = 1) =>
  fireEvent(window, Object.assign(new Event(type, { bubbles: true }), { clientX: x, clientY: y, pointerId: 1, buttons, button: 0 }));
const down = (x: number, y: number) =>
  fireEvent.pointerDown($("grip"), { clientX: x, clientY: y, pointerId: 1, button: 0, buttons: 1 });

beforeEach(() => {
  onDrop.mockClear();
  onCancel.mockClear();
  onDropSide.mockClear();
  at = null;
  document.elementFromPoint = () => at;
  $; // eslint 회피용 참조
});
afterEach(() => {
  cleanup();
  document.body.classList.remove("dragging");
});

test("hitAt: 줄·멤버 앞뒤·카드·빈 영역을 구분한다", () => {
  render(<Harness />);
  $("m1").getBoundingClientRect = () => ({ top: 100, height: 40, bottom: 140, left: 0, right: 200, width: 200, x: 0, y: 100, toJSON() {} });
  at = $("row");
  expect(hitAt(5, 5)).toEqual<Hit>({ kind: "session", id: "s2" });
  at = $("m1");
  expect(hitAt(5, 110)).toEqual<Hit>({ kind: "member", group: "g1", id: "s4", after: false });
  expect(hitAt(5, 120)).toEqual<Hit>({ kind: "member", group: "g1", id: "s4", after: true });
  expect(hitAt(5, 139)).toEqual<Hit>({ kind: "member", group: "g1", id: "s4", after: true });
  // 좌우로 나란한 칸(data-axis="x")은 위·아래가 아니라 왼쪽·오른쪽 절반으로 앞·뒤를 가른다.
  $("m1").dataset.axis = "x";
  expect(hitAt(50, 139)).toEqual<Hit>({ kind: "member", group: "g1", id: "s4", after: false });
  expect(hitAt(150, 101)).toEqual<Hit>({ kind: "member", group: "g1", id: "s4", after: true });
  delete $("m1").dataset.axis;
  at = $("head");
  expect(hitAt(5, 5)).toEqual<Hit>({ kind: "group", group: "g1" });
  at = $("p1");
  expect(hitAt(5, 5)).toEqual<Hit>({ kind: "free", project: "p1" });
  at = $("p1");
  at.classList.add("project-toggle"); // 이름 줄(접기·펴기 단추)도 머리글이라 위에 놓으면 빼기
  const toggle = document.createElement("button");
  toggle.className = "project-toggle";
  $("p1").append(toggle);
  at = toggle;
  expect(hitAt(5, 5)).toEqual<Hit>({ kind: "free", project: "p1" });
  $("p1").classList.remove("project-toggle");
  toggle.remove();
  at = $("addbtn"); // 머리글의 단추 위는 묶음에서 빼지 않는다
  expect(hitAt(5, 5)).toBeUndefined();
  at = $("blank"); // 사이드바의 빈 곳도 "빼기"(프로젝트 없이)
  expect(hitAt(5, 5)).toEqual<Hit>({ kind: "free" });
  at = $("newbtn"); // 사이드바의 단추 위는 아니다
  expect(hitAt(5, 5)).toBeUndefined();
  at = document.body;
  expect(hitAt(5, 5)).toBeUndefined();
  at = null;
  expect(hitAt(5, 5)).toBeUndefined();
});

test("6px 미만 움직임은 끌기가 아니라 클릭이다", () => {
  render(<Harness />);
  down(10, 10);
  mouse("pointermove", 13, 12);
  expect(document.body.classList.contains("dragging")).toBe(false);
  mouse("pointerup", 13, 12);
  expect(onDrop).not.toHaveBeenCalled();
  expect(onDropSide).not.toHaveBeenCalled();
  expect(onCancel).not.toHaveBeenCalled();
});

test("사이드바 줄 위에 놓으면 onDropSide, 끄는 동안 대상이 side로 나온다", () => {
  render(<Harness />);
  down(10, 10);
  at = $("row");
  act(() => mouse("pointermove", 50, 50));
  expect(document.body.classList.contains("dragging")).toBe(true);
  expect(last?.side).toEqual({ kind: "session", id: "s2" });
  expect(last?.target).toBeUndefined();
  expect([last?.x, last?.y]).toEqual([50, 50]); // 커서를 따라다니는 이름표가 쓰는 좌표
  act(() => mouse("pointerup", 50, 50));
  expect(onDropSide).toHaveBeenCalledWith("sX", { kind: "session", id: "s2" });
  expect(onDrop).not.toHaveBeenCalled();
  expect(document.body.classList.contains("dragging")).toBe(false);
});

test("패널 위에 놓으면 기존처럼 onDrop(사이드바 처리는 하지 않는다)", () => {
  render(<Harness />);
  $("pane").getBoundingClientRect = () => ({ top: 0, left: 0, width: 100, height: 100, bottom: 100, right: 100, x: 0, y: 0, toJSON() {} });
  down(10, 10);
  at = $("pane");
  act(() => mouse("pointermove", 50, 50));
  expect(last?.target).toBeDefined();
  expect(last?.side).toBeUndefined();
  act(() => mouse("pointerup", 50, 50));
  expect(onDrop).toHaveBeenCalledTimes(1);
  expect(onDropSide).not.toHaveBeenCalled();
});

test("아무 대상도 아닌 곳에 놓으면 취소", () => {
  render(<Harness />);
  down(10, 10);
  at = document.body;
  act(() => mouse("pointermove", 50, 50));
  act(() => mouse("pointerup", 50, 50));
  expect(onCancel).toHaveBeenCalledTimes(1);
  expect(onDrop).not.toHaveBeenCalled();
  expect(onDropSide).not.toHaveBeenCalled();
});

test("Esc·pointercancel·놓기 알림 유실은 아무것도 바꾸지 않고 끝나며 커서 표시를 되돌린다", () => {
  for (const how of ["esc", "cancel", "lost"] as const) {
    cleanup();
    onCancel.mockClear();
    onDropSide.mockClear();
    render(<Harness />);
    down(10, 10);
    at = $("row");
    act(() => mouse("pointermove", 50, 50));
    expect(document.body.classList.contains("dragging")).toBe(true);
    if (how === "esc") act(() => void fireEvent.keyDown(window, { key: "Escape" }));
    if (how === "cancel") {
      act(() => void fireEvent(window, Object.assign(new Event("pointercancel"), { pointerId: 1 })));
    }
    if (how === "lost") act(() => mouse("pointermove", 60, 60, 0));
    expect(document.body.classList.contains("dragging")).toBe(false);
    expect(onCancel).toHaveBeenCalled();
    act(() => mouse("pointerup", 60, 60));
    expect(onDropSide).not.toHaveBeenCalled();
    expect(last).toBeUndefined();
  }
});

test("끌고 난 뒤 같은 요소의 클릭은 삼켜진다", () => {
  render(<Harness />);
  const clicked = vi.fn();
  $("row").addEventListener("click", clicked);
  down(10, 10);
  at = $("row");
  act(() => mouse("pointermove", 50, 50));
  act(() => mouse("pointerup", 50, 50));
  fireEvent.click($("row"));
  expect(clicked).not.toHaveBeenCalled();
});

test("놓는 순간의 판정은 body.dragging이 아직 붙어 있을 때 한다(끄는 동안 숨긴 단추가 되살아나 가리지 않게)", () => {
  render(<Harness />);
  // 실제 CSS의 `body.dragging .project-actions { pointer-events: none }`을 흉내 낸다:
  // 끄는 중에는 머리줄(p1)이, 끝난 뒤에는 그 위의 추가 단추가 그 자리의 요소다.
  document.elementFromPoint = () => (document.body.classList.contains("dragging") ? $("p1") : $("addbtn"));
  down(10, 10);
  act(() => mouse("pointermove", 50, 50));
  act(() => mouse("pointerup", 70, 60)); // 놓는 좌표는 움직이던 좌표와 다르다
  expect(onDropSide).toHaveBeenCalledTimes(1);
  expect(onDropSide).toHaveBeenCalledWith("sX", { kind: "free", project: "p1" });
  expect(onCancel).not.toHaveBeenCalled();
  expect(document.body.classList.contains("dragging")).toBe(false);
});
