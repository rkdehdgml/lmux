import { useEffect, useRef } from "react";
import type { SessionRecord, WorkflowRun } from "./api";
import type { AttentionItem } from "./AttentionList";
import type { ChatAsk } from "./chat/useChat";
import type { WorkflowTurn } from "./workflow";

type Props = {
  items: AttentionItem[];
  turns: WorkflowTurn[];
  onOpenSession: (session: SessionRecord) => void;
  onOpenRun: (run: WorkflowRun) => void;
  /** 채팅에서 허락을 기다리는 봇. */
  asks: ChatAsk[];
  onOpenRoom: (room: string) => void;
  onClose: () => void;
};

/** "확인 필요" 목록. 내용을 보지 않고 답하는 일을 막으려고 승인·확인 단추는 두지 않고, 그 자리로 데려가기만 한다. */
export function NeedList({ items, turns, onOpenSession, onOpenRun, asks, onOpenRoom, onClose }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current!;
    if (!dialog.open) dialog.showModal();
    // "확인" 단추 바로 아래에, 오른쪽 끝을 맞춰 띄운다. 단추가 화면 밖이면(아주 좁은 창) 여백만 둔다.
    const anchor = document.querySelector("[data-need-anchor]")?.getBoundingClientRect();
    if (anchor) {
      dialog.style.marginTop = `${Math.round(anchor.bottom + 6)}px`;
      dialog.style.marginRight = `${Math.max(12, Math.round(window.innerWidth - anchor.right))}px`;
    }
    return () => dialog.close();
  }, []);
  const session = (item: AttentionItem) => (
    <button key={`${item.kind}:${item.session.id}`} type="button" className="need-row" onClick={() => onOpenSession(item.session)}>
      <span className={`dot ${item.kind === "exited" ? "failed" : item.kind}`} />
      <span className="need-name">{item.session.name}</span>
      <span className="need-why">{item.text}</span>
    </button>
  );
  return (
    <dialog
      ref={ref}
      className="need-list"
      aria-label="확인 필요"
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onClick={(e) => e.target === ref.current && onClose()}
    >
      <div className="need-body">
        <h2>확인 필요</h2>
        {items.length + turns.length + asks.length === 0 && <p className="dim">지금 확인할 것이 없어요.</p>}
        {items.filter((i) => i.kind === "waiting").map(session)}
        {asks.map(({ room, message: m }) => (
          <button key={`${room.id}:${m.seq}`} type="button" className="need-row" onClick={() => onOpenRoom(room.id)}>
            <span className="dot waiting" />
            <span className="need-name">{room.name}</span>
            <span className="need-why">{m.name}: 허락을 기다려요</span>
          </button>
        ))}
        {turns.map((t) => (
          <button key={`${t.run.key}:${t.nodeId ?? "hold"}`} type="button" className="need-row" onClick={() => onOpenRun(t.run)}>
            <span className="dot waiting" />
            <span className="need-name">{t.run.workflow.name}</span>
            <span className="need-why">{t.text}</span>
          </button>
        ))}
        {items.filter((i) => i.kind !== "waiting").map(session)}
      </div>
    </dialog>
  );
}
