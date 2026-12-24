import { useState } from "react";
import { Dialog } from "../Dialog";
import { type Bot, chatApi, type Mode, type Room } from "./api";
import { Avatar } from "./Avatar";
import { DEFAULT_LIMIT, MAX_MEMBERS, MAX_ROOM_NAME, MODES } from "./rules";
import type { Chat } from "./useChat";

function BotPicks({ bots, value, onChange }: { bots: Bot[]; value: string[]; onChange: (ids: string[]) => void }) {
  return (
    <div className="chat-picks">
      {bots.map((b) => (
        <label key={b.id} className="chat-card">
          <input type="checkbox" checked={value.includes(b.id)} onChange={(e) => onChange(e.target.checked ? [...value, b.id] : value.filter((id) => id !== b.id))} />
          <Avatar small name={b.name} color={b.color} />
          <b>{b.name}</b>
        </label>
      ))}
    </div>
  );
}

const pickError = (n: number): string | undefined => (n === 0 ? "봇을 하나 이상 골라 주세요" : n > MAX_MEMBERS ? `한 방에는 봇을 ${MAX_MEMBERS}개까지 넣을 수 있어요` : undefined);

export function NewRoom({ chat, onClose }: { chat: Chat; onClose: () => void }) {
  const [name, setName] = useState("");
  const [picked, setPicked] = useState<string[]>(() => chat.bots.slice(0, 2).map((b) => b.id));
  const [mode, setMode] = useState<Mode>("call");
  return (
    <Dialog title="새 대화방" submit="만들기" onClose={onClose} onSubmit={async () => {
      const bad = !name.trim() ? "방 이름을 적어 주세요" : pickError(picked.length);
      if (bad) throw new Error(bad);
      const id = await chatApi.saveRoom({ name: name.trim(), bots: picked, mode, limit: DEFAULT_LIMIT });
      await chat.refresh();
      onClose();
      chat.go({ at: "room", id });
    }}>
      <div className="field">
        <label htmlFor="room-new-name">방 이름</label>
        <input id="room-new-name" className="input" value={name} maxLength={MAX_ROOM_NAME} placeholder="예: 장바구니 개선" autoComplete="off" data-autofocus onChange={(e) => setName(e.target.value)} />
      </div>
      <fieldset className="field">
        <legend>함께할 봇</legend>
        <BotPicks bots={chat.bots} value={picked} onChange={setPicked} />
        <span className="hint dim">먼저 고른 봇이 대표예요. 아무도 부르지 않은 글에는 대표가 답해요.</span>
      </fieldset>
      <div className="field">
        <label htmlFor="room-new-mode">대화 방식</label>
        <select id="room-new-mode" className="input" value={mode} onChange={(e) => setMode(e.target.value as Mode)}>
          {MODES.map((m) => <option key={m.id} value={m.id}>{m.label}</option>)}
        </select>
        <span className="hint dim">{MODES.find((m) => m.id === mode)?.detail}</span>
      </div>
    </Dialog>
  );
}

export function Invite({ chat, room, onClose }: { chat: Chat; room: Room; onClose: () => void }) {
  const [picked, setPicked] = useState<string[]>([]);
  const rest = chat.bots.filter((b) => !room.bots.includes(b.id));
  return (
    <Dialog title="봇 초대" submit="초대하기" onClose={onClose} onSubmit={async () => {
      const bad = picked.length === 0 ? "초대할 봇을 골라 주세요" : pickError(room.bots.length + picked.length);
      if (bad) throw new Error(bad);
      if (!(await chat.saveRoom(room.id, (r) => ({ bots: [...new Set([...r.bots, ...picked])] })))) throw new Error("초대하지 못했어요");
      onClose();
    }}>
      <BotPicks bots={rest} value={picked} onChange={setPicked} />
    </Dialog>
  );
}

export function RenameRoom({ chat, room, onClose }: { chat: Chat; room: Room; onClose: () => void }) {
  const [name, setName] = useState(room.name);
  return (
    <Dialog title="대화방 이름 바꾸기" submit="저장" onClose={onClose} onSubmit={async () => {
      const next = name.trim();
      if (!next) throw new Error("방 이름을 적어 주세요");
      if (next !== room.name && !(await chat.saveRoom(room.id, () => ({ name: next })))) throw new Error("이름을 바꾸지 못했어요");
      onClose();
    }}>
      <div className="field">
        <label htmlFor="room-rename">방 이름</label>
        <input id="room-rename" className="input" value={name} maxLength={MAX_ROOM_NAME} autoComplete="off" data-autofocus onChange={(e) => setName(e.target.value)} />
      </div>
    </Dialog>
  );
}

export function DeleteRoom({ chat, room, onClose }: { chat: Chat; room: Room; onClose: () => void }) {
  return (
    <Dialog title="대화방 삭제" description={`"${room.name}" 대화방과 그 안의 대화를 지워요. 되돌릴 수 없어요. 봇은 그대로 남아요.`} submit="삭제" danger onClose={onClose} onSubmit={async () => {
      await chatApi.deleteRoom(room.id);
      await chat.refresh();
      onClose();
      // 목록에서 다른 방을 지웠으면 보던 화면을 그대로 둔다.
      if (chat.view.at === "room" && chat.room?.id === room.id) chat.go({ at: "room" });
    }} />
  );
}
