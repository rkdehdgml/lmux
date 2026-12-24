import { invoke } from "@tauri-apps/api/core";

/** 채팅 뒷부분(`src-tauri/src/chat`)과 주고받는 모양. */
export type BotAgent = "claude" | "codex";
export type Permission = "read" | "ask" | "edit";
export type Mode = "call" | "turn" | "free";
/** 방의 작업 모드. null이면 봇마다 정한 권한을 쓴다. */
export type Access = "ask" | "edit" | "plan" | "auto";

export type Bot = {
  /** 새 봇은 비워 보낸다. */
  id: string;
  name: string;
  color: number;
  agent: BotAgent;
  /** ""이면 기본 모델 */
  model: string;
  skills: string[];
  rules: string;
  /** ""이면 폴더 없이 대화만 */
  folder: string;
  permission: Permission;
};

export type MessageKind = "user" | "bot" | "note" | "ask" | "fail" | "limit" | "confirm";
export type MessageState = "waiting" | "allowed" | "denied" | "expired" | "done" | "ended";
export type Message = {
  seq: number;
  at: number;
  kind: MessageKind;
  from?: string;
  name?: string;
  color: number;
  agent?: BotAgent;
  text: string;
  /** 허락을 묻는 명령이나 고칠 내용. 확인 카드에서는 "단계:회차". */
  code?: string;
  state?: MessageState;
};

/** 방에 연결한 워크플로. `owners`는 단계 id → 봇 id. */
export type Flow = { workflowId: string; owners: Record<string, string>; notify: boolean; confirm: boolean };

export type Live = { bot: string; since: number; note: string; waitingFolder: boolean; count: number; total: number };

export type Room = {
  id: string;
  name: string;
  /** 봇 하나와 하는 1:1 대화 */
  direct: boolean;
  /** 들어온 순서. 첫 봇이 대표다. */
  bots: string[];
  mode: Mode;
  limit: number;
  access: Access | null;
  flow: Flow | null;
  /** 이 방에서 시작한 워크플로 진행의 키 */
  runKey: string;
  read: number;
  unread: number;
  last: Message | null;
  asks: Message[];
  live: Live | null;
};

export type RoomInput = { id?: string; name: string; bots: string[]; mode: Mode; limit: number; access?: Access | null; flow?: Flow | null };
export type ChatState = { bots: Bot[]; rooms: Room[] };
export type MessagePage = { messages: Message[]; more: boolean };
export type Change = { type: "message"; room: string; message: Message } | { type: "live"; room: string; live: Live | null } | { type: "lists" } | { type: "problem"; text: string };

export const chatApi = {
  state: () => invoke<ChatState>("chat_state"),
  agents: () => invoke<{ agent: BotAgent; installed: boolean }[]>("chat_agents"),
  messages: (room: string, before?: number) => invoke<MessagePage>("chat_messages", { room, before }),
  saveBot: (bot: Bot) => invoke<Bot>("chat_bot_save", { bot }),
  deleteBot: (bot: string) => invoke<void>("chat_bot_delete", { bot }),
  saveRoom: (room: RoomInput) => invoke<string>("chat_room_save", { room }),
  /** 봇과의 1:1 대화방 번호(없으면 만든다). */
  direct: (bot: string) => invoke<string>("chat_direct", { bot }),
  deleteRoom: (room: string) => invoke<void>("chat_room_delete", { room }),
  read: (room: string, seq: number) => invoke<void>("chat_read", { room, seq }),
  send: (room: string, text: string) => invoke<Message>("chat_send", { room, text }),
  stop: (room: string) => invoke<void>("chat_stop", { room }),
  goOn: (room: string, seq: number, more: boolean) => invoke<void>("chat_continue", { room, seq, more }),
  retry: (room: string, seq: number) => invoke<void>("chat_retry", { room, seq }),
  answer: (room: string, seq: number, allow: boolean) => invoke<void>("chat_answer", { room, seq, allow }),
  /** 방에서 시작한 워크플로 진행을 방에 연결한다. */
  flowStarted: (room: string, key: string) => invoke<void>("chat_flow_started", { room, key }),
  /** 방의 확인 카드에서 사용자 확인 단계를 마친다. */
  confirm: (room: string, seq: number) => invoke<void>("chat_confirm", { room, seq }),
};
