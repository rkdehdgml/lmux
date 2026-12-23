import { type RefObject, useEffect } from "react";

/** 화면이 열리면 바로 쓸 수 있게 그 칸에 초점을 준다. */
export function useFirstFocus(target: RefObject<HTMLElement | null>, enabled = true): void {
  useEffect(() => {
    if (!enabled) return;
    const focus = () => target.current?.focus({ preventScroll: true });
    // 방향키로 채팅 탭에 왔으면 초점을 탭에 둔다.
    if (document.activeElement?.matches('[role="tab"]:focus-visible')) return;
    focus();
    // 대화방을 만드는 창이나 찾기 창이 닫히기 전에 열릴 수 있다. 창 뒤로는 초점이 가지 않으므로 닫힌 뒤에 준다.
    const modal = document.querySelector("dialog[open]");
    modal?.addEventListener("close", focus, { once: true });
    return () => modal?.removeEventListener("close", focus);
  }, [target, enabled]);
}
