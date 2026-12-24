import { type KeyboardEvent, type ReactNode, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState, type Ref } from "react";
import { ChatIcon, FolderIcon, ModeIcon, SendIcon } from "../icons";
import { type Bot, chatApi, type Room } from "./api";
import { Avatar } from "./Avatar";
import { accessItems, accessLabel, AGENT_LABEL, EVERYONE, MAX_TEXT, mentionAt, modeLabel, MODES, nextAccess } from "./rules";
import { botById, type Chat, type RoomChange } from "./useChat";
import { useFirstFocus } from "./useFirstFocus";

export type ComposerHandle = { insert: (text: string) => void };

type Props = {
  ref?: Ref<ComposerHandle>;
  chat: Chat;
  room: Room;
  members: Bot[];
  /** 봇의 작업 폴더를 사람이 읽는 이름으로. */
  folderLabel: (folder: string) => string;
  onChange: (change: RoomChange) => void;
};

const MAX_HEIGHT = 150;

/** 처음 쓰는 사람이 눌러 볼 예시. 누르면 입력 칸에 들어가고, 보내는 것은 사용자가 한다. */
function tipsFor(room: Room, members: Bot[]): string[] {
  const [lead, second] = members;
  if (!lead) return [];
  if (room.direct || !second) return ["다음에 할 일을 계획으로 정리해 줘", "지금 폴더에 무엇이 있는지 설명해 줘", "바뀐 파일을 살펴보고 문제를 알려 줘"];
  return [`@${lead.name} 다음에 할 일을 계획으로 정리해 줘`, `@${second.name} 바뀐 파일을 살펴보고 문제를 알려 줘`, `@${EVERYONE} 고칠 점을 하나씩 말해 줘`];
}

