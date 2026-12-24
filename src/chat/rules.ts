import { showHidden } from "../workflowJson";
import type { Access, Bot, BotAgent, Message, Mode, Permission, Room, RoomInput } from "./api";
import { josa } from "../josa";

/** 화면에서 쓰는 채팅 규칙. 부르기·이름 규칙은 백엔드 `talk.rs`·`types.rs`와 같다. */
export const EVERYONE = "모두";
export const MAX_NAME = 12;
export const MAX_ROOM_NAME = 30;
export const MAX_RULES = 4000;
export const MAX_SKILLS = 20;
export const MAX_TEXT = 20_000;
export const MAX_MEMBERS = 8;
export const DEFAULT_LIMIT = 6;
export const MIN_LIMIT = 2;
export const MAX_LIMIT = 20;
const RESERVED = ["나", "모두", "사용자", "워크플로"];

export const COLORS = ["#8db4ff", "#f2b54a", "#5fc698", "#e79bd0", "#b49cff", "#ff9f7a"];
export const colorOf = (color: number): string => COLORS[color % COLORS.length];

export const AGENT_LABEL: Record<BotAgent, string> = { claude: "Claude Code", codex: "Codex" };

export const MODES: { id: Mode; label: string; detail: string }[] = [
  { id: "call", label: "부르면 답하기", detail: "@이름으로 부른 봇만 답해요. 안 부르면 대표 봇이 답해요. 봇도 답 안에서 다른 봇을 부를 수 있어요. 일을 맡길 때 좋아요." },
  { id: "turn", label: "차례대로", detail: "내 글 하나에 모든 봇이 순서대로 한 번씩 답하고 끝나요. 여러 의견을 모을 때 좋아요." },
  { id: "free", label: "자유롭게", detail: "부르지 않아도 봇끼리 계속 이어서 이야기해요. 정한 횟수에서 멈춰요. 토론할 때 좋아요." },
];
export const modeLabel = (mode: Mode): string => MODES.find((m) => m.id === mode)?.label ?? "";

export const PERMISSIONS: { id: Permission; label: string; detail: string }[] = [
  { id: "read", label: "읽기만", detail: "파일을 읽고 답만 해요." },
  { id: "ask", label: "물어보고 하기", detail: "고치거나 실행하기 전에 대화에서 물어봐요." },
  { id: "edit", label: "폴더 안 수정 허용", detail: "작업 폴더 안의 파일은 바로 고쳐요. 명령 실행은 물어봐요." },
];
export const permissionLabel = (p: Permission): string => PERMISSIONS.find((x) => x.id === p)?.label ?? "";
/** Codex는 답하는 중간에 물어볼 수 없어 설명이 다르다. */
export const permissionDetail = (p: Permission, agent: BotAgent): string =>
  agent === "codex" && p === "edit" ? "작업 폴더 안에서 파일을 고치고 명령도 실행해요. 폴더 밖은 고칠 수 없어요." : (PERMISSIONS.find((x) => x.id === p)?.detail ?? "");
/** 고를 수 없는 권한이면 그 이유. */
export function permissionBlocked(p: Permission, bot: Pick<Bot, "agent" | "folder">): string | undefined {
  if (p === "read") return undefined;
  if (!bot.folder) return "작업 폴더를 고르면 쓸 수 있어요.";
  if (p === "ask" && bot.agent === "codex") return "Codex는 답하는 중간에 물어볼 수 없어요.";
  return undefined;
}

