import type { SessionGroup, SessionRecord } from "./api";
import { josa } from "./josa";

/** 한 묶음의 최대 세션 수. 화면을 나누는 수에는 한도가 없다(크기로만 막는다). */
export const MAX_GROUP = 8;
export const FULL_MESSAGE = "세션은 한 묶음에 최대 8개까지 넣을 수 있어요";
export const CROSS_MESSAGE = "다른 프로젝트의 세션과는 묶을 수 없어요";

/** 끌어서 놓은 자리. 사이드바의 요소가 가리키는 대상이다. */
export type Hit =
  | { kind: "session"; id: string }
  | { kind: "member"; group: string; id: string; after: boolean }
  | { kind: "group"; group: string }
  /** 묶음 밖의 빈 자리. `project`는 프로젝트 머리글 위에 놓았을 때만 있다(다른 프로젝트면 거부). */
  | { kind: "free"; project?: string };

/** 묶음 목록이 바뀌면 `groups`, 규칙을 어기면 `error`, 바뀔 것이 없으면 `null`. */
export type Outcome = { groups: SessionGroup[]; focus?: { group: string; session: string } } | { error: string } | null;

export function groupOf(groups: SessionGroup[], session: string): SessionGroup | undefined {
  return groups.find((g) => g.members.includes(session));
}

/** 워크플로 터미널을 열 때 보일 세션: 묶음 순서 뒤에, 묶음에 없는 단계(4개까지만 묶던 때의 5번째부터 등)를 붙인다.
 *  8개를 넘으면 워크플로와 무관한 세션부터 뺀다. */
export function runMembers(group: SessionGroup, runSessions: string[], sessions: SessionRecord[]): string[] {
  const missing = runSessions.filter((id) => !group.members.includes(id) && sessions.some((s) => s.id === id));
  const all = [...group.members, ...missing];
  let over = all.length - MAX_GROUP;
  return all
    .reverse()
    .filter((id) => runSessions.includes(id) || over-- <= 0)
    .reverse();
}

/** 묶음에서 세션을 빼고, 1개만 남으면 묶음을 없앤다. 입력은 바꾸지 않는다. */
function without(groups: SessionGroup[], session: string): SessionGroup[] {
  return groups
    .map((g) => (g.members.includes(session) ? { ...g, members: g.members.filter((m) => m !== session) } : g))
    .filter((g) => g.members.length >= 2);
}

function nextName(groups: SessionGroup[]): string {
  const used = new Set(groups.map((g) => g.name));
  let n = 1;
  while (used.has(`묶음 ${n}`)) n++;
  return `묶음 ${n}`;
}

const same = (a: string[], b: string[]) => a.length === b.length && a.every((x, i) => x === b[i]);

/** 세션 하나를 `hit` 자리에 놓았을 때의 결과. */
export function dropOnto(
  groups: SessionGroup[],
  sessions: SessionRecord[],
  dragged: string,
  hit: Hit,
  newId: () => string,
): Outcome {
  const me = sessions.find((s) => s.id === dragged);
  if (!me) return null;
  const project = (id: string) => sessions.find((s) => s.id === id)?.projectId;
  const targetProject =
    hit.kind === "session" || hit.kind === "member"
      ? project(hit.id)
      : hit.kind === "group"
        ? groups.find((g) => g.id === hit.group)?.projectId
        : (hit.project ?? me.projectId); // 프로젝트 없이 사이드바 빈 곳에 놓으면 자기 프로젝트
  if (targetProject === undefined) return null;
  if (targetProject !== me.projectId) return { error: CROSS_MESSAGE };

  if (hit.kind === "free") {
    return groupOf(groups, dragged) ? { groups: without(groups, dragged) } : null;
  }

  if (hit.kind === "session") {
    if (hit.id === dragged) return null;
    // 대상이 이미 묶음에 있으면 그 묶음에 합류한다(대상 줄이 묶음 안 줄이면 `member`로 온다).
    const theirs = groupOf(groups, hit.id);
    if (theirs) return dropOnto(groups, sessions, dragged, { kind: "group", group: theirs.id }, newId);
    const rest = without(groups, dragged);
    const made: SessionGroup = { id: newId(), projectId: me.projectId, name: nextName(rest), members: [hit.id, dragged] };
    return { groups: [...rest, made], focus: { group: made.id, session: hit.id } };
  }

  const target = groups.find((g) => g.id === hit.group);
  if (!target) return null;
  const inside = target.members.includes(dragged);
  if (!inside && target.members.length >= MAX_GROUP) return { error: FULL_MESSAGE };
  if (hit.kind === "member" && hit.id === dragged) return null;

  const others = target.members.filter((m) => m !== dragged);
  let at = others.length;
  if (hit.kind === "member") {
    const ref = others.indexOf(hit.id);
    if (ref < 0) return null;
    at = ref + (hit.after ? 1 : 0);
  } else if (inside) {
    return null; // 카드 여백에 같은 묶음 멤버를 놓아도 바뀌지 않는다
  }
  const members = [...others.slice(0, at), dragged, ...others.slice(at)];
  if (inside && same(members, target.members)) return null;
  const rest = without(groups, dragged); // 원래 묶음에서 빠진다(다른 묶음이었다면 정리됨)
  const next = rest.some((g) => g.id === target.id)
    ? rest.map((g) => (g.id === target.id ? { ...g, members } : g))
    : [...rest, { ...target, members }];
  return { groups: next, focus: { group: target.id, session: dragged } };
}

/** 끄는 동안 보여 줄 문구. 놓아도 바뀌지 않으면 `null`. `dropOnto`와 같은 판단을 쓴다. */
export function describeDrop(groups: SessionGroup[], sessions: SessionRecord[], dragged: string, hit: Hit): string | null {
  const out = dropOnto(groups, sessions, dragged, hit, () => "preview");
  if (!out) return null;
  if ("error" in out) return out.error;
  const nameOf = (id: string) => sessions.find((s) => s.id === id)?.name ?? id;
  if (hit.kind === "session") return `"${nameOf(hit.id)}"${josa(nameOf(hit.id), "과", "와")} 새 묶음 만들기`;
  if (hit.kind === "free") return "묶음에서 빼기";
  const g = out.groups.find((x) => x.members.includes(dragged));
  const before = groups.find((x) => x.members.includes(dragged));
  if (before && g && before.id === g.id) return "묶음 안 순서 바꾸기";
  return g ? `${g.name}에 넣기 (${g.members.length}분할)` : null;
}