type ChipMenuProps<T> = { title: string; hint?: string; icon: ReactNode; label: string; items: { id: T; label: string; detail: string }[]; value: T; onPick: (id: T) => void };
function ChipMenu<T extends string | null>({ title, hint, icon, label, items, value, onPick }: ChipMenuProps<T>) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const chip = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    (box.current?.querySelector<HTMLElement>('[aria-checked="true"]') ?? box.current?.querySelector<HTMLElement>('[role="menuitemradio"]'))?.focus();
    const away = (e: PointerEvent) => !box.current?.contains(e.target as Node) && setOpen(false);
    document.addEventListener("pointerdown", away);
    return () => document.removeEventListener("pointerdown", away);
  }, [open]);
  const close = () => {
    setOpen(false);
    chip.current?.focus();
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      return close();
    }
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const items = [...(box.current?.querySelectorAll<HTMLElement>('[role="menuitemradio"]') ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    items[(at + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
  };
  return (
    <div className="chat-mode" ref={box} onBlur={(e) => e.relatedTarget && !e.currentTarget.contains(e.relatedTarget) && setOpen(false)}>
      <button ref={chip} type="button" className="chat-chip" aria-haspopup="menu" aria-expanded={open} aria-label={`${title}: ${label}`} title={hint ?? title} onClick={() => setOpen((o) => !o)}>
        {icon}
        {label}
      </button>
      {open && (
        <div className="chat-menu" role="menu" aria-label={title} onKeyDown={onKey}>
          {items.map((m) => (
            <button key={m.id ?? "own"} type="button" role="menuitemradio" aria-checked={m.id === value} onClick={() => { close(); if (m.id !== value) onPick(m.id); }}>
              <b>{m.label}</b>
              <small>{m.detail}</small>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

function RunStrip({ chat, room }: { chat: Chat; room: Room }) {
  const [busy, setBusy] = useState(false);
  const live = room.live;
  if (!live) return null;
  const count = room.direct ? "" : room.mode === "turn" ? `, ${live.count}/${live.total}번째 봇` : `, 봇끼리 ${live.count}/${live.total}번`;
  return (
    <div className="chat-run">
      <span><b>{botById(chat.bots, live.bot)?.name ?? "봇"}</b> 차례{count}</span>
      <button type="button" className="btn danger" disabled={busy} onClick={() => { setBusy(true); void chat.act(chatApi.stop(room.id)).finally(() => setBusy(false)); }}>멈추기</button>
    </div>
  );
}

/** 글 쓰는 상자. Enter로 보내고 Shift+Enter로 줄을 바꾼다. Shift+Tab은 작업 모드를 바꾼다(Claude Code와 같다). `@`를 치면 부를 봇이 나온다. */
export function Composer({ ref, chat, room, members, folderLabel, onChange }: Props) {
  const [text, setText] = useState(() => chat.draftOf(room.id));
  const [caret, setCaret] = useState(0);
  const [pick, setPick] = useState(0);
  /** Esc로 닫은 `@`의 자리. 그 자리를 벗어나면 다시 나온다. */
  const [shut, setShut] = useState(-1);
  const { busy: sending, back } = chat.sendOf(room.id);
  const [seen, setSeen] = useState(back);
  if (back !== seen) {
    setSeen(back);
    if (back !== undefined) setText(back); // 보내지 못한 글이 되돌아왔다
  }
  const area = useRef<HTMLTextAreaElement>(null);
  useFirstFocus(area); // 방마다 새로 붙는다

  const change = (next: string) => {
    setText(next);
    chat.keepDraft(room.id, next);
  };
  useLayoutEffect(() => {
    const el = area.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, MAX_HEIGHT)}px`;
  }, [text]);
  const put = (next: string, at: number) => {
    change(next);
    setCaret(at);
    requestAnimationFrame(() => {
      area.current?.focus();
      area.current?.setSelectionRange(at, at);
    });
  };
  useImperativeHandle(ref, () => ({ insert: (piece) => put(`${piece} ${text}`, piece.length + 1 + text.length) }));

  const writing = room.direct ? null : mentionAt(text, caret);
  const names = [...members.map((b) => ({ id: b.id, name: b.name, bot: b })), ...(members.length > 1 ? [{ id: "all", name: EVERYONE, bot: undefined }] : [])];
  const found = writing && writing.from !== shut ? names.filter((n) => n.name.toLowerCase().startsWith(writing.query.toLowerCase())) : [];
  const at = Math.min(pick, found.length - 1);
  const choose = (name: string) => {
    if (!writing) return;
    const head = `${text.slice(0, writing.from)}@${name} `;
    setPick(0);
    put(head + text.slice(caret).replace(/^ /, ""), head.length);
  };
  const callBot = () => {
    const pos = area.current?.selectionStart ?? text.length;
    const gap = pos > 0 && !/\s/.test(text[pos - 1]) ? " @" : "@";
    setShut(-1);
    put(text.slice(0, pos) + gap + text.slice(pos), pos + gap.length);
  };

  const canSend = !!text.trim() && !sending && members.length > 0;
  const send = async () => {
    if (!canSend) return;
    setText("");
    await chat.send(room.id, text);
    area.current?.focus();
  };
  const modes = accessItems(members);
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Tab" && e.shiftKey && modes.length > 0 && found.length === 0) {
      e.preventDefault();
      return onChange((r) => ({ access: nextAccess(modes, r.access) }));
    }
    if (e.nativeEvent.isComposing) return; // 한글 조합 중의 Enter는 글자를 마치는 키다
    if (found.length > 0) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        return setPick((at + (e.key === "ArrowDown" ? 1 : -1) + found.length) % found.length);
      }
      if (e.key === "Enter" || e.key === "Tab") {
        e.preventDefault();
        return choose(found[at].name);
      }
      if (e.key === "Escape") {
        e.preventDefault();
        return setShut(writing?.from ?? -1);
      }
    }
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      void send();
    }
  };

  const folders = [...new Set(members.map((b) => b.folder))];
  const folderText = folders.length === 1 ? folderLabel(folders[0]) : `폴더 ${folders.filter(Boolean).length}곳`;
  const long = text.length > MAX_TEXT * 0.9;
  return (
    <div className="chat-foot">
      {!text.trim() && (
        <div className="chat-tips" aria-label="예시">
          {tipsFor(room, members).map((t) => <button key={t} type="button" onClick={() => put(t, t.length)}>{t}</button>)}
        </div>
      )}
      <div className="chat-box">
        {found.length > 0 && (
          <div className="chat-pop" role="listbox" id="chat-pop" aria-label="부를 봇">
            {found.map((n, i) => (
              <button key={n.id} id={`chat-pop-${i}`} type="button" role="option" aria-selected={i === at} tabIndex={-1} onMouseDown={(e) => e.preventDefault()} onClick={() => choose(n.name)}>
                {n.bot ? <Avatar small name={n.bot.name} color={n.bot.color} /> : <span className="chat-av small plain" aria-hidden="true">@</span>}
                <span>{n.name}</span>
                <small className="dim">{n.bot ? AGENT_LABEL[n.bot.agent] : "이 방의 모든 봇"}</small>
              </button>
            ))}
          </div>
        )}
        <RunStrip chat={chat} room={room} />
        <textarea
          ref={area}
          rows={1}
          aria-label="메시지"
          aria-controls={found.length > 0 ? "chat-pop" : undefined}
          aria-activedescendant={found.length > 0 ? `chat-pop-${at}` : undefined}
          placeholder={members.length ? `${room.name}에 메시지 쓰기` : room.direct ? "지운 봇이에요. 지난 대화만 볼 수 있어요." : "이 방에 봇이 없어요. 봇을 초대해 주세요."}
          maxLength={MAX_TEXT}
          disabled={!members.length}
          value={text}
          onChange={(e) => {
            change(e.target.value);
            setCaret(e.target.selectionStart);
            setPick(0);
          }}
          onSelect={(e) => setCaret(e.currentTarget.selectionStart)}
          onKeyDown={onKey}
        />
        <div className="chat-tools">
          {!room.direct && <button type="button" className="chat-chip" title="봇 부르기" disabled={!members.length} onClick={callBot}>@ 봇 부르기</button>}
          {!room.direct && <ChipMenu title="대화 방식" icon={<ChatIcon />} label={modeLabel(room.mode)} items={MODES} value={room.mode} onPick={(mode) => onChange(() => ({ mode }))} />}
          {modes.length > 0 && <ChipMenu title="작업 모드" hint="작업 모드 (Shift+Tab). 다음 답부터 적용돼요. 워크플로 단계에는 적용되지 않아요." icon={<ModeIcon />} label={accessLabel(room.access)} items={modes} value={room.access} onPick={(access) => onChange(() => ({ access }))} />}
          <span className="sr-only" role="status">{modes.length > 0 ? `작업 모드 ${accessLabel(room.access)}` : ""}</span>
          {members.length > 0 && <span className="chat-chip still" title={members.map((b) => `${b.name}: ${b.folder || "폴더 없음(대화만)"}`).join("\n")}><FolderIcon />{folderText}</span>}
          {long && <span className="dim">{text.length} / {MAX_TEXT}자</span>}
          <button type="button" className="chat-send" aria-label="보내기" title="보내기 (Enter)" disabled={!canSend} onClick={() => void send()}><SendIcon /></button>
        </div>
      </div>
    </div>
  );
}
