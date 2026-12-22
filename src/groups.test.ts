import { expect, test } from "vitest";
import type { SessionGroup, SessionRecord } from "./api";
import { CROSS_MESSAGE, describeDrop, dropOnto, FULL_MESSAGE, groupOf, type Hit, MAX_GROUP, runMembers } from "./groups";

const rec = (id: string, projectId = "p1"): SessionRecord => ({
  id, projectId, name: id, shell: "powershell", agent: "none", customCommand: "",
});
const sessions = ["a", "b", "c", "d", "e"].map((id) => rec(id)).concat(rec("x", "p2"));
const g = (id: string, members: string[], projectId = "p1"): SessionGroup => ({ id, projectId, name: `묶음 ${id}`, members });
let n = 0;
const newId = () => `new${++n}`;
const run = (groups: SessionGroup[], dragged: string, hit: Hit) => dropOnto(groups, sessions, dragged, hit, newId);
const groupsOf = (o: ReturnType<typeof run>) => {
  if (!o || "error" in o) throw new Error(JSON.stringify(o));
  return o.groups;
};

test("묶이지 않은 세션을 다른 세션 위에 놓으면 새 묶음이 된다(대상, 끌린 것 순서)", () => {
  const out = groupsOf(run([], "b", { kind: "session", id: "a" }));
  expect(out).toHaveLength(1);
  expect(out[0].members).toEqual(["a", "b"]);
  expect(out[0].projectId).toBe("p1");
  expect(out[0].name).toBe("묶음 1");
});

test("새 묶음 이름은 겹치지 않는 가장 작은 번호", () => {
  const out = groupsOf(run([{ ...g("g1", ["a", "b"]), name: "묶음 1" }], "d", { kind: "session", id: "c" }));
  expect(out.map((x) => x.name)).toEqual(["묶음 1", "묶음 2"]);
});

test("자기 자신 위, 이미 같은 묶음인 줄에는 변화 없음", () => {
  expect(run([], "a", { kind: "session", id: "a" })).toBeNull();
  expect(run([g("g1", ["a", "b"])], "a", { kind: "group", group: "g1" })).toBeNull();
});

test("다른 프로젝트 세션은 묶을 수 없고 입력은 그대로", () => {
  const before = [g("g1", ["a", "b"])];
  const copy = JSON.stringify(before);
  expect(run(before, "x", { kind: "session", id: "a" })).toEqual({ error: CROSS_MESSAGE });
  expect(run(before, "x", { kind: "group", group: "g1" })).toEqual({ error: CROSS_MESSAGE });
  expect(JSON.stringify(before)).toBe(copy);
});

test("묶음 카드에 놓으면 끝에 붙고, 8개가 차 있으면 거부한다", () => {
  const out = groupsOf(run([g("g1", ["a", "b"])], "c", { kind: "group", group: "g1" }));
  expect(out[0].members).toEqual(["a", "b", "c"]);
  const full = [g("g1", ["a", "b", "c", "d", "f1", "f2", "f3", "f4"])];
  expect(run(full, "e", { kind: "group", group: "g1" })).toEqual({ error: FULL_MESSAGE });
  expect(run(full, "e", { kind: "member", group: "g1", id: "a", after: true })).toEqual({ error: FULL_MESSAGE });
  expect(MAX_GROUP).toBe(8);
});

test("멤버 앞·뒤에 놓으면 묶음 안 순서만 바뀐다(길이 그대로, 중복 없음)", () => {
  const base = [g("g1", ["a", "b", "c"])];
  expect(groupsOf(run(base, "c", { kind: "member", group: "g1", id: "a", after: false }))[0].members).toEqual(["c", "a", "b"]);
  expect(groupsOf(run(base, "a", { kind: "member", group: "g1", id: "c", after: true }))[0].members).toEqual(["b", "c", "a"]);
  expect(run(base, "b", { kind: "member", group: "g1", id: "a", after: true })).toBeNull(); // 이미 그 자리
  expect(run(base, "a", { kind: "member", group: "g1", id: "a", after: true })).toBeNull();
});

test("묶이지 않은 세션을 멤버 사이에 놓으면 그 자리에 들어간다", () => {
  const out = groupsOf(run([g("g1", ["a", "b"])], "c", { kind: "member", group: "g1", id: "a", after: true }));
  expect(out[0].members).toEqual(["a", "c", "b"]);
});

