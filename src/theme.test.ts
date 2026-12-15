// @vitest-environment jsdom
import { test, expect } from "vitest";
import { applyTheme, terminalContrast, terminalTheme } from "./theme";

window.matchMedia ??= ((q: string) => ({ matches: false, media: q })) as unknown as typeof window.matchMedia;

const lum = (hex: string) => {
  const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
    .map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
};
const ratio = (a: string, b: string) => {
  const [x, y] = [lum(a), lum(b)].sort((m, n) => n - m);
  return (x + 0.05) / (y + 0.05);
};

test("핑크 테마는 data-theme과 터미널 색을 바꾸고 이벤트를 보낸다", () => {
  let fired = 0;
  const on = () => fired++;
  window.addEventListener("lmux-theme", on);
  try {
  applyTheme("pink");
  expect(document.documentElement.dataset.theme).toBe("pink");
  expect(terminalTheme().background).toBe("#FFF8FB");
  expect(terminalContrast()).toBe(4.5);
  applyTheme("dark");
  expect(terminalContrast()).toBe(1);
  expect(fired).toBe(2);
  } finally {
    window.removeEventListener("lmux-theme", on);
  }
});

test("핑크 터미널의 ANSI 색은 배경과 4.5:1 이상 대비한다(16색+글자 전부)", () => {
  applyTheme("pink");
  const t = terminalTheme() as Record<string, string>;
  for (const k of ["foreground", "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
    "brightBlack", "brightRed", "brightGreen", "brightYellow", "brightBlue", "brightMagenta", "brightCyan", "brightWhite"]) {
    expect(ratio(t[k], t.background), k).toBeGreaterThanOrEqual(4.5);
  }
});
