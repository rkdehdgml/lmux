import { expect, test } from "vitest";
import { appShortcut, clipboardAction, isImageOnlyPaste, isTerminalReply, layoutShortcut, nextIn, SHORTCUTS, shortcutCovered, TERMINAL_FIRST_NOTE } from "./keys";

const key = (code: string, mods: Partial<KeyboardEvent> = {}) => ({
  type: "keydown",
  code,
  ctrlKey: true,
  altKey: false,
  shiftKey: false,
  ...mods,
});

test("Ctrl+C는 선택이 있을 때만 복사", () => {
  expect(clipboardAction(key("KeyC"), true)).toBe("copy");
  expect(clipboardAction(key("KeyC"), false)).toBeNull();
});

test("Ctrl+V는 붙여넣기, 다른 조합은 터미널로", () => {
  expect(clipboardAction(key("KeyV"), false)).toBe("paste");
  expect(clipboardAction(key("KeyV", { altKey: true }), false)).toBeNull();
  expect(clipboardAction(key("KeyV", { type: "keyup" }), false)).toBeNull();
  expect(clipboardAction(key("KeyD"), true)).toBeNull();
});

test("터미널 자동 응답만 골라낸다", () => {
  const replies = ["\x1b[1;1R", "\x1b[?1;2c", "\x1b[>0;276;0c", "\x1b[0n", "\x1b[?2004;1$y"];
  const more = ["\x1b]10;rgb:ff/ff/ff\x1b\\", "\x1bP1$r0m\x1b\\", "\x1b[I", "\x1b[O"];
  for (const data of [...replies, ...more]) expect(isTerminalReply(data), data).toBe(true);
  const typed = ["a", "\r", "한글", "\x1b", "\x1b[A", "\x1bOP", "\x1b[15~", "\x1b[200~x\x1b[201~"];
  // Alt+], Alt+Shift+P, 끝맺음이 없는 붙여넣기는 응답이 아니다.
  typed.push("\x1b]", "\x1bP", "\x1b]붙여넣은 글");
  // 응답 모양으로 시작해도 뒤에 글이 이어지면 붙여넣기다.
  typed.push("\x1b[1;1R뒤에 글", "\x1b[0n abc");
  typed.push("\x1b]10;a\x07글\x1b]11;b\x07", "\x1bP1\x1b\\글\x1bP2\x1b\\");
  for (const data of typed) expect(isTerminalReply(data), data).toBe(false);
});

test("분할 단축키", () => {
  expect(layoutShortcut(key("Backslash"))).toEqual({ type: "split", dir: "row" });
  expect(layoutShortcut(key("Backslash", { shiftKey: true }))).toEqual({
    type: "split",
    dir: "col",
  });
  expect(layoutShortcut(key("Digit1"))).toEqual({ type: "focus", index: 0 });
  expect(layoutShortcut(key("Digit8"))).toEqual({ type: "focus", index: 7 });
  expect(layoutShortcut(key("Enter", { shiftKey: true }))).toEqual({ type: "maximize" });
  expect(layoutShortcut(key("F6"))).toEqual({ type: "leave" });
  expect(layoutShortcut(key("Digit3", { shiftKey: true }))).toEqual({ type: "swap", index: 2 });
});

test("그 밖의 조합은 터미널로", () => {
  expect(layoutShortcut(key("Backslash", { ctrlKey: false }))).toBeNull();
  // AltGr은 Ctrl+Alt로 들어온다.
  expect(layoutShortcut(key("Backslash", { altKey: true }))).toBeNull();
  expect(layoutShortcut(key("Digit1", { metaKey: true }))).toBeNull();
  expect(layoutShortcut(key("Digit9", { shiftKey: true }))).toBeNull();
  expect(layoutShortcut(key("Digit9"))).toBeNull();
  expect(layoutShortcut(key("Enter"))).toBeNull();
  // F6 단독은 셸 프로그램(htop, mc)이 쓴다.
  expect(layoutShortcut(key("F6", { ctrlKey: false }))).toBeNull();
  expect(layoutShortcut(key("Backslash", { type: "keyup" }))).toBeNull();
});

test("이미지만 있는 붙여넣기를 알아본다", () => {
  const data = (types: [string, string][], text: string) =>
    ({ items: types.map(([kind, type]) => ({ kind, type })), getData: () => text }) as never;
  expect(isImageOnlyPaste(data([["file", "image/png"]], ""))).toBe(true);
  expect(isImageOnlyPaste(data([["file", "image/png"], ["string", "text/plain"]], "글"))).toBe(false);
  expect(isImageOnlyPaste(data([["string", "text/plain"]], "글"))).toBe(false);
  expect(isImageOnlyPaste(null)).toBe(false);
});