test("다른 묶음의 멤버가 끌려 들어오면 원래 묶음에서 빠지고, 2개짜리였으면 해제된다", () => {
  const out = groupsOf(run([g("g1", ["a", "b"]), g("g2", ["c", "d", "e"])], "b", { kind: "group", group: "g2" }));
  expect(out).toEqual([expect.objectContaining({ id: "g2", members: ["c", "d", "e", "b"] })]);
  const keep = groupsOf(run([g("g1", ["a", "b", "c"]), g("g2", ["d", "e"])], "c", { kind: "group", group: "g2" }));
  expect(keep.find((x) => x.id === "g1")?.members).toEqual(["a", "b"]);
});

test("묶음 밖 빈 곳에 놓으면 빠져나온다(2개짜리면 묶음 해제), 이미 밖이면 변화 없음", () => {
  expect(groupsOf(run([g("g1", ["a", "b", "c"])], "b", { kind: "free", project: "p1" }))[0].members).toEqual(["a", "c"]);
  expect(groupsOf(run([g("g1", ["a", "b"])], "b", { kind: "free", project: "p1" }))).toEqual([]);
  expect(run([g("g1", ["a", "b"])], "c", { kind: "free", project: "p1" })).toBeNull();
  expect(run([g("g1", ["a", "b"])], "b", { kind: "free", project: "p2" })).toEqual({ error: CROSS_MESSAGE });
  // 사이드바 빈 곳(프로젝트 표시 없음)에 놓아도 빠져나온다
  expect(groupsOf(run([g("g1", ["a", "b", "c"])], "b", { kind: "free" }))[0].members).toEqual(["a", "c"]);
  expect(run([g("g1", ["a", "b"])], "c", { kind: "free" })).toBeNull();
});

test("묶음 멤버를 묶이지 않은 세션 위에 놓으면 새 묶음, 원래 묶음은 규칙대로 정리", () => {
  const out = groupsOf(run([g("g1", ["a", "b"])], "a", { kind: "session", id: "c" }));
  expect(out).toHaveLength(1);
  expect(out[0].members).toEqual(["c", "a"]);
});

test("다른 묶음에 든 세션 위에 놓으면 그 묶음에 합류한다(대상의 묶음이 우선)", () => {
  const out = groupsOf(run([g("g1", ["a", "b"]), g("g2", ["c", "d"])], "e", { kind: "member", group: "g2", id: "c", after: false }));
  expect(out.find((x) => x.id === "g2")?.members).toEqual(["e", "c", "d"]);
});

test("describeDrop은 dropOnto와 같은 판단을 문구로 돌려준다", () => {
  expect(describeDrop([], sessions, "b", { kind: "session", id: "a" })).toContain("새 묶음");
  expect(describeDrop([g("g1", ["a", "b", "c", "d", "f1", "f2", "f3", "f4"])], sessions, "e", { kind: "group", group: "g1" })).toBe(FULL_MESSAGE);
  expect(describeDrop([], sessions, "a", { kind: "session", id: "a" })).toBeNull();
  expect(describeDrop([g("g1", ["a", "b"])], sessions, "a", { kind: "member", group: "g1", id: "b", after: true })).toContain("순서");
});

test("groupOf는 세션이 든 묶음을 찾는다", () => {
  const all = [g("g1", ["a", "b"])];
  expect(groupOf(all, "b")?.id).toBe("g1");
  expect(groupOf(all, "c")).toBeUndefined();
});

test("워크플로 터미널: 묶음에 없는 단계도 뒤에 붙이고, 지운 세션은 빼고 8개까지", () => {
  expect(runMembers(g("g1", ["b", "a"]), ["a", "b", "c", "ghost"], sessions)).toEqual(["b", "a", "c"]);
  // 단계 하나를 빼고 다른 세션을 넣었어도 단계가 밀려나지 않는다.
  const steps = ["a", "b", "c", "d", "f1", "f2", "f3", "f4"];
  const known = [...sessions, ...steps.slice(4).map((id) => rec(id))];
  expect(runMembers(g("g1", ["e", ...steps.slice(1)]), steps, known)).toEqual([...steps.slice(1), "a"]);
  expect(runMembers(g("g1", ["e", "a"]), ["a", "b"], sessions)).toEqual(["e", "a", "b"]);
});
