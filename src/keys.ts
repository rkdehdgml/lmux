export type ClipboardAction = "copy" | "paste" | null;

type Key = Pick<KeyboardEvent, "type" | "code" | "ctrlKey" | "altKey" | "shiftKey">;

/** Windows 터미널 관례: Ctrl+C는 선택이 있을 때만 복사(없으면 인터럽트), Ctrl+V는 붙여넣기. */
export function clipboardAction(e: Key, hasSelection: boolean): ClipboardAction {
  if (e.type !== "keydown" || !e.ctrlKey || e.altKey) return null;
  if (e.code === "KeyC" && hasSelection) return "copy";
  if (e.code === "KeyV") return "paste";
  return null;
}

/**
 * xterm이 터미널 질의에 자동으로 보내는 응답인지. 과거 출력을 다시 그리는 동안에는
 * 이것만 버리고 사용자가 친 입력은 그대로 보낸다.
 */
export function isTerminalReply(data: string): boolean {
  // 처음부터 끝까지 응답 하나여야 한다. OSC(`ESC ]`)와 DCS(`ESC P`)는 끝맺음까지 있어야 한다.
  return /^\x1b(?:\[(?:[?>=]?[\d;]*(?:\$y|[Rcnt])|[IO])|\]\d[^\x07\x1b]*(?:\x07|\x1b\\)|P[^\x1b]*\x1b\\)$/.test(
    data,
  );
}

export type LayoutShortcut =
  | { type: "split"; dir: "row" | "col" }
  | { type: "focus"; index: number }
  | { type: "maximize" }
  | { type: "leave" }
  | { type: "swap"; index: number };

/** 앱이 가져가는 분할 단축키. `Ctrl+\`는 셸에 보내지 않는다. */
export function layoutShortcut(e: Key & { metaKey?: boolean }): LayoutShortcut | null {
  if (e.type !== "keydown" || !e.ctrlKey || e.altKey || e.metaKey) return null;
  if (e.code === "Backslash") return { type: "split", dir: e.shiftKey ? "col" : "row" };
  if (e.code === "Enter") return e.shiftKey ? { type: "maximize" } : null;
  // 터미널은 Tab을 셸에 보내므로, 터미널 밖으로 나가는 키가 따로 필요하다.
  if (e.code === "F6") return e.shiftKey ? null : { type: "leave" };
  const digit = /^Digit([1-8])$/.exec(e.code);
  if (!digit) return null;
  const index = Number(digit[1]) - 1;
  // Ctrl+Shift+N: 초점 패널의 세션을 N번 패널과 바꾼다.
  return e.shiftKey ? { type: "swap", index } : { type: "focus", index };
}

export type AppShortcut =
  | LayoutShortcut
  | { type: "settings" }
  | { type: "changes" }
  | { type: "newSession" }
  | { type: "closePane" }
  | { type: "cycle"; step: 1 | -1 }
  | { type: "nextWaiting" }
  | { type: "equalize" }
  | { type: "approve"; choice: 1 | 2 | 3 }
  | { type: "compact" }
  | { type: "quickSwitch" }
  | { type: "sidebar" };

/** 키를 받을 때 포커스가 있는 곳: 터미널(xterm), 일반 입력칸, 그 밖. */
export type Focus = "terminal" | "input" | "other";

export function focusOf(el: Element | null): Focus {
  if (el?.closest(".xterm")) return "terminal"; // xterm의 입력용 textarea도 여기
  return el?.matches("input, textarea, select, [contenteditable]:not([contenteditable=false])") ? "input" : "other";
}

/** 세션에 글을 써 넣는 단축키. 입력칸에서 쓰는 중이거나 IME 조합 중이면 가로채지 않는다. */
const WRITES_SESSION: AppShortcut["type"][] = ["approve", "compact"];

/** 터미널을 덮는 화면(홈·워크플로·옵시디언)에서 막는 것: 가려진 세션에 글을 쓰거나 뒤 화면 배치를 바꾸는 단축키. */
export const PAGE_BLOCKED: AppShortcut["type"][] = [...WRITES_SESSION, "closePane", "split", "focus", "swap", "maximize", "equalize", "leave", "changes"];

/**
 * 창이 화면을 덮고 있어 단축키를 적용하면 안 되는지. 대화상자와 전체를 덮는 창(설정·계정·변경 사항)에서는 모두 막고,
 * 터미널을 덮는 화면(홈·워크플로·옵시디언)에서는 보이지 않는 세션을 건드리는 것만 막는다(가려진 세션에 승인이 가지 않게).
 */
export function shortcutCovered(type: AppShortcut["type"], pageOpen: boolean, doc: ParentNode = document): boolean {
  if (doc.querySelector("dialog[open], [data-overlay]")) return true;
  return pageOpen && PAGE_BLOCKED.includes(type);
}

/**
 * 앱이 가져가는 단축키. 그 밖의 키는 터미널로 간다(`null`).
 * 터미널에 포커스가 있으면 표에서 `terminalFirst`인 키도 터미널로 보낸다.
 */
export function appShortcut(e: Key & { metaKey?: boolean; isComposing?: boolean }, focus: Focus = "other"): AppShortcut | null {
  const shortcut = judge(e);
  if (!shortcut) return null;
  if (focus === "terminal" && SHORTCUTS.some((r) => r.type === shortcut.type && r.terminalFirst)) return null;
  if (WRITES_SESSION.includes(shortcut.type) && (focus === "input" || e.isComposing)) return null;
  return shortcut;
}

