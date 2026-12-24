import { type KeyboardEvent, type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import type { SessionRecord, WorkflowRun } from "../api";
import type { AttentionItem } from "../AttentionList";
import { ChatMenu } from "../SideTop";
import type { WorkflowTurn } from "../workflow";
import { chatApi, type Room } from "./api";
import { Avatar } from "./Avatar";
import { DeleteRoom, RenameRoom } from "./RoomDialogs";
import { AGENT_LABEL, colorOf, membersOf, shellOf, showsWhole } from "./rules";
import { botById, type Chat } from "./useChat";

type Props = {
  chat: Chat;
  /** 답을 기다리는 터미널 세션과 워크플로. 내용이 여기 다 보이지 않으므로 그 자리로 데려가기만 한다. */
  waiting: AttentionItem[];
  turns: WorkflowTurn[];
  onOpenSession: (session: SessionRecord) => void;
  onOpenRun: (run: WorkflowRun) => void;
  onNewRoom: () => void;
  onFind: () => void;
};

type NeedProps = { title: string; text: string; allow?: () => void; busy?: boolean; onOpen: () => void };

function NeedItem({ title, text, allow, busy, onOpen }: NeedProps) {
  return (
    <div className="chat-need-row">
      <button type="button" className="chat-need-what" onClick={onOpen}>
        <b>{title}</b>
        <small className={allow ? "whole" : undefined}>{text}</small>
      </button>
      {allow ? (
        <button type="button" className="btn primary" aria-label={`${title}: 이번만 허용`} disabled={busy} onClick={(e) => e.detail < 2 && allow()}>허용</button>
      ) : (
        <button type="button" className="btn" aria-label={`${title}: 보기`} onClick={onOpen}>보기</button>
      )}
    </div>
  );
}

/** 대화방 줄의 메뉴. 오른쪽 클릭이나 ⋯로 연다. */
function RoomMenu({ room, at, onPick, onClose }: { room: Room; at: { x: number; y: number }; onPick: (what: "rename" | "settings" | "delete") => void; onClose: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    box.current?.querySelector("button")?.focus();
    const away = (e: PointerEvent) => !box.current?.contains(e.target as Node) && !(e.target as Element).closest?.('.chat-more[aria-expanded="true"]') && onClose();
    document.addEventListener("pointerdown", away);
    window.addEventListener("blur", onClose);
    return () => {
      document.removeEventListener("pointerdown", away);
      window.removeEventListener("blur", onClose);
    };
  }, [onClose]);
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape" || e.key === "Tab") {
      e.preventDefault();
      e.stopPropagation();
      return onClose();
    }
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const items = [...(box.current?.querySelectorAll("button") ?? [])];
    items[(items.indexOf(document.activeElement as HTMLButtonElement) + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
  };
  return (
    <div ref={box} className="chat-room-menu" role="menu" aria-label={`${room.name} 메뉴`} style={{ left: at.x, top: Math.min(at.y, window.innerHeight - 124) }} onKeyDown={onKey}>
      {!room.direct && <button type="button" role="menuitem" onClick={() => onPick("rename")}>이름 바꾸기</button>}
      <button type="button" role="menuitem" onClick={() => onPick("settings")}>대화방 설정</button>
      <button type="button" role="menuitem" className="danger" onClick={() => onPick("delete")}>대화방 삭제</button>
    </div>
  );
}

function RoomRow({ room, chat, icon }: { room: Room; chat: Chat; icon: ReactNode }) {
  const here = chat.view.at === "room" && chat.room?.id === room.id;
  const [menu, setMenu] = useState<{ x: number; y: number }>();
  const [open, setOpen] = useState<"rename" | "delete">();
  const more = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => {
    setMenu(undefined);
    more.current?.focus();
  }, []);
  const pick = (what: "rename" | "settings" | "delete") => {
    close();
    if (what !== "settings") return setOpen(what);
    chat.go({ at: "room", id: room.id });
    chat.setPanel("bots");
  };
  return (
    <div className="chat-room-row">
    <button type="button" className="side-row" aria-current={here} onContextMenu={(e) => { e.preventDefault(); setMenu({ x: e.clientX, y: e.clientY }); }} onClick={() => chat.go({ at: "room", id: room.id })}>
      {icon}
      <span className="side-row-text">{room.name}</span>
      {room.asks.length > 0 ? <small className="chat-wait">확인 필요</small> : room.live ? <small className="dim">답하는 중</small> : null}
      {room.unread > 0 && <span className="count-badge" aria-label={`읽지 않은 글 ${room.unread}`}>{room.unread > 99 ? "99+" : room.unread}</span>}
    </button>
    <button ref={more} type="button" className="chat-more" aria-label={`대화방 메뉴: ${room.name}`} title="이름 바꾸기, 설정, 삭제" aria-haspopup="menu" aria-expanded={!!menu} onClick={(e) => { if (menu) return close(); const r = e.currentTarget.getBoundingClientRect(); setMenu({ x: r.left, y: r.bottom + 4 }); }}>⋯</button>
    {menu && <RoomMenu room={room} at={menu} onPick={pick} onClose={close} />}
    {open === "rename" && <RenameRoom chat={chat} room={room} onClose={() => setOpen(undefined)} />}
    {open === "delete" && <DeleteRoom chat={chat} room={room} onClose={() => setOpen(undefined)} />}
    </div>
  );
}

