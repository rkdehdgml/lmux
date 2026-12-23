import { type ReactNode, useState } from "react";
import type { SessionRecord, WorkflowRun } from "../api";
import type { AttentionItem } from "../AttentionList";
import { ChatMenu } from "../SideTop";
import type { WorkflowTurn } from "../workflow";
import { chatApi, type Room } from "./api";
import { Avatar } from "./Avatar";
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

function RoomRow({ room, chat, icon }: { room: Room; chat: Chat; icon: ReactNode }) {
  const here = chat.view.at === "room" && chat.room?.id === room.id;
  return (
    <button type="button" className="side-row" aria-current={here} onClick={() => chat.go({ at: "room", id: room.id })}>
      {icon}
      <span className="side-row-text">{room.name}</span>
      {room.asks.length > 0 ? <small className="chat-wait">확인 필요</small> : room.live ? <small className="dim">답하는 중</small> : null}
      {room.unread > 0 && <span className="count-badge" aria-label={`읽지 않은 글 ${room.unread}`}>{room.unread > 99 ? "99+" : room.unread}</span>}
    </button>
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
