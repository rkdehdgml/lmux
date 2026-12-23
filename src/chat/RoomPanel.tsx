import { type KeyboardEvent, useEffect, useRef, useState } from "react";
import type { Project, WorkflowRun } from "../api";
import { CloseIcon } from "../icons";
import type { Room } from "./api";
import { Avatar } from "./Avatar";
import { type FlowStart, FlowTab } from "./FlowTab";
import { DeleteRoom, Invite } from "./RoomDialogs";
import { AGENT_LABEL, MAX_LIMIT, MAX_ROOM_NAME, membersOf, MIN_LIMIT, MODES, permissionLabel } from "./rules";
import type { Chat, PanelTab, RoomChange } from "./useChat";
import { josa } from "../josa";

type Props = { chat: Chat; room: Room; projects: Project[]; runs: WorkflowRun[]; flowEnabled: boolean; onStartFlow: (start: FlowStart) => Promise<void>; onClose: () => void };
type Save = (change: RoomChange) => Promise<boolean>;

const TABS: { id: PanelTab; label: string }[] = [
  { id: "bots", label: "봇" },
  { id: "how", label: "방식" },
  { id: "flow", label: "워크플로" },
  { id: "auto", label: "자동화" },
];
const LATER: [string, string][] = [
  ["매일 아침 9시", "봇이 어제 바뀐 내용을 정리하기"],
  ["워크플로가 끝나면", "봇이 결과를 요약하기"],
  ["검토하는 봇이 문제를 찾으면", "구현하는 봇을 불러 고치게 하기"],
];

function BotsTab({ chat, room, save }: { chat: Chat; room: Room; save: Save }) {
  const [inviting, setInviting] = useState(false);
  const members = membersOf(room, chat.bots);
  const others = chat.bots.length - members.length;
  return (
    <>
      {members.map((b, i) => (
        <div key={b.id} className="chat-member">
          <Avatar name={b.name} color={b.color} />
          <div className="grow">
            <b>{b.name}</b> {!room.direct && i === 0 && <span className="chat-tag">대표</span>}
            <div className="hint dim">{AGENT_LABEL[b.agent]}, {permissionLabel(b.permission)}</div>
          </div>
          {!room.direct && i > 0 && <button type="button" className="btn ghost" title={`${b.name}${josa(b.name, "을", "를")} 대표로 바꾸기`} onClick={() => void save((r) => ({ bots: [b.id, ...r.bots.filter((id) => id !== b.id)] }))}>대표로</button>}
          <button type="button" className="btn" aria-label={`${b.name} 설정`} onClick={() => chat.go({ at: "bot", id: b.id })}>설정</button>
          {!room.direct && <button type="button" className="btn ghost icon-btn" aria-label={`${b.name} 내보내기`} title={members.length > 1 ? "내보내기" : "봇이 하나는 있어야 해요"} disabled={members.length < 2} onClick={(e) => e.detail < 2 && void save((r) => ({ bots: r.bots.filter((id) => id !== b.id) }))}><CloseIcon /></button>}
        </div>
      ))}
      {members.length === 0 && <p className="hint dim">{room.direct ? "지운 봇이에요. 지난 대화만 볼 수 있어요." : "이 방에 봇이 없어요."}</p>}
      {!room.direct && (
        <>
          <button type="button" className="btn chat-wide" disabled={others === 0} onClick={() => setInviting(true)}>봇 초대</button>
          <p className="hint dim">{others === 0 ? "초대할 봇이 없어요. 새 봇을 먼저 만들어 주세요. " : ""}맨 위의 봇이 대표예요. 아무도 부르지 않은 글에는 대표가 답해요.</p>
        </>
      )}
      {inviting && <Invite chat={chat} room={room} onClose={() => setInviting(false)} />}
    </>
  );
}

/** 고치는 중인 값. 저장된 값이 바뀌면 따라가되, 그 사이 더 고쳤으면 덮지 않는다. */
function useEdited<T>(saved: T) {
  const [value, setValue] = useState(saved);
  const last = useRef(saved);
  useEffect(() => {
    const before = last.current;
    last.current = saved;
    setValue((now) => (now === before ? saved : now));
  }, [saved]);
  return [value, setValue] as const;
}