type AccessItem = { id: Access | null; label: string; detail: string };
const BOT_OWN: AccessItem = { id: null, label: "봇 설정대로", detail: "봇마다 정해 둔 권한을 써요." };
/** Shift+Tab으로 도는 차례. 백엔드 `types.rs`의 `allowed`와 짝이다. */
const ACCESS: Record<Access, Omit<AccessItem, "id">> = {
  ask: { label: "물어보기", detail: "고치거나 실행하기 전에 매번 물어봐요." },
  edit: { label: "수정 자동", detail: "작업 폴더 안의 파일은 바로 고치고, 명령은 물어봐요." },
  plan: { label: "계획", detail: "고치거나 실행하지 않고 계획만 답해요." },
  auto: { label: "자동", detail: "묻지 않고 고치고 실행해요. Claude가 위험하다고 본 일만 막거나 물어봐요." },
};
const CODEX_NOTE: Partial<Record<Access, string>> = { ask: " Codex 봇은 물어볼 수 없어 읽기만 해요.", edit: " Codex 봇은 폴더 안에서 명령도 바로 실행해요.", auto: " Codex 봇은 작업 폴더 안에서만 고치고 실행해요." };
/** 이 방에서 고를 수 있는 작업 모드. 봇이 모두 "읽기만"이면 바꿀 것이 없다. */
export function accessItems(members: Pick<Bot, "agent" | "permission">[]): AccessItem[] {
  const writers = members.filter((b) => b.permission !== "read");
  if (writers.length === 0) return [];
  const codex = writers.some((b) => b.agent === "codex");
  const ids: Access[] = writers.some((b) => b.agent === "claude") ? ["ask", "edit", "plan", "auto"] : ["edit", "plan"];
  return [BOT_OWN, ...ids.map((id) => ({ id, label: ACCESS[id].label, detail: ACCESS[id].detail + ((codex && CODEX_NOTE[id]) || "") }))];
}
export const accessLabel = (access: Access | null): string => (access ? ACCESS[access].label : BOT_OWN.label);
/** 다음 모드. 지금 모드를 고를 수 없으면(봇이 바뀌었다) 처음부터 돈다. */
export const nextAccess = (items: AccessItem[], now: Access | null): Access | null => items[(items.findIndex((i) => i.id === now) + 1) % items.length].id;

const isWord = (c: string | undefined): boolean => !!c && /[A-Za-z0-9_-]/.test(c);

export type Piece = { text: string; bot?: string; all?: boolean };

/** 글을 `@이름`으로 부른 곳과 나머지로 나눈다. 조사가 붙을 수 있어 가장 긴 이름부터 앞부분을 맞춰 본다. */
export function splitMentions(text: string, bots: Pick<Bot, "id" | "name">[]): Piece[] {
  const byLength = [...bots].sort((a, b) => [...b.name].length - [...a.name].length);
  const out: Piece[] = [];
  let from = 0;
  for (let at = text.indexOf("@"); at >= 0; at = text.indexOf("@", at + 1)) {
    if (at < from || isWord(text[at - 1])) continue;
    const rest = text.slice(at + 1);
    const bot = byLength.find((b) => {
      const cut = isWord(b.name[b.name.length - 1]) && isWord(rest[b.name.length]);
      return rest.slice(0, b.name.length).toLowerCase() === b.name.toLowerCase() && !cut;
    });
    const name = bot?.name ?? (rest.startsWith(EVERYONE) ? EVERYONE : undefined);
    if (!name) continue;
    const end = at + 1 + name.length;
    if (at > from) out.push({ text: text.slice(from, at) });
    out.push({ text: text.slice(at, end), ...(bot ? { bot: bot.id } : { all: true }) });
    from = end;
  }
  if (from < text.length) out.push({ text: text.slice(from) });
  return out;
}

/** 부른 봇(부른 순서, 겹치지 않게). */
export function mentions(text: string, bots: Pick<Bot, "id" | "name">[]): string[] {
  return [...new Set(splitMentions(text, bots).flatMap((p) => (p.all ? bots.map((b) => b.id) : p.bot ? [p.bot] : [])))];
}

/** 커서 앞에서 쓰고 있는 `@…`. 없으면 null. */
export function mentionAt(text: string, caret: number): { from: number; query: string } | null {
  const head = text.slice(0, caret);
  const from = head.lastIndexOf("@");
  if (from < 0 || isWord(head[from - 1])) return null;
  const query = head.slice(from + 1);
  return /\s/.test(query) || [...query].length > MAX_NAME ? null : { from, query };
}

