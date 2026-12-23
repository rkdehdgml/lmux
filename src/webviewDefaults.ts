/** 글을 고치거나 복사할 수 있는 곳(입력칸·터미널)에서는 붙여넣기·복사 메뉴가 쓸모 있어 남긴다. */
const EDITS = "input, textarea, [contenteditable]:not([contenteditable=false]), .xterm";

/**
 * 웹뷰가 브라우저처럼 구는 것을 막는다. "새로 고침"(메뉴·F5·Ctrl+R)은 쓰던 글과 열어 둔 창을 통째로 날린다.
 * 터미널의 Ctrl+R(기록 찾기)과 F5는 셸이 받아야 하므로 전파는 막지 않고 기본 동작만 취소한다.
 */
export function blockWebviewDefaults(target: Window = window): () => void {
  const menu = (e: MouseEvent) => {
    const inText = e.target instanceof Element && e.target.closest(EDITS) !== null;
    if (!inText && !target.getSelection()?.toString()) e.preventDefault();
  };
  const key = (e: KeyboardEvent) => {
    const reload = e.code === "F5" || (e.code === "KeyR" && e.ctrlKey && !e.altKey);
    if (reload) e.preventDefault();
  };
  target.addEventListener("contextmenu", menu);
  target.addEventListener("keydown", key);
  return () => {
    target.removeEventListener("contextmenu", menu);
    target.removeEventListener("keydown", key);
  };
}
