import { expect, test } from "vitest";
import { goTo, press, screenOf } from "./screen";

test("저장하지 않은 노트가 없으면 고른 화면으로 바로 간다", () => {
  expect(goTo("home", false)).toEqual({ at: "home" });
  expect(goTo("term", false)).toEqual({ at: "term" });
});

test("저장하지 않은 노트가 있으면 홈·워크플로로 가기 전에 노트를 보이며 묻고, 터미널로는 그냥 간다", () => {
  expect(goTo("home", true)).toEqual({ at: "ob", leaving: "home" });
  expect(goTo("wf", true)).toEqual({ at: "ob", leaving: "wf" });
  expect(goTo("ob", true)).toEqual({ at: "ob" });
  expect(goTo("term", true)).toEqual({ at: "term" }); // 노트는 숨긴 채 남는다(HomeView)
});

test("켜진 메뉴를 한 번 더 누르면 터미널로 돌아가고, 이탈을 묻는 중에 옵시디언을 누르면 계속 편집이다", () => {
  expect(press({ at: "home" }, "home", false)).toEqual({ at: "term" });
  expect(press({ at: "home" }, "wf", false)).toEqual({ at: "wf" });
  expect(press({ at: "ob" }, "ob", true)).toEqual({ at: "term" });
  expect(press({ at: "ob", leaving: "home" }, "ob", true)).toEqual({ at: "ob" });
  expect(press({ at: "ob", leaving: "home" }, "home", true)).toEqual({ at: "ob", leaving: "home" });
});

test("워크플로를 끄면 숨긴 메뉴의 화면 대신 홈을 보인다", () => {
  expect(screenOf({ at: "wf" }, false)).toBe("home");
  expect(screenOf({ at: "ob" }, false)).toBe("home");
  expect(screenOf({ at: "wf" }, true)).toBe("wf");
  expect(screenOf({ at: "term" }, false)).toBe("term");
  expect(screenOf({ at: "home" }, false)).toBe("home");
});
