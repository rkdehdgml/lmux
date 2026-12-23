import { type RefObject, useLayoutEffect, useRef } from "react";

/**
 * 저장하는 동안 막아 둔(`inert`) 칸은 초점을 잃는다. 저장을 시작할 때 돌려받은 함수를 부르면 초점이 있던 자리를 기억했다가,
 * 실패(`failure`)하면 바로 고칠 수 있게 돌려준다. 실패를 알리는 렌더에서 칸이 다시 열려 있어야 한다.
 */
export function useHeldFocus(box: RefObject<HTMLElement | null>, failure: unknown): () => void {
  const held = useRef<Element>(null);
  useLayoutEffect(() => {
    if (failure && !box.current?.contains(document.activeElement) && held.current instanceof HTMLElement) held.current.focus();
  }, [box, failure]);
  return () => {
    held.current = document.activeElement;
  };
}