test("앱 단축키 판정", () => {
  expect(appShortcut(key("KeyN"))).toEqual({ type: "newSession" });
  expect(appShortcut(key("KeyW"))).toEqual({ type: "closePane" });
  expect(appShortcut(key("Tab"))).toEqual({ type: "cycle", step: 1 });
  expect(appShortcut(key("Tab", { shiftKey: true }))).toEqual({ type: "cycle", step: -1 });
  expect(appShortcut(key("KeyJ"))).toEqual({ type: "nextWaiting" });
  expect(appShortcut(key("Equal", { shiftKey: true }))).toEqual({ type: "equalize" });
  expect(appShortcut(key("KeyK", { shiftKey: true }))).toEqual({ type: "compact" });
  expect(appShortcut(key("KeyK"))).toEqual({ type: "quickSwitch" });
  expect(appShortcut(key("KeyB"))).toEqual({ type: "sidebar" });
  expect(appShortcut(key("Comma"))).toEqual({ type: "settings" });
  expect(appShortcut(key("KeyG", { shiftKey: true }))).toEqual({ type: "changes" });
  expect(appShortcut(key("Digit2", { ctrlKey: false, altKey: true }))).toEqual({ type: "approve", choice: 2 });
  // 분할 단축키도 같은 판정을 거친다.
  expect(appShortcut(key("Backslash"))).toEqual({ type: "split", dir: "row" });
});

test("앱 단축키가 아닌 조합은 터미널로", () => {
  expect(appShortcut(key("KeyC"))).toBeNull(); // Ctrl+C는 clipboardAction 몫
  expect(appShortcut(key("Equal"))).toBeNull();
  expect(appShortcut(key("KeyG"))).toBeNull();
  expect(appShortcut(key("KeyN", { shiftKey: true }))).toBeNull();
  expect(appShortcut(key("KeyB", { shiftKey: true }))).toBeNull();
  expect(appShortcut(key("KeyN", { ctrlKey: false }))).toBeNull();
  expect(appShortcut(key("KeyW", { metaKey: true }))).toBeNull();
  expect(appShortcut(key("KeyK", { type: "keyup" }))).toBeNull();
  // AltGr(Ctrl+Alt)과 Alt+Shift, Alt+4는 승인 키가 아니다.
  expect(appShortcut(key("Digit1", { altKey: true }))).toBeNull();
  expect(appShortcut(key("Digit1", { ctrlKey: false, altKey: true, shiftKey: true }))).toBeNull();
  expect(appShortcut(key("Digit4", { ctrlKey: false, altKey: true }))).toBeNull();
  expect(appShortcut(key("KeyN", { altKey: true }))).toBeNull();
});

/** 표의 키 표시("Ctrl+Shift+\\", "Ctrl+1 ~ 8")를 키 입력으로 바꾼다. */
function parse(display: string) {
  const parts = display.split(" ~")[0].split("+");
  const name = parts.pop()!;
  const named: Record<string, string> = { "\\": "Backslash", ",": "Comma", "=": "Equal", Tab: "Tab", Enter: "Enter", F6: "F6" };
  const code = named[name] ?? (/^\d$/.test(name) ? `Digit${name}` : `Key${name}`);
  return { type: "keydown", code, ctrlKey: parts.includes("Ctrl"), altKey: parts.includes("Alt"), shiftKey: parts.includes("Shift") };
}

/** "Ctrl+1 ~ 8"은 Ctrl+1·2·…·8로 펼친다. */
function expand(display: string): string[] {
  const range = /^(.*)(\d) ~ (\d)$/.exec(display);
  if (!range) return [display];
  const out = [];
  for (let n = Number(range[2]); n <= Number(range[3]); n++) out.push(`${range[1]}${n}`);
  return out;
}