/** 이름을 쓸 수 없으면 그 이유. */
export function nameProblem(name: string, others: Pick<Bot, "name">[]): string | undefined {
  const n = name.trim();
  if (!n) return "이름을 적어 주세요.";
  if ([...n].length > MAX_NAME) return `이름은 ${MAX_NAME}자까지 적을 수 있어요.`;
  if (/[\s@"\\]/.test(n)) return '이름에 띄어쓰기, @, 따옴표는 쓸 수 없어요.';
  if (RESERVED.includes(n)) return `'${n}'${josa(n, "은", "는")} 봇 이름으로 쓸 수 없어요.`;
  if (others.some((b) => b.name.toLowerCase() === n.toLowerCase())) return "같은 이름의 봇이 있어요.";
  return undefined;
}

export const membersOf = (room: Pick<Room, "bots">, bots: Bot[]): Bot[] => room.bots.flatMap((id) => bots.find((b) => b.id === id) ?? []);

/** 마지막 폴더 이름. */
export const folderName = (path: string): string => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

const time = new Intl.DateTimeFormat("ko-KR", { hour: "numeric", minute: "2-digit" });
const day = new Intl.DateTimeFormat("ko-KR", { month: "long", day: "numeric", weekday: "long" });
export const timeText = (at: number): string => time.format(at);
export const dayText = (at: number): string => day.format(at);

/** 새로 온 글을 번호 순서로 합친다. 같은 번호는 `newer`의 것을 쓴다. */
export function mergeMessages(older: Message[], newer: Message[]): Message[] {
  const last = older[older.length - 1] as Message | undefined;
  if (newer.length === 1 && last && newer[0].seq > last.seq) return [...older, newer[0]];
  const all = new Map(older.map((m) => [m.seq, m]));
  for (const m of newer) all.set(m.seq, m);
  return [...all.values()].sort((a, b) => a.seq - b.seq);
}

/** 방을 저장할 때 보내는 모양. */
export const roomInput = (room: Room): RoomInput => ({ id: room.id, name: room.name, bots: room.bots, mode: room.mode, limit: room.limit, access: room.access, flow: room.flow });

/** 채팅의 "확인 필요"에서 바로 허용할 수 있는지: 명령 전체가 그 자리에 다 보일 때만이다. */
const SHORT_CODE = 60;
/** 보이는 그대로 읽히는 글: 키보드의 영문·숫자·기호와 한글. 이어진 공백, 줄바꿈, 닮은 다른 나라 글자는 뺀다. */
const PLAIN = /^(?!.* {2})[\x20-\x7E가-힣ㄱ-ㅎㅏ-ㅣ]+$/;
export const showsWhole = (m: Pick<Message, "code">): boolean => !!m.code && m.code.length <= SHORT_CODE && PLAIN.test(m.code);

/** 명령이면 어느 셸에서 실행하는지. 같은 글도 셸마다 뜻이 다르다. 백엔드 `ask_title`과 짝이다. */
export const shellOf = (m: Pick<Message, "text">): string | undefined => /^이 명령을 (Bash|PowerShell)로 /.exec(m.text)?.[1];

/** 허락할 내용. 보이지 않거나 순서를 뒤집는 글자는 `⟦U+202E⟧`처럼 드러낸다. */
export const codeText = (code: string): string => showHidden(code.replace(/\r\n/g, "\n").replace(/[\r\u2028\u2029]/g, (c) => `⟦U+${c.charCodeAt(0).toString(16).toUpperCase().padStart(4, "0")}⟧`));

/** 워크플로에 넘길 대화. 최근 글부터 `max`자까지 모아 시간 순서로 적는다. */
export function conversationText(log: Message[], max: number): string {
  const lines: string[] = [];
  let left = max;
  for (const m of [...log].reverse()) {
    if (m.kind !== "user" && m.kind !== "bot") continue;
    const line = `${m.kind === "user" ? "나" : (m.name ?? "봇")}: ${m.text.replace(/\r\n|[\r\n\v\f\u0085\u2028\u2029]/g, "\n  ")}`; // 이어지는 줄을 들여써 다른 사람의 말로 보이지 않게 한다
    if (line.length > left) {
      if (!lines.length) lines.push(`${line.slice(0, max - 1)}…`);
      break;
    }
    lines.push(line);
    left -= line.length + 1;
  }
  return lines.reverse().join("\n");
}
