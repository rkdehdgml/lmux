// @vitest-environment jsdom
import { afterEach, beforeEach, expect, test } from "vitest";
import { blockWebviewDefaults } from "./webviewDefaults";

let stop: () => void;
beforeEach(() => {
  document.body.innerHTML = `<button id="b">단추</button><input id="i" /><div class="xterm"><textarea id="t"></textarea></div>`;
  stop = blockWebviewDefaults();
});
afterEach(() => stop());

/** 기본 동작이 살아 있으면 true. */
const fire = (id: string, e: Event) => document.getElementById(id)!.dispatchEvent(e);
const menu = () => new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
const key = (init: KeyboardEventInit) => new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });

test("브라우저 메뉴는 글을 다루는 곳에서만 뜬다", () => {
  expect(fire("b", menu())).toBe(false);
  expect(fire("i", menu())).toBe(true);
  expect(fire("t", menu())).toBe(true);
});

test("새로 고침 키는 막고 다른 키는 그대로 둔다", () => {
  expect(fire("b", key({ code: "F5" }))).toBe(false);
  expect(fire("b", key({ code: "KeyR", ctrlKey: true }))).toBe(false);
  expect(fire("b", key({ code: "KeyR", ctrlKey: true, shiftKey: true }))).toBe(false);
  expect(fire("i", key({ code: "KeyR" }))).toBe(true);
  expect(fire("i", key({ code: "KeyA", ctrlKey: true }))).toBe(true);
});