test("설정 표의 모든 키가 표에 적힌 동작·인자로 판정된다", () => {
  expect(SHORTCUTS.length).toBeGreaterThan(15);
  for (const row of SHORTCUTS)
    for (const k of row.keys.flatMap(expand)) {
      const got = appShortcut(parse(k));
      expect(got?.type, `${row.label} ${k}`).toBe(row.type);
      const digit = Number(/(\d)$/.exec(k)?.[1]);
      if (got?.type === "focus" || got?.type === "swap") expect(got.index, k).toBe(digit - 1);
      if (got?.type === "approve") expect(got.choice, k).toBe(digit);
      if (got?.type === "cycle") expect(got.step, k).toBe(k.includes("Shift") ? -1 : 1);
      if (got?.type === "split") expect(got.dir, k).toBe(k.includes("Shift") ? "col" : "row");
    }
  expect(SHORTCUTS.find((r) => r.type === "focus")!.keys.flatMap(expand)).toHaveLength(8);
});

test("nextIn: 다음·이전으로 돌고, 목록에 없으면 처음·끝부터", () => {
  const list = ["a", "b", "c"];
  expect(nextIn(list, "a", 1)).toBe("b");
  expect(nextIn(list, "c", 1)).toBe("a");
  expect(nextIn(list, "a", -1)).toBe("c");
  expect(nextIn(list, undefined, 1)).toBe("a");
  expect(nextIn(list, "x", -1)).toBe("c");
  expect(nextIn([], "a", 1)).toBeUndefined();
});

test("터미널과 겹치는 키는 터미널에 포커스가 있으면 터미널로", () => {
  const shared = ["KeyW", "KeyK", "KeyJ", "KeyN", "KeyB"];
  for (const code of shared) {
    expect(appShortcut(key(code), "terminal"), code).toBeNull();
    expect(appShortcut(key(code), "other"), code).not.toBeNull();
    expect(appShortcut(key(code), "input"), code).not.toBeNull();
  }
  // 나머지 앱 키는 터미널 안에서도 앱이 가져간다.
  expect(appShortcut(key("KeyK", { shiftKey: true }), "terminal")).toEqual({ type: "compact" });
  expect(appShortcut(key("Tab"), "terminal")).toEqual({ type: "cycle", step: 1 });
  expect(appShortcut(key("Backslash"), "terminal")).toEqual({ type: "split", dir: "row" });
});

test("표의 terminalFirst와 판정이 일치하고 주의 문구가 붙는다", () => {
  const first = SHORTCUTS.filter((r) => r.terminalFirst);
  expect(first.flatMap((r) => r.keys).sort()).toEqual(["Ctrl+B", "Ctrl+J", "Ctrl+K", "Ctrl+N", "Ctrl+W"]);
  for (const row of SHORTCUTS)
    for (const k of row.keys) {
      expect(appShortcut(parse(k), "terminal") === null, `${k}`).toBe(!!row.terminalFirst);
      if (row.terminalFirst) expect(row.note).toBe(TERMINAL_FIRST_NOTE);
    }
});

test("세션에 쓰는 단축키는 입력칸·IME 조합 중에는 가로채지 않는다", () => {
  const alt1 = key("Digit1", { ctrlKey: false, altKey: true });
  const compact = key("KeyK", { shiftKey: true });
  for (const k of [alt1, compact]) {
    expect(appShortcut(k, "input")).toBeNull();
    expect(appShortcut({ ...k, isComposing: true })).toBeNull();
    expect(appShortcut(k, "terminal")).not.toBeNull();
  }
  // 다른 앱 키는 입력칸에서도 동작한다.
  expect(appShortcut(key("Backslash"), "input")).toEqual({ type: "split", dir: "row" });
});

test("화면을 덮은 창 뒤의 세션에는 단축키를 적용하지 않는다", () => {
  const page = (cls: string | null) => ({ querySelector: (q: string) => (cls && q.includes(cls) ? {} : null) }) as unknown as ParentNode;
  for (const cls of ["dialog[open]", "[data-overlay]"]) {
    expect(shortcutCovered("approve", false, page(cls))).toBe(true);
    expect(shortcutCovered("cycle", false, page(cls))).toBe(true);
  }
  expect(shortcutCovered("approve", false, page(null))).toBe(false);
  expect(shortcutCovered("approve", true, page(null))).toBe(true); // 홈
  expect(shortcutCovered("compact", true, page(null))).toBe(true);
  for (const t of ["split", "focus", "swap", "maximize", "equalize", "leave", "changes", "closePane"] as const) {
    expect(shortcutCovered(t, true, page(null))).toBe(true); // 홈 뒤의 배치를 바꾸지 않는다
    expect(shortcutCovered(t, false, page(null))).toBe(false);
  }
  expect(shortcutCovered("cycle", true, page(null))).toBe(false); // 홈을 닫고 그 세션으로 간다
});
