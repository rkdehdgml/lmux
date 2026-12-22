import { useEffect, useRef } from "react";

/** 덮개 창의 Esc. 한글 조합 중이거나 위에 `<dialog>`가 열려 있으면 건드리지 않는다. 뒤 터미널로는 보내지 않는다. */
export default function useEsc(onEsc: () => void) {
  const handler = useRef(onEsc);
  handler.current = onEsc;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.isComposing || document.querySelector("dialog[open]")) return;
      e.preventDefault();
      e.stopPropagation();
      handler.current();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);
}
