import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { type Bot, type Change, chatApi, type ChatState, type Message, type Room, type RoomInput } from "./api";
import { mergeMessages, roomInput } from "./rules";

/** 채팅의 가운데 화면: 대화방, 또는 봇 설정(번호가 없으면 새 봇). `done`은 방금 끝낸 일을 알리는 말. */
export type ChatView = { at: "room"; id?: string } | { at: "bot"; id?: string; done?: string };
export type PanelTab = "bots" | "how" | "flow" | "auto";
export type Log = { messages: Message[]; more: boolean; loaded: boolean; /** 읽어 오지 못했다. */ failed?: boolean };
/** 방의 바뀐 부분만. 앞선 저장이 반영된 방을 받아 정한다. */
export type RoomChange = (room: Room) => Partial<Omit<RoomInput, "id">>;
/** `picked`는 "워크플로로 보내기"로 고른 글이라는 뜻. */
export type FlowText = { text: string; picked: boolean };
/** 이 방에서 워크플로를 시작하는 중인지와, 실패했으면 이유. */
type Starting = { busy: boolean; error?: string };
const NO_LOG: Log = { messages: [], more: false, loaded: false };

const latestRoom = (rooms: Room[]): Room | undefined => rooms.reduce<Room | undefined>((a, b) => (!a || (b.last?.at ?? 0) >= (a.last?.at ?? 0) ? b : a), undefined);
const sameView = (a: ChatView, b: ChatView): boolean => a.at === b.at && a.id === b.id;

/**
 * 채팅의 상태. 목록은 바뀔 때마다 다시 읽고, 글은 연 방만 읽어 온 뒤 이벤트로 이어 붙인다.
 * `visible`은 채팅이 화면에 보이는지(보이는 방의 글은 읽은 것으로 한다).
 */