function HowTab({ chat, room, save }: { chat: Chat; room: Room; save: Save }) {
  const [name, setName] = useEdited(room.name);
  const [limit, setLimit] = useEdited(room.limit);
  const [deleting, setDeleting] = useState(false);
  const saveName = async () => {
    const next = name.trim();
    if (next === room.name) return setName(room.name);
    if (!next || !(await save(() => ({ name: next })))) setName(room.name);
  };
  const saveLimit = async () => {
    if (limit !== room.limit && !(await save(() => ({ limit })))) setLimit(room.limit);
  };
  return (
    <>
      {room.direct ? <p className="hint dim">1:1 대화에서는 이 봇이 항상 답해요.</p> : (
        <>
          <div className="field" role="radiogroup" aria-label="대화 방식">
            {MODES.map((m) => (
              <label key={m.id} className="chat-card">
                <input type="radio" name="room-mode" checked={room.mode === m.id} onChange={() => void save(() => ({ mode: m.id }))} />
                <span><b>{m.label}</b><small>{m.detail}</small></span>
              </label>
            ))}
          </div>
          {room.mode !== "turn" && (
            <div className="field">
              <label htmlFor="room-limit">봇끼리 이어서 답하는 횟수: {limit}번</label>
              <input id="room-limit" type="range" min={MIN_LIMIT} max={MAX_LIMIT} value={limit} onChange={(e) => setLimit(Number(e.target.value))} onPointerUp={() => void saveLimit()} onKeyUp={() => void saveLimit()} onBlur={() => void saveLimit()} />
              <span className="hint dim">다 쓰면 멈추고 더 할지 물어봐요.</span>
            </div>
          )}
          <div className="field">
            <label htmlFor="room-name">방 이름</label>
            <input id="room-name" className="input" value={name} maxLength={MAX_ROOM_NAME} autoComplete="off" onChange={(e) => setName(e.target.value)} onBlur={() => void saveName()} onKeyDown={(e) => { if (e.key === "Enter" && !e.nativeEvent.isComposing) void saveName(); }} />
          </div>
        </>
      )}
      <button type="button" className="btn danger chat-wide" onClick={() => setDeleting(true)}>대화방 삭제</button>
      {deleting && <DeleteRoom chat={chat} room={room} onClose={() => setDeleting(false)} />}
    </>
  );
}

function AutoTab() {
  return (
    <>
      <p>자동화는 아직 만들지 않았어요. 아래는 나중에 할 수 있을 일의 예시예요.</p>
      {LATER.map(([when, what]) => (
        <div key={when} className="chat-later">
          <div className="grow"><b>{when}</b><small>{what}</small></div>
          <span className="dim">나중에</span>
        </div>
      ))}
    </>
  );
}

/** 오른쪽 창: 대화방 설정. 바꾸면 바로 저장한다. */
export function RoomPanel({ chat, room, projects, runs, flowEnabled, onStartFlow, onClose }: Props) {
  const tab = chat.panel ?? "bots";
  const save: Save = (change) => chat.saveRoom(room.id, change);
  const onKey = (e: KeyboardEvent, at: number) => {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    e.preventDefault();
    const next = (at + (e.key === "ArrowRight" ? 1 : -1) + TABS.length) % TABS.length;
    chat.setPanel(TABS[next].id);
    const el = e.currentTarget.parentElement?.children[next];
    if (el instanceof HTMLElement) el.focus();
  };
  return (
    <aside className="chat-panel" aria-label="대화방 설정">
      <div className="chat-tabs">
        <div role="tablist" aria-label="대화방 설정">
          {TABS.map((t, i) => <button key={t.id} type="button" role="tab" id={`chat-tab-${t.id}`} aria-controls="chat-tab-body" aria-selected={t.id === tab} tabIndex={t.id === tab ? 0 : -1} onClick={() => chat.setPanel(t.id)} onKeyDown={(e) => onKey(e, i)}>{t.label}</button>)}
        </div>
        <button type="button" className="btn ghost icon-btn" aria-label="대화방 설정 닫기" title="닫기" onClick={onClose}><CloseIcon /></button>
      </div>
      <div className="chat-tab-body" id="chat-tab-body" role="tabpanel" aria-labelledby={`chat-tab-${tab}`} key={`${room.id}:${tab}`}>
        {tab === "bots" && <BotsTab chat={chat} room={room} save={save} />}
        {tab === "how" && <HowTab chat={chat} room={room} save={save} />}
        {tab === "flow" && <FlowTab chat={chat} room={room} projects={projects} runs={runs} enabled={flowEnabled} onFlow={(change) => save((r) => ({ flow: change(r.flow) }))} onStart={onStartFlow} />}
        {tab === "auto" && <AutoTab />}
      </div>
    </aside>
  );
}
