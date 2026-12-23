import { useEffect, useRef } from "react";
import { holdFit, releaseFit } from "./fitGate";

const KEY = "lmux.sidebarWidth";
export const SIDE_MIN = 220;
export const SIDE_MAX = 420;
const DEFAULT = 268;
const clamp = (w: number) => Math.min(SIDE_MAX, Math.max(SIDE_MIN, Math.round(w)));

/** 저장한 사이드바 폭. 없거나 깨졌으면 기본값. */
export function loadSideWidth(): number {
  try {
    const raw = localStorage.getItem(KEY);
    const n = raw === null ? NaN : Number(raw);
    return Number.isFinite(n) ? clamp(n) : DEFAULT;
  } catch {
    return DEFAULT;
  }
}

function save(w: number) {
  try {
    localStorage.setItem(KEY, String(w));
  } catch {
    // 저장 못 해도 이번 실행에서는 그대로 쓴다
  }
}

/** 사이드바와 작업 영역 사이 경계선. 끄는 동안에는 터미널 크기를 맞추지 않고 놓을 때 한 번만 맞춘다. */
export function SidebarGrip({ width, onWidth }: { width: number; onWidth: (w: number) => void }) {
  const drag = useRef<{ x: number; from: number; last: number } | null>(null);
  const end = () => {
    if (!drag.current) return;
    save(drag.current.last);
    drag.current = null;
    // 새 폭이 그려진 뒤에 맞춘다.
    requestAnimationFrame(releaseFit);
  };
  // 끄는 중에 사이드바가 사라져도 멈춘 채로 남지 않게 한다.
  useEffect(
    () => () => {
      if (drag.current) releaseFit();
      drag.current = null;
    },
    [],
  );
  const set = (w: number) => {
    const next = clamp(w);
    onWidth(next);
    save(next);
  };
  return (
    <div
      className="side-grip"
      role="separator"
      aria-orientation="vertical"
      aria-label="사이드바 폭"
      aria-valuemin={SIDE_MIN}
      aria-valuemax={SIDE_MAX}
      aria-valuenow={width}
      tabIndex={0}
      onPointerDown={(e) => {
        if (e.button !== 0 || drag.current) return;
        e.preventDefault();
        e.currentTarget.setPointerCapture(e.pointerId);
        drag.current = { x: e.clientX, from: width, last: width };
        holdFit();
      }}
      onPointerMove={(e) => {
        const d = drag.current;
        if (!d) return;
        d.last = clamp(d.from + e.clientX - d.x);
        onWidth(d.last);
      }}
      onPointerUp={end}
      onPointerCancel={end}
      onLostPointerCapture={end}
      onDoubleClick={() => set(DEFAULT)}
      onKeyDown={(e) => {
        const step = e.key === "ArrowLeft" ? -10 : e.key === "ArrowRight" ? 10 : 0;
        if (!step) return;
        e.preventDefault();
        set(width + step);
      }}
    />
  );
}