/** 채팅의 왼쪽: 메뉴, 확인이 필요한 일, 대화방, 봇. */
export function ChatSidebar({ chat, waiting, turns, onOpenSession, onOpenRun, onNewRoom, onFind }: Props) {
  const { bots, rooms, asks } = chat;
  // 허용하면 다음 일이 같은 자리로 올라온다. 두 번 눌러 읽지 않은 것까지 허용하지 않게 목록 전체를 잠근다.
  const [allowing, setAllowing] = useState(false);
  const allow = async (room: string, seq: number) => {
    setAllowing(true);
    await chat.act(chatApi.answer(room, seq, true));
    await chat.refresh();
    setAllowing(false);
  };
  const count = asks.length + waiting.length + turns.length;
  const groups = rooms.filter((r) => !r.direct);
  const directs = rooms.filter((r) => r.direct);
  const current = chat.view.at === "bot" ? chat.view.id : undefined;
  return (
    <>
      <ChatMenu noBots={bots.length === 0} onNewRoom={onNewRoom} onNewBot={() => chat.go({ at: "bot" })} onFind={onFind} />
      {count > 0 && (
        <section className="chat-need" aria-label={`확인 필요 ${count}`}>
          <h2>확인 필요 {count}</h2>
          {asks.map(({ room, message: m }) => (
            <NeedItem
              key={`${room.id}:${m.seq}`}
              title={room.name}
              text={[!room.direct && `${m.name}:`, m.code && shellOf(m) && `${shellOf(m)} ·`, m.code?.split("\n")[0] || m.text].filter(Boolean).join(" ")}
              allow={showsWhole(m) ? () => void allow(room.id, m.seq) : undefined}
              busy={allowing}
              onOpen={() => chat.go({ at: "room", id: room.id })}
            />
          ))}
          {waiting.map((w) => <NeedItem key={w.session.id} title={w.session.name} text={w.text} onOpen={() => onOpenSession(w.session)} />)}
          {turns.map((t) => <NeedItem key={`${t.run.key}:${t.nodeId ?? "hold"}`} title={t.run.workflow.name} text={t.text} onOpen={() => onOpenRun(t.run)} />)}
        </section>
      )}
      <div className="chat-list">
        <h2 className="chat-label">단톡방</h2>
        {groups.map((r) => (
          <RoomRow key={r.id} room={r} chat={chat} icon={<span className="chat-stack" aria-hidden="true">{membersOf(r, bots).slice(0, 4).map((b) => <i key={b.id} style={{ background: colorOf(b.color) }} />)}</span>} />
        ))}
        {chat.ready && groups.length === 0 && <p className="chat-none">단톡방이 없어요.</p>}
        <h2 className="chat-label">1:1 대화</h2>
        {directs.map((r) => {
          const bot = botById(bots, r.bots[0]);
          return <RoomRow key={r.id} room={r} chat={chat} icon={<Avatar small name={r.name} color={bot?.color ?? 0} />} />;
        })}
        {chat.ready && directs.length === 0 && <p className="chat-none">봇 설정에서 시작할 수 있어요.</p>}
        <h2 className="chat-label">봇</h2>
        {bots.map((b) => (
          <button key={b.id} type="button" className="side-row" aria-current={current === b.id} title={`${b.name} 설정`} onClick={() => chat.go({ at: "bot", id: b.id })}>
            <Avatar small name={b.name} color={b.color} />
            <span className="side-row-text">{b.name}</span>
            <small className="dim">{AGENT_LABEL[b.agent]}</small>
          </button>
        ))}
        {chat.ready && bots.length === 0 && <p className="chat-none">봇이 없어요.</p>}
      </div>
    </>
  );
}
