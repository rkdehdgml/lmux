import type { AppSettings } from "./api";

/**
 * 터미널 글꼴 목록. `slug`가 있으면 앱에 글꼴 파일을 넣은 것(`fontFaces.ts`)이라 어느 PC에서나 같게 보이고,
 * 없으면 Windows에 깔려 있어야 보이는 글꼴이다(없으면 대체 글꼴로 보인다).
 */
export type FontEntry = { name: string; slug?: string; family?: string };

export const FONTS: FontEntry[] = [
  { name: "JetBrains Mono", family: "JetBrains Mono Variable" },
  { name: "Fira Code", slug: "fira-code" },
  { name: "Fira Mono", slug: "fira-mono" },
  { name: "Source Code Pro", slug: "source-code-pro" },
  { name: "IBM Plex Mono", slug: "ibm-plex-mono" },
  { name: "Roboto Mono", slug: "roboto-mono" },
  { name: "Ubuntu Mono", slug: "ubuntu-mono" },
  { name: "Inconsolata", slug: "inconsolata" },
  { name: "Space Mono", slug: "space-mono" },
  { name: "Cascadia Code", slug: "cascadia-code" },
  { name: "Anonymous Pro", slug: "anonymous-pro" },
  { name: "Courier Prime", slug: "courier-prime" },
  { name: "DM Mono", slug: "dm-mono" },
  { name: "Overpass Mono", slug: "overpass-mono" },
  { name: "Red Hat Mono", slug: "red-hat-mono" },
  { name: "Noto Sans Mono", slug: "noto-sans-mono" },
  { name: "Victor Mono", slug: "victor-mono" },
  { name: "Geist Mono", slug: "geist-mono" },
  { name: "D2Coding" },
  { name: "Consolas" },
  { name: "Courier New" },
  { name: "Lucida Console" },
];

export const DEFAULT_FONT = "JetBrains Mono";
/** 고른 글꼴에 없는 글자(한글 등)를 채우는 대체 글꼴. */
const FALLBACK = ["D2Coding", "Malgun Gothic", "monospace"];

/** CSS font-family 값. 목록에 없는 이름은 CSS에 넣지 않고 기본 글꼴로 돌아간다. */
export function fontStack(name: string): string {
  const font = FONTS.find((f) => f.name === name) ?? FONTS[0];
  const first = font.family ?? font.name;
  const rest = FALLBACK.filter((f) => f !== first);
  return [first, ...rest].map((f) => (f === "monospace" ? f : `"${f}"`)).join(", ");
}

export type TerminalPrefs = Pick<
  AppSettings,
  "terminalFont" | "terminalFontSize" | "terminalLineHeight" | "cursorShape"
>;

const clamp = (value: number, min: number, max: number, fallback: number) =>
  Number.isFinite(value) ? Math.min(max, Math.max(min, value)) : fallback;

/** 설정 → xterm 옵션. 값의 범위는 설정 화면(8~24px, 1.0~3.0)과 같다. */
export function terminalOptions(p: TerminalPrefs) {
  const cursor = ["block", "underline", "bar"].includes(p.cursorShape) ? p.cursorShape : "block";
  return {
    fontFamily: fontStack(p.terminalFont),
    fontSize: clamp(p.terminalFontSize, 8, 24, 13),
    lineHeight: clamp(p.terminalLineHeight, 1, 3, 1.25),
    cursorStyle: cursor as "block" | "underline" | "bar",
  };
}
