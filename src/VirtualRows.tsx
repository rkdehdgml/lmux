import { type ReactNode, useState } from "react";

/** 한 줄 높이(px). changes.css의 `.tree-row`와 같아야 한다. */
const ROW = 28;
const EXTRA = 10;

/** 파일이 수만 개여도 보이는 줄만 그린다. */
export function VirtualRows<T>({ rows, label, className, render }: { rows: T[]; label: string; className?: string; render: (row: T) => ReactNode }) {
  const [top, setTop] = useState(0);
  const count = Math.ceil(window.innerHeight / ROW) + EXTRA * 2;
  const first = Math.max(0, Math.min(Math.floor(top / ROW) - EXTRA, rows.length - count));
  return (
    <div className={className} role="group" aria-label={label} onScroll={(e) => setTop(e.currentTarget.scrollTop)}>
      <div style={{ height: rows.length * ROW, overflow: "clip" }}>
        <div style={{ transform: `translateY(${first * ROW}px)` }}>{rows.slice(first, first + count).map(render)}</div>
      </div>
    </div>
  );
}
