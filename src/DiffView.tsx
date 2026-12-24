import { useEffect, useMemo, useRef, useState, type UIEvent } from "react";
import type { FileDiff } from "./api";
import { ChevronIcon } from "./icons";
import { type Block, changedPart, type Row, sideBySide } from "./sideBySide";

/** 한 줄 높이(px). changes.css의 `.diff-row`와 같아야 한다. */
const ROW = 20;
/** 화면 밖으로 더 그려 두는 줄 수. */
const EXTRA = 20;
const WORD = { del: "삭제", mod: "수정", add: "추가" };

/** 고정 폭 글꼴에서 차지하는 칸 수(한글은 두 칸, 탭은 네 칸으로 넉넉히 잡는다). */
const columns = (text: string) => {
  let n = 0;
  for (const c of text) n += c === "\t" ? 4 : c > "\u007f" ? 2 : 1;
  return n;
};

function Line({ row, side }: { row: Row; side: "left" | "right" }) {
  const mine = row[side];
  if (row.kind === "gap") return <div className="diff-row gap"><span className="diff-no" /><span>⋯ 같은 내용은 줄였어요</span></div>;
  if (!mine) return <div className="diff-row none" />;
  const part = row.kind === "mod" ? changedPart(row.left!.text, row.right!.text) : undefined;
  const end = part?.[side === "left" ? 1 : 2] ?? 0;
  return (
    <div className={`diff-row ${row.kind}`}>
      <span className="diff-no">{mine.no}</span>
      {part ? (
        <span>{mine.text.slice(0, part[0])}<mark>{mine.text.slice(part[0], end)}</mark>{mine.text.slice(end)}</span>
      ) : (
        <span>{mine.text}</span>
      )}
    </div>
  );
}

/** 왼쪽에 기존, 오른쪽에 지금 파일을 줄 맞춰 보인다. 두 칸은 함께 움직이고, 긴 파일도 보이는 줄만 그린다. */
export function DiffView({ diff, before, after }: { diff: FileDiff; before: string; after: string }) {
  const { rows, blocks } = useMemo(() => sideBySide(diff.text), [diff.text]);
  const width = useMemo(() => rows.reduce((max, r) => Math.max(max, columns(r.left?.text ?? ""), columns(r.right?.text ?? "")), 0), [rows]);
  const counts = useMemo(() => {
    const n = { del: 0, mod: 0, add: 0 };
    for (const b of blocks) n[b.kind] += b.n;
    return n;
  }, [blocks]);
  const panes = { left: useRef<HTMLDivElement>(null), right: useRef<HTMLDivElement>(null) };
  const [top, setTop] = useState(0);
  const [at, setAt] = useState(0);

  const go = (index: number) => {
    setAt(index);
    const y = Math.max(0, (blocks[index].at - 4) * ROW);
    for (const ref of [panes.left, panes.right]) if (ref.current) ref.current.scrollTop = y;
    setTop(y);
  };
  // 파일을 열면 첫 차이부터 보인다.
  useEffect(() => {
    if (blocks.length) go(0);
  }, [blocks]);

  const onScroll = (from: "left" | "right") => (e: UIEvent<HTMLDivElement>) => {
    const other = panes[from === "left" ? "right" : "left"].current;
    const { scrollTop, scrollLeft } = e.currentTarget;
    if (other && other.scrollTop !== scrollTop) other.scrollTop = scrollTop;
    if (other && other.scrollLeft !== scrollLeft) other.scrollLeft = scrollLeft;
    setTop(scrollTop);
  };

  if (rows.length === 0 && diff.partial) return <p className="changes-empty">파일이 너무 커서 비교를 보여 주지 않아요.</p>;
  if (rows.length === 0) {
    return <p className="changes-empty">{diff.eolChanged ? "글자는 같고 줄 끝 문자(CRLF·LF)만 바뀌었어요." : "기존 파일과 달라진 내용이 없어요."}</p>;
  }
  const first = Math.max(0, Math.floor(top / ROW) - EXTRA);
  const last = first + Math.ceil(window.innerHeight / ROW) + EXTRA * 2;
  const shown = rows.slice(first, last);
  /** 왼쪽과 오른쪽을 잇는 점선의 높이: 차이 덩어리의 가운데. 덩어리가 화면보다 길면 보이는 쪽으로 당긴다. */
  const middle = (b: Block) => {
    const [from, to] = [b.at * ROW - top + ROW / 2, (b.at + b.n) * ROW - top - ROW / 2];
    const seen = Math.min(Math.max((from + to) / 2, ROW / 2), (panes.left.current?.clientHeight || window.innerHeight) - ROW / 2);
    return Math.min(Math.max(seen, from), to);
  };
  const pane = (side: "left" | "right", label: string) => (
    <div className={`diff-side ${side}`}>
      <div className="diff-label">{label}</div>
      <div className="diff-pane" ref={panes[side]} role="region" aria-label={label} tabIndex={0} onScroll={onScroll(side)}>
        <div className="diff-lines" style={{ height: rows.length * ROW, minWidth: `calc(${width}ch + 72px)` }}>
          <div style={{ transform: `translateY(${first * ROW}px)` }}>
            {shown.map((row, i) => <Line key={first + i} row={row} side={side} />)}
          </div>
        </div>
      </div>
    </div>
  );
  return (
    <>
      <div className="diff-bar">
        {(["del", "mod", "add"] as const).filter((k) => counts[k]).map((k) => (
          <span key={k} className="diff-count"><b className={`diff-word ${k}`}>{WORD[k]}</b> {counts[k]}줄</span>
        ))}
        <button type="button" className="btn ghost icon-btn diff-prev" aria-label="이전 차이" title="이전 차이" disabled={at <= 0} onClick={() => go(at - 1)}><ChevronIcon /></button>
        <button type="button" className="btn ghost icon-btn diff-next" aria-label="다음 차이" title="다음 차이" disabled={at >= blocks.length - 1} onClick={() => go(at + 1)}><ChevronIcon /></button>
        <span role="status" aria-label={`차이 ${at + 1} / ${blocks.length}`}>{blocks.length ? `${at + 1} / ${blocks.length}` : 0}</span>
        {diff.partial && <span className="changes-note">파일이 커서 바뀐 곳 둘레만 보여요.</span>}
        {diff.eolChanged && <span className="changes-note">줄 끝 문자(CRLF·LF)만 바뀐 줄이 더 있어요. 커밋에는 들어가요.</span>}
      </div>
      <div className="diff-sides">
        {pane("left", before)}
        <div className="diff-gutter" aria-hidden="true">
          <div className="diff-label" />
          <div className="diff-links">
            {blocks.map((b, i) => (b.at + b.n < first || b.at > last ? null : (
              <div key={b.at} className={`diff-link diff-word ${b.kind}${i === at ? " now" : ""}`} style={{ top: middle(b) }}><span>{WORD[b.kind]}</span></div>
            )))}
          </div>
        </div>
        {pane("right", after)}
      </div>
    </>
  );
}