export function useChat(visible: boolean, onError: (text: string) => void) {
  const [{ bots, rooms }, setLists] = useState<ChatState>({ bots: [], rooms: [] });
  const [ready, setReady] = useState(false);
  /** 처음 읽지 못했으면 그 이유. */
  const [broken, setBroken] = useState<string>();
  const [logs, setLogs] = useState<Record<string, Log>>({});
  const [view, setView] = useState<ChatView>({ at: "room" });
  /** 봇 설정에 저장하지 않은 내용이 있어 이동을 미룬 곳. */
  const [leaving, setLeaving] = useState<ChatView>();
  const [dirty, setDirty] = useState(false);
  const [panel, setPanel] = useState<PanelTab>();
  /** 방마다 워크플로에 전할 글. "워크플로로 보내기"로 골랐거나 직접 고친 것. */
  const [flowTexts, setFlowTexts] = useState<Record<string, FlowText | undefined>>({});
  /** 화면에 있던 방. 방을 고르지 않았거나 봇 설정에서 돌아올 때 이 방을 보인다. */
  const [here, setHere] = useState<string>();
  const [starts, setStarts] = useState<Record<string, Starting>>({});
  const latest = useRef<Room[]>([]);
  const saving = useRef<Promise<unknown>>(Promise.resolve());
  const drafts = useRef(new Map<string, string>());
  /** 방마다 보내는 중인지와, 보내지 못해 되돌린 글. */
  const [sends, setSends] = useState<Record<string, { busy: boolean; back?: string }>>({});
  const [focused, setFocused] = useState(true);
  const fail = useRef(onError);
  useEffect(() => {
    fail.current = onError;
  }, [onError]);

  const asked = useRef(0);
  const shown = useRef(0);
  const refresh = useCallback(async () => {
    const mine = ++asked.current;
    try {
      const next = await chatApi.state();
      // 늦게 온 옛 응답은 버린다. 화면이 멈추지 않도록 가장 나중 것만 기다리지는 않는다.
      if (mine < shown.current || !Array.isArray(next?.rooms)) return;
      shown.current = mine;
      latest.current = next.rooms;
      setLists(next);
      setReady(true);
      setBroken(undefined);
    } catch (error) {
      setBroken(String(error));
      fail.current(String(error));
    }
  }, []);

  useEffect(() => {
    const off = listen<Change>("lmux-chat", ({ payload }) => {
      if (payload.type === "message") {
        const { room, message } = payload;
        setLogs((all) => {
          const log = all[room] ?? NO_LOG;
          // 아직 읽지 않은 옛 글이면 붙이지 않는다. 붙이면 그 사이의 글을 건너뛰게 된다.
          if (log.loaded && log.more && log.messages[0] && message.seq < log.messages[0].seq) return all;
          return { ...all, [room]: { ...log, messages: mergeMessages(log.messages, [message]) } };
        });
      }
      if (payload.type === "problem") return fail.current(payload.text);
      void refresh();
    });
    void off.then(refresh, refresh);
    const focus = () => setFocused(true);
    const blur = () => setFocused(false);
    window.addEventListener("focus", focus);
    window.addEventListener("blur", blur);
    return () => {
      void off.then((f) => f(), () => {});
      window.removeEventListener("focus", focus);
      window.removeEventListener("blur", blur);
    };
  }, [refresh]);

  const roomOf = (id?: string) => rooms.find((r) => r.id === id);
  const room = view.at === "room" ? (roomOf(view.id) ?? roomOf(here) ?? latestRoom(rooms)) : undefined;
  const roomId = room?.id;
  // 보고 있는 방을 붙잡아 둔다. 다른 방에 새 글이 와도 화면이 저절로 바뀌지 않는다.
  if (visible && roomId && roomId !== here) setHere(roomId);
  const log = (roomId && logs[roomId]) || NO_LOG;

  const load = useCallback(async (id: string, before?: number) => {
    try {
      const page = await chatApi.messages(id, before);
      if (!Array.isArray(page?.messages)) return;
      // 읽어 오는 동안 이벤트로 받은 글이 더 새것이다.
      const from = before === undefined && page.more ? (page.messages[0]?.seq ?? 0) : 0;
      setLogs((all) => ({ ...all, [id]: { messages: mergeMessages(page.messages, (all[id]?.messages ?? []).filter((m) => m.seq >= from)), more: page.more, loaded: true } }));
    } catch (error) {
      // 이전 글을 못 읽은 것은 알리기만 한다. "이전 대화 더 보기"가 그대로 있다.
      if (before === undefined) setLogs((all) => ({ ...all, [id]: { ...(all[id] ?? NO_LOG), failed: true } }));
      fail.current(String(error));
    }
  }, []);
  const { loaded, failed } = log;
  useEffect(() => {
    if (visible && roomId && !loaded && !failed) void load(roomId);
  }, [visible, roomId, loaded, failed, load]);

  const lastSeq = log.messages[log.messages.length - 1]?.seq ?? 0;
  const unread = room?.unread ?? 0;
  useEffect(() => {
    if (visible && focused && roomId && loaded && unread > 0) void chatApi.read(roomId, lastSeq).catch(() => {});
  }, [visible, focused, roomId, loaded, unread, lastSeq]);

  /** 요청을 보내고 실패하면 이유를 알린다. 성공했는지 돌려준다. */
  const act = useCallback(async (work: Promise<unknown>): Promise<boolean> => {
    try {
      await work;
      return true;
    } catch (error) {
      fail.current(String(error));
      return false;
    }
  }, []);

  /** 글을 보낸다. 쓰던 칸은 바로 비우고, 실패하면 그 사이 쓴 글 앞에 되돌린다. 보내는 동안 방을 옮겨도 같다. */
  const send = useCallback(async (id: string, text: string) => {
    drafts.current.set(id, "");
    setSends((all) => ({ ...all, [id]: { busy: true } }));
    await saving.current; // 방금 바꾼 작업 모드가 저장된 뒤에 보낸다
    if (await act(chatApi.send(id, text))) return setSends((all) => ({ ...all, [id]: { busy: false } }));
    const back = [text, drafts.current.get(id)].filter(Boolean).join("\n");
    drafts.current.set(id, back);
    setSends((all) => ({ ...all, [id]: { busy: false, back } }));
  }, [act]);

  /** 방 설정을 바꾼다. 차례로 저장해, 빨리 이어 바꿔도 앞의 변경이 되돌아가지 않는다. */
  const saveRoom = useCallback((id: string, change: RoomChange): Promise<boolean> => {
    const work = saving.current.then(async () => {
      const now = latest.current.find((r) => r.id === id);
      const next = now && { ...now, ...change(now) };
      const ok = !!next && (await act(chatApi.saveRoom(roomInput(next))));
      if (ok) latest.current = latest.current.map((r) => (r.id === id ? next : r)); // 뒤의 읽기가 실패해도 다음 저장이 이 변경을 안다
      await refresh();
      return ok;
    });
    saving.current = work;
    return work;
  }, [act, refresh]);

  /** 워크플로를 시작한다. 다른 방이나 화면으로 옮겨도 진행 중 표시와 실패 이유가 남는다. */
  const startFlow = useCallback(async (id: string, used: FlowText | undefined, run: () => Promise<void>) => {
    const put = (s: Starting) => setStarts((all) => ({ ...all, [id]: s }));
    put({ busy: true });
    try {
      await run();
      await refresh();
      setFlowTexts((all) => (all[id] === used ? { ...all, [id]: undefined } : all)); // 그 사이 새로 고른 글은 남긴다
      put({ busy: false });
    } catch (error) {
      const why = error instanceof Error ? error.message : String(error);
      put({ busy: false, error: why });
      fail.current(why);
    }
  }, [refresh]);

  const setFlowText = useCallback((id: string, next: FlowText) => setFlowTexts((all) => ({ ...all, [id]: next })), []);

  const go = useCallback((to: ChatView, force = false) => {
    if (dirty && !force) {
      setLeaving((now) => (sameView(view, to) ? now : to));
      return;
    }
    setDirty(false);
    setLeaving(undefined);
    setView(to);
  }, [dirty, view]);

  const openDirect = useCallback(async (bot: string) => {
    try {
      const id = await chatApi.direct(bot);
      await refresh();
      go({ at: "room", id });
    } catch (error) {
      fail.current(String(error));
    }
  }, [go, refresh]);

  const asks = useMemo(() => rooms.flatMap((r) => r.asks.map((message) => ({ room: r, message }))), [rooms]);
  const allUnread = rooms.reduce((n, r) => n + r.unread, 0);

  return {
    ready, bots, rooms, room, log, view, panel, leaving, dirty, asks, unread: allUnread, broken,
    flowTextOf: (id: string) => flowTexts[id],
    setPanel, setDirty, setFlowText, setLeaving, go, openDirect, refresh, act, send, saveRoom, startFlow,
    sendOf: (id: string) => sends[id] ?? { busy: false },
    startOf: (id: string): Starting => starts[id] ?? { busy: false },
    reload: () => (roomId ? load(roomId) : Promise.resolve()),
    loadOlder: () => (roomId && log.messages[0] ? load(roomId, log.messages[0].seq) : Promise.resolve()),
    draftOf: (id: string) => drafts.current.get(id) ?? "",
    keepDraft: (id: string, text: string) => void drafts.current.set(id, text),
  };
}

export type Chat = ReturnType<typeof useChat>;
export type ChatAsk = Chat["asks"][number];
export const botById = (bots: Bot[], id: string | undefined): Bot | undefined => bots.find((b) => b.id === id);
