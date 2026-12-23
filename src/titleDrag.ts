import { invoke } from "@tauri-apps/api/core";

const REGION = "data-tauri-drag-region";

/**
 * 제목 줄 끌기를 Tauri 기본 처리보다 먼저 받아 `window_drag`로 시작한다.
 * 기본 처리는 제목 줄을 톡 친 뒤 창이 더는 옮겨지지 않는 일이 있다(`window_drag.rs`).
 * 두 번 누르기(최대화)와 끌기 영역이 아닌 곳은 그대로 둔다.
 */
export function installTitleDrag(target: Window = window): () => void {
  const down = (e: MouseEvent) => {
    if (e.button !== 0 || e.detail !== 1) return;
    if (!(e.target instanceof HTMLElement) || !e.target.hasAttribute(REGION)) return;
    e.preventDefault(); // 터미널의 초점을 그대로 둔다
    e.stopImmediatePropagation();
    void invoke("window_drag");
  };
  target.addEventListener("mousedown", down, true);
  return () => target.removeEventListener("mousedown", down, true);
}
