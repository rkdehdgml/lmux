import type { ITheme } from "@xterm/xterm";

const DARK_TERM: ITheme = {
  background: "#0B0D10",
  foreground: "#D5D9E0",
  cursor: "#D5D9E0",
  selectionBackground: "#2F6FE466",
};

// 밝은 파스텔 배경에서 읽히도록 ANSI 색을 어둡게 잡았다(docs/mockups/PinkTheme.html 기준).
export const PINK_TERM: ITheme = {
  background: "#FFF8FB",
  foreground: "#4A2535",
  cursor: "#D6336C",
  cursorAccent: "#FFF8FB",
  selectionBackground: "#D6336C33",
  black: "#4A2535", red: "#C41A2A", green: "#1A7A4A", yellow: "#8A5C00",
  blue: "#2558C8", magenta: "#B0245A", cyan: "#0E7490", white: "#8D5A6E",
  brightBlack: "#7A4A5C", brightRed: "#C8283A", brightGreen: "#187A4C", brightYellow: "#8A5C00",
  brightBlue: "#2F5FCF", brightMagenta: "#B52A66", brightCyan: "#0E7790", brightWhite: "#6A3A4C",
};

export function applyTheme(theme: string): void {
  const prefersDark = window.matchMedia("(prefers-color-scheme: dark)").matches;
  const resolved = theme === "system" ? (prefersDark ? "dark" : "light") : theme;
  document.documentElement.dataset.theme = resolved;
  window.dispatchEvent(new Event("lmux-theme")); // 열려 있는 터미널 색도 바꾼다
}

export function terminalTheme(): ITheme {
  return document.documentElement.dataset.theme === "pink" ? PINK_TERM : DARK_TERM;
}

// 밝은 배경에서 TUI가 어두운 배경용 연한 글자색을 써도 읽히도록 최소 대비를 보장한다.
export function terminalContrast(): number {
  return document.documentElement.dataset.theme === "pink" ? 4.5 : 1;
}
