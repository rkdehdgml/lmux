// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { LayoutBar } from "./LayoutBar";
import { type Node, preset, split } from "./layout";

afterEach(cleanup);

const one: Node = { type: "pane", session: "a" };
const setup = (tree: Node = one, room = { row: true, col: true }, shortcuts = true) => {
  const onSplit = vi.fn();
  const leaked = vi.fn();
  render(
    <LayoutBar tree={tree} maximized={false} saved={[]} onPreset={() => {}} onTranspose={() => {}} onOpenSaved={() => {}}
      canSplit={(dir) => room[dir]} onSplit={onSplit} shortcuts={shortcuts} />,
  );
  return { onSplit, leaked };
};
const plus = () => screen.getByRole("button", { name: "패널 추가" });

test("정해진 모양이 아니면 칸 수를 보인다", () => {
  setup(split({ tree: preset({ tree: one, focus: 0 }, 4).tree, focus: 0 }, "row").tree);
  expect(document.querySelector(".layout-name")!.textContent).toBe("5칸");
  cleanup();
  setup(preset({ tree: one, focus: 0 }, 8).tree);
  expect(document.querySelector(".layout-name")!.textContent).toBe("8칸");
  cleanup();
  setup(preset({ tree: one, focus: 0 }, 4).tree);
  expect(document.querySelector(".layout-name")!.textContent).toBe("2 × 2");
});

test("＋를 누르면 두 방향이 나오고, 고르면 그 방향으로 나누고 닫힌다", () => {
  const { onSplit } = setup();
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.click(plus());
  expect(plus().getAttribute("aria-expanded")).toBe("true");
  const items = screen.getAllByRole("menuitem");
  expect(items.map((i) => i.querySelector("kbd")!.textContent)).toEqual(["Ctrl+\\", "Ctrl+Shift+\\"]);
  expect(document.activeElement).toBe(items[0]);
  fireEvent.click(screen.getByRole("menuitem", { name: /아래에 추가/ }));
  expect(onSplit.mock.calls).toEqual([["col"]]);
  expect(screen.queryByRole("menu")).toBeNull();
});

test("자리가 없는 방향은 흐리게 하고 까닭을 보이며 눌러도 나누지 않는다", () => {
  const { onSplit } = setup(one, { row: false, col: true });
  fireEvent.click(plus());
  const right = screen.getByRole("menuitem", { name: /오른쪽에 추가/ });
  expect(right.getAttribute("aria-disabled")).toBe("true");
  expect(right.textContent).toContain("더 나눌 자리가 없어요");
  expect(screen.getByRole("menuitem", { name: /아래에 추가/ }).textContent).not.toContain("더 나눌 자리가 없어요");
  fireEvent.click(right);
  expect(onSplit).not.toHaveBeenCalled();
  expect(screen.getByRole("menu")).toBeTruthy();
});

test("Esc와 바깥 누르기로 닫히고, Esc는 터미널로 새지 않으며 초점은 ＋로 돌아온다", () => {
  setup();
  fireEvent.click(plus());
  fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
  expect(document.activeElement).toBe(screen.getAllByRole("menuitem")[1]);
  fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
  expect(document.activeElement).toBe(screen.getAllByRole("menuitem")[0]);
  const leaked = vi.fn();
  document.body.addEventListener("keydown", leaked);
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  document.body.removeEventListener("keydown", leaked);
  expect(leaked).not.toHaveBeenCalled();
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(plus());
  fireEvent.click(plus());
  fireEvent.pointerDown(document.body);
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.click(plus());
  fireEvent.click(plus()); // 한 번 더 누르면 닫힌다
  expect(screen.queryByRole("menu")).toBeNull();
});

test("터미널을 덮은 화면에서는 듣지 않는 단축키를 적지 않는다", () => {
  setup(one, undefined, false);
  fireEvent.click(plus());
  expect(screen.getAllByRole("menuitem")).toHaveLength(2);
  expect(document.querySelector(".add-menu kbd")).toBeNull();
});