function judge(e: Key & { metaKey?: boolean }): AppShortcut | null {
  if (e.type !== "keydown" || e.metaKey) return null;
  if (e.altKey && !e.ctrlKey && !e.shiftKey) {
    const digit = /^Digit([1-3])$/.exec(e.code);
    return digit ? { type: "approve", choice: Number(digit[1]) as 1 | 2 | 3 } : null;
  }
  const layout = layoutShortcut(e);
  if (layout) return layout;
  if (!e.ctrlKey || e.altKey) return null;
  const shift = e.shiftKey;
  switch (e.code) {
    case "Tab": return { type: "cycle", step: shift ? -1 : 1 };
    case "KeyK": return { type: shift ? "compact" : "quickSwitch" };
    case "KeyG": return shift ? { type: "changes" } : null;
    case "Equal": return shift ? { type: "equalize" } : null;
  }
  if (shift) return null;
  switch (e.code) {
    case "Comma": return { type: "settings" };
    case "KeyN": return { type: "newSession" };
    case "KeyW": return { type: "closePane" };
    case "KeyJ": return { type: "nextWaiting" };
    case "KeyB": return { type: "sidebar" };
  }
  return null;
}

export type ShortcutRow = {
  type: AppShortcut["type"];
  section: string;
  label: string;
  /** 설정 화면에 보이는 키. 시험이 이 글자를 키 입력으로 바꿔 `appShortcut`과 맞는지 본다. */
  keys: string[];
  /** 터미널 단축키와 겹치는 점. */
  note?: string;
  /** 셸·에이전트가 쓰는 키라 터미널에 포커스가 있으면 터미널로 보낸다. */
  terminalFirst?: boolean;
};

export const TERMINAL_FIRST_NOTE = "터미널에 포커스가 있으면 터미널로 보내요(Ctrl+F6으로 터미널 밖으로 나간 뒤 사용)";
const first = { terminalFirst: true, note: TERMINAL_FIRST_NOTE };

/** 설정 화면의 단축키 표. 실제 판정은 `appShortcut`이고, 둘이 어긋나지 않는지 시험이 확인한다. */
export const SHORTCUTS: ShortcutRow[] = [
  { type: "newSession", section: "세션", label: "새 세션", keys: ["Ctrl+N"], ...first },
  { type: "closePane", section: "세션", label: "패널 닫기(세션은 계속 실행)", keys: ["Ctrl+W"], ...first },
  { type: "cycle", section: "세션", label: "다음 · 이전 세션", keys: ["Ctrl+Tab", "Ctrl+Shift+Tab"] },
  { type: "nextWaiting", section: "세션", label: "승인 기다리는 세션으로 바로 가기", keys: ["Ctrl+J"], ...first },
  { type: "split", section: "화면 분할", label: "오른쪽으로 분할", keys: ["Ctrl+\\"] },
  { type: "split", section: "화면 분할", label: "아래로 분할", keys: ["Ctrl+Shift+\\"] },
  { type: "focus", section: "화면 분할", label: "패널로 이동", keys: ["Ctrl+1 ~ 8"] },
  { type: "swap", section: "화면 분할", label: "지금 패널을 그 번호 패널과 바꾸기", keys: ["Ctrl+Shift+1 ~ 8"] },
  { type: "maximize", section: "화면 분할", label: "지금 패널 크게 보기 · 되돌리기", keys: ["Ctrl+Shift+Enter"] },
  { type: "equalize", section: "화면 분할", label: "패널 크기 똑같이 맞추기", keys: ["Ctrl+Shift+="] },
  { type: "leave", section: "화면 분할", label: "터미널에서 레이아웃 단추로 나가기 · 돌아오기", keys: ["Ctrl+F6"] },
  { type: "approve", section: "에이전트", label: "승인 · 세션 동안 허용 · 거절", keys: ["Alt+1", "Alt+2", "Alt+3"],
    note: "승인 대기일 때만 가로채요. 아니면 터미널로 보내요" },
  { type: "compact", section: "에이전트", label: "/compact 보내기", keys: ["Ctrl+Shift+K"],
    note: "다음 지시 대기열에 넣어, 쉬는 중이 되면 보내요" },
  { type: "changes", section: "에이전트", label: "변경 사항 · 커밋 열기", keys: ["Ctrl+Shift+G"] },
  { type: "quickSwitch", section: "앱", label: "세션 · 명령 찾기", keys: ["Ctrl+K"], ...first },
  { type: "settings", section: "앱", label: "설정", keys: ["Ctrl+,"] },
  { type: "sidebar", section: "앱", label: "사이드바 숨기기 · 보이기", keys: ["Ctrl+B"], ...first },
];

/** 목록에서 `current` 다음(`step` 1)·이전(-1) 항목. 끝에서는 처음으로 돈다. 목록에 없으면 처음·끝부터. */
export function nextIn<T>(list: T[], current: T | undefined, step: 1 | -1): T | undefined {
  const i = current === undefined ? -1 : list.indexOf(current);
  if (i < 0) return step > 0 ? list[0] : list[list.length - 1];
  return list[(i + step + list.length) % list.length];
}

/** 붙여넣기 내용이 이미지뿐(글자 없음)인지. */
export function isImageOnlyPaste(data: Pick<DataTransfer, "items" | "getData"> | null): boolean {
  if (!data) return false;
  const hasImage = Array.from(data.items).some((i) => i.kind === "file" && i.type.startsWith("image/"));
  return hasImage && data.getData("text/plain") === "";
}
