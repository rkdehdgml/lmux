import { useCallback, useRef } from "react";
import type { Project, WorkflowRun } from "../api";
import { Dialog } from "../Dialog";
import { PanelIcon } from "../icons";
import { BotForm } from "./BotForm";
import { ChatLog } from "./ChatLog";
import { Composer, type ComposerHandle } from "./Composer";
import type { FlowStart } from "./FlowTab";
import { RoomPanel } from "./RoomPanel";
import { AGENT_LABEL, folderName, membersOf } from "./rules";
import { botById, type Chat } from "./useChat";
import "./chat.css";

type Props = {
  chat: Chat;
  /** 다른 화면에 있는 동안. 저장하지 않은 봇 설정이 남아 있으면 지우지 않고 숨기기만 한다. */
  hidden: boolean;
  projects: Project[];
  runs: WorkflowRun[];
  flowEnabled: boolean;
  onNewRoom: () => void;
  onStartFlow: (start: FlowStart) => Promise<void>;
};

/** 채팅의 가운데: 대화방(머리글·대화·입력 칸)과 오른쪽 설정, 또는 봇 설정. */
export function ChatMain({ chat, hidden, projects, runs, flowEnabled, onNewRoom, onStartFlow }: Props) {
  const composer = useRef<ComposerHandle>(null);
  const panelButton = useRef<HTMLButtonElement>(null);
  const { room, view, bots, setFlowText, setPanel } = chat;
  const roomId = room?.id;
  const onReply = useCallback((name: string) => composer.current?.insert(`@${name}`), []);
  const onFlow = useCallback((text: string) => {
    if (roomId) setFlowText(roomId, { text, picked: true });
    setPanel("flow");
  }, [roomId, setFlowText, setPanel]);
  const folderLabel = (folder: string) => (folder ? (projects.find((p) => p.path === folder)?.name ?? folderName(folder)) : "폴더 없음");

  const members = room ? membersOf(room, bots) : [];
  const directLabel = members[0] ? `${AGENT_LABEL[members[0].agent]}와 1:1` : "지운 봇과 1:1";
  const bot = view.at === "bot" ? botById(bots, view.id) : undefined;
  return (
    <div className="chat-view" hidden={hidden}>
      {view.at === "bot" ? (
        <section className="chat-main" aria-label="봇 설정">
          <BotForm key={bot ? JSON.stringify(bot) : "new"} chat={chat} bot={bot} projects={projects} />
        </section>
      ) : room ? (
        <>
          <section className="chat-main" aria-label={`대화방 ${room.name}`}>
            <header className="chat-head">
              <span className={`dot ${room.asks.length ? "waiting" : room.live ? "working" : "idle"}`} />
              <b>{room.name}</b>
              <small>{room.direct ? directLabel : `나와 봇 ${members.length}`}</small>
              <span className="grow" />
              <button ref={panelButton} type="button" className="btn ghost icon-btn" aria-label="대화방 설정" title="대화방 설정" aria-pressed={!!chat.panel} onClick={() => setPanel((p) => (p ? undefined : "bots"))}><PanelIcon /></button>
            </header>
            <ChatLog key={room.id} chat={chat} room={room} onReply={onReply} onFlow={onFlow} />
            <Composer key={`c:${room.id}`} ref={composer} chat={chat} room={room} members={members} folderLabel={folderLabel} onMode={(mode) => void chat.saveRoom(room.id, () => ({ mode }))} />
          </section>
          {chat.panel && <RoomPanel chat={chat} room={room} projects={projects} runs={runs} flowEnabled={flowEnabled} onStartFlow={onStartFlow} onClose={() => { setPanel(undefined); panelButton.current?.focus(); }} />}
        </>
      ) : (
        <section className="chat-main" aria-label="채팅">
          {!chat.ready && chat.broken && (
            <div className="chat-empty" role="alert">
              <h1>대화를 읽지 못했어요</h1>
              <p className="muted">{chat.broken}</p>
              <button type="button" className="btn primary" onClick={() => void chat.refresh()}>다시 읽기</button>
            </div>
          )}
          {chat.ready && (
            <div className="chat-empty">
              <h1>봇을 모아 대화방을 만들어 보세요</h1>
              <p className="muted">봇마다 에이전트, 스킬, 지침을 다르게 정할 수 있어요.</p>
              {bots.length ? <button type="button" className="btn primary" onClick={onNewRoom}>새 대화방</button> : <button type="button" className="btn primary" onClick={() => chat.go({ at: "bot" })}>첫 봇 만들기</button>}
            </div>
          )}
        </section>
      )}
      {chat.leaving && (
        <Dialog title="저장하지 않은 봇 설정이 있어요" description="고친 내용을 버리고 이동할까요?" submit="버리고 이동" danger onClose={() => chat.setLeaving(undefined)} onSubmit={async () => {
          if (chat.leaving) chat.go(chat.leaving, true);
        }} />
      )}
    </div>
  );
}
