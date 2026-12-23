import { Fragment, memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import { WorkflowIcon } from "../icons";
import { showHidden } from "../workflowJson";
import { type Bot, chatApi, type Message, type Room } from "./api";
import { Avatar } from "./Avatar";
import { RichText } from "./RichText";
import { AGENT_LABEL, codeText, dayText, timeText } from "./rules";
import { botById, type Chat } from "./useChat";

/** 이만큼(px) 안쪽이면 맨 아래를 보고 있는 것으로 본다. */
const NEAR_END = 80;
const ASK_RESULT: Record<string, string> = { allowed: "허용했어요", denied: "거절했어요", expired: "답하기 전에 끝났어요" };

type ItemProps = {
  m: Message;
  room: Room;
  bots: Bot[];
  act: Chat["act"];
  onReply: (name: string) => void;
  onFlow: (text: string) => void;
};

/** 누르는 동안 다시 눌리지 않는 단추 묶음. */
function Choices({ items }: { items: { label: string; primary?: boolean; run: () => Promise<unknown> }[] }) {
  const [busy, setBusy] = useState(false);
  return (
    <div className="chat-choices">
      {items.map((i) => (
        <button
          key={i.label}
          type="button"
          className={`btn${i.primary ? " primary" : ""}`}
          disabled={busy}
          onClick={() => {
            setBusy(true);
            void i.run().finally(() => setBusy(false));
          }}
        >
          {i.label}
        </button>
      ))}
    </div>
  );
}

function AskCard({ m, room, act }: Pick<ItemProps, "m" | "room" | "act">) {
  const waiting = m.state === "waiting";
  return (
    <div className={`chat-ask${waiting ? "" : " done"}`}>
      {showHidden(m.text)}
      {m.code && <pre tabIndex={0} aria-label="허락을 묻는 내용">{codeText(m.code)}</pre>}
      {waiting ? (
        <Choices items={[
          { label: "이번만 허용", primary: true, run: () => act(chatApi.answer(room.id, m.seq, true)) },
          { label: "거절", run: () => act(chatApi.answer(room.id, m.seq, false)) },
        ]} />
      ) : (
        <span className={m.state === "allowed" ? "chat-ok" : "dim"}>{ASK_RESULT[m.state ?? ""] ?? ""}</span>
      )}
    </div>
  );
}

function FailCard({ m, room, act }: Pick<ItemProps, "m" | "room" | "act">) {
  return (
    <div className="chat-fail">
      <b>답하지 못했어요</b>
      <div>{m.text}</div>
      {m.state === "waiting" ? <Choices items={[{ label: "다시 시도", run: () => act(chatApi.retry(room.id, m.seq)) }]} /> : m.state === "done" && <span className="dim">다시 부탁했어요</span>}
    </div>
  );
}

function ConfirmCard({ m, room, act }: Pick<ItemProps, "m" | "room" | "act">) {
  return (
    <div className="chat-msg">
      <span className="chat-av plain" aria-hidden="true"><WorkflowIcon /></span>
      <div>
        <span className="chat-who">워크플로</span>
        <time>{timeText(m.at)}</time>
        <div className={`chat-ask${m.state === "waiting" ? "" : " done"}`}>
          {m.text}
          {m.state === "waiting" ? <Choices items={[{ label: "확인하고 마치기", primary: true, run: () => act(chatApi.confirm(room.id, m.seq)) }]} /> : <div className={m.state === "done" ? "chat-ok" : "dim"}>{m.state === "done" ? "확인했어요" : "지나간 확인이에요"}</div>}
        </div>
      </div>
    </div>
  );
}

const Item = memo(function Item({ m, room, bots, act, onReply, onFlow }: ItemProps) {
  if (m.kind === "note") return <div className="chat-sys">{m.text}</div>;
  if (m.kind === "limit")
    return (
      <div className="chat-sys">
        {m.text}
        {m.state === "waiting" && <Choices items={[
          { label: `${room.limit}번 더 하기`, run: () => act(chatApi.goOn(room.id, m.seq, true)) },
          { label: "여기까지", run: () => act(chatApi.goOn(room.id, m.seq, false)) },
        ]} />}
      </div>
    );
  if (m.kind === "confirm") return <ConfirmCard m={m} room={room} act={act} />;
  if (m.kind === "user")
    return (
      <div className="chat-msg me">
        <div>
          <RichText text={m.text} bots={bots} />
          <div className="chat-acts">
            <time>{timeText(m.at)}</time>
            <button type="button" onClick={() => onFlow(m.text)}>워크플로로 보내기</button>
          </div>
        </div>
      </div>
    );
  const name = botById(bots, m.from)?.name ?? m.name ?? "지운 봇";
  return (
    <div className="chat-msg">
      <Avatar name={name} color={m.color} />
      <div>
        <span className="chat-who">{name}</span>
        <span className="chat-agent">{m.agent && AGENT_LABEL[m.agent]} </span>
        <time>{timeText(m.at)}</time>
        {m.kind === "ask" ? <AskCard m={m} room={room} act={act} /> : m.kind === "fail" ? <FailCard m={m} room={room} act={act} /> : (
          <>
            <RichText text={m.text} bots={bots} />
            <div className="chat-acts">
              {!room.direct && room.bots.includes(m.from ?? "") && <button type="button" onClick={() => onReply(name)}>답하기</button>}
              <button type="button" onClick={() => onFlow(m.text)}>워크플로로 보내기</button>
            </div>
          </>
        )}
      </div>
    </div>
  );
});

function Typing({ bot, room }: { bot: Bot; room: Room }) {
  const asking = room.asks.length > 0;
  const note = room.live?.waitingFolder ? "다른 봇이 같은 폴더를 고치고 있어서 기다려요" : asking ? "허락을 기다려요" : room.live?.note || "답을 쓰고 있어요";
  return (
    <div className="chat-msg">
      <Avatar name={bot.name} color={bot.color} />
      <div>
        <span className="chat-who">{bot.name}</span>
        <span className="chat-agent">{note}</span>
        {!asking && <div className="chat-typing" aria-hidden="true"><i /><i /><i /></div>}
      </div>
    </div>
  );
}

type Props = { chat: Chat; room: Room; onReply: (name: string) => void; onFlow: (text: string) => void };

/** 대화 내용. 맨 아래를 보고 있을 때만 새 글을 따라 내려간다. */
export function ChatLog({ chat, room, onReply, onFlow }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  /** 이전 글을 앞에 붙이기 전의 높이. 붙인 뒤에도 보던 글이 제자리에 있게 한다. */
  const before = useRef<number | null>(null);
  const [older, setOlder] = useState(false);
  const { messages, more, loaded, failed } = chat.log;
  const writer = room.live ? botById(chat.bots, room.live.bot) : undefined;
  const first = messages[0]?.seq;
  const last = messages[messages.length - 1];
  const mine = last?.kind === "user" ? last.seq : undefined;

  useLayoutEffect(() => {
    const el = box.current;
    if (el && before.current !== null) el.scrollTop += el.scrollHeight - before.current;
    before.current = null;
  }, [first]);
  useLayoutEffect(() => {
    const el = box.current;
    if (el && atEnd.current) el.scrollTop = el.scrollHeight;
  }, [messages, writer, room.live?.note, loaded]);
  // 내가 글을 보내면 어디를 보고 있었든 맨 아래로 간다.
  useLayoutEffect(() => {
    const el = box.current;
    if (el && mine) el.scrollTop = el.scrollHeight;
  }, [mine]);
  // 창 크기나 아래 입력 칸 높이가 바뀌어도 맨 아래를 지킨다.
  useEffect(() => {
    const el = box.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(() => {
      if (atEnd.current) el.scrollTop = el.scrollHeight;
    });
    watch.observe(el);
    return () => watch.disconnect();
  }, []);

  const loadOlder = () => {
    before.current = box.current?.scrollHeight ?? null;
    setOlder(true);
    void chat.loadOlder().finally(() => setOlder(false));
  };

  return (
    <div
      ref={box}
      className="chat-log"
      role="log"
      aria-live="polite"
      aria-label="대화 내용"
      tabIndex={0}
      onScroll={(e) => {
        const el = e.currentTarget;
        atEnd.current = el.scrollHeight - el.scrollTop - el.clientHeight < NEAR_END;
      }}
    >
      {more && <div className="chat-sys"><button type="button" className="btn" disabled={older} onClick={loadOlder}>이전 대화 더 보기</button></div>}
      {messages.map((m, i) => (
        <Fragment key={m.seq}>
          {(i === 0 || dayText(messages[i - 1].at) !== dayText(m.at)) && <div className="chat-sys chat-day">{dayText(m.at)}</div>}
          <Item m={m} room={room} bots={chat.bots} act={chat.act} onReply={onReply} onFlow={onFlow} />
        </Fragment>
      ))}
      {writer && <Typing bot={writer} room={room} />}
      {failed && <div className="chat-sys" role="alert">대화를 읽지 못했어요. <Choices items={[{ label: "다시 읽기", run: chat.reload }]} /></div>}
      {loaded && messages.length === 0 && !writer && <div className="chat-sys">첫 메시지를 보내 보세요.</div>}
    </div>
  );
}
