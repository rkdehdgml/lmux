import { expect, test } from "vitest";
import type { WfNode, Workflow, WorkflowRun } from "./api";
import {
  addEdge, agoText, chipLabel, classifyLink, cleanEdges, combos, fitScale, graphLayout, gst, newWorkflow,
  nextStep, removeNode, sessionPlan, setAgent, shellForEnv, unverified, validate, yamlText,
} from "./workflow";

const node = (id: string, agent: WfNode["agent"] = "claude", extra: Partial<WfNode> = {}): WfNode => ({
  id, title: `t${id}`, agent, model: "", account: "", skills: [], readonly: false, prompt: "", x: 0, y: 0, ...extra,
});
const wf = (nodes: WfNode[], edges: [string, string, boolean?][] = []): Workflow => ({
  id: "w", name: "버그 수정", env: "WSL", maxRounds: 3, nodes,
  edges: edges.map(([from, to, loop]) => ({ from, to, loop: !!loop })),
});
const chain = wf([node("a"), node("b"), node("c", "codex", { readonly: true }), node("d", "user")], [["a", "b"], ["b", "c"], ["c", "d"]]);

test("연결 분류: 앞으로·되돌림·자기·중복", () => {
  expect(classifyLink(chain, "a", "c")).toBe("fwd");
  expect(classifyLink(chain, "c", "b")).toBe("loop");
  expect(classifyLink(chain, "d", "a")).toBe("loop");
  expect(classifyLink(chain, "a", "a")).toBeNull();
  expect(classifyLink(chain, "a", "b")).toBeNull();
});

test("addEdge는 되돌림 표시를 붙이고 걸 수 없으면 그대로", () => {
  const w = addEdge(chain, "c", "b");
  expect(w.edges[w.edges.length - 1]).toEqual({ from: "c", to: "b", loop: true });
  expect(addEdge(chain, "a", "a")).toBe(chain);
});

test("노드를 지우면 연결을 정리하고 끊긴 되돌림도 뺀다", () => {
  const w = removeNode(addEdge(chain, "c", "a"), "b");
  expect(w.edges).toEqual([{ from: "c", to: "d", loop: false }]);
  expect(removeNode(wf([node("a")]), "a").nodes).toHaveLength(0);
  expect(cleanEdges(chain)).toBe(chain);
});

test("세션: 사용자 제외 노드마다 하나, 읽기 전용은 노드 값", () => {
  const w = wf([node("a"), node("b"), node("c", "codex", { readonly: true }), node("d", "codex", { model: "m" }), node("u", "user")]);
  expect(combos(w).map((c) => `${c.agent}|${c.model}|${c.readonly}`)).toEqual(["claude||false", "claude||false", "codex||true", "codex|m|false"]);
  expect(combos(wf([node("a", "codex", { readonly: true }), node("b", "codex")])).map((c) => c.readonly)).toEqual([true, false]);
});

test("세션 수 규칙", () => {
  expect([0, 1, 2, 4, 8, 9].map(sessionPlan)).toEqual(["none", "single", "group", "group", "group", "blocked"]);
});

test("검증", () => {
  expect(validate(chain)).toBeNull();
  expect(validate({ ...chain, name: " " })).toMatch(/이름/);
  expect(validate(wf([node("u", "user")]))).toMatch(/Claude 또는 Codex/);
  expect(validate(wf([node("a", "claude", { readonly: true })]))).toMatch(/읽기 전용/);
  expect(validate(newWorkflow())).toMatch(/노드/); // 빈 캔버스로 시작, 노드를 추가해야 저장
});

test("적용 확인 전 표시", () => {
  expect(unverified(node("a"))).toBe(false);
  expect(unverified(node("a", "claude", { model: "x" }))).toBe(true);
  expect(unverified(node("a", "codex", { readonly: true }))).toBe(true);
  expect(unverified(node("a", "user"))).toBe(false);
});

const run = (w: Workflow, nodeState: WorkflowRun["nodeState"], extra: Partial<WorkflowRun> = {}): WorkflowRun => ({
  key: "g:1", workflowId: w.id, workflow: w, projectId: "p", nodeState, round: 1, hold: false,
  lastReportAt: 0, startedAt: 0, lessonsOn: true, sessions: [], ...extra,
});

test("gst: 상태 이름·순서 불일치", () => {
  expect(gst(run(chain, {}), false).label).toBe("대기");
  expect(gst(run(chain, { a: "run", b: "run" }), false).label).toBe("진행 중 · 2개 동시");
  expect(gst(run(chain, { a: "run" }), true).label).toBe("승인 대기");
  expect(gst(run(chain, { d: "ask" }), false).label).toBe("사용자 확인 대기");
  expect(gst(run(chain, {}, { hold: true }), false).tone).toBe("wait");
  const all = gst(run(chain, { a: "done", b: "done", c: "done", d: "done" }), true);
  expect(all.label).toBe("완료");
  const g = gst(run(chain, { a: "done", c: "run" }), false);
  expect(g.bad).toBe(1); // c의 앞 b가 안 끝남
  expect(g.names).toBe("tc");
  expect(chipLabel(run(chain, { a: "done" }))).toBe("버그 · 1/4");
});

test("agoText", () => {
  expect(agoText(undefined, 1)).toBe("기록 없음");
  expect(agoText(1000, 1000 + 30_000)).toBe("방금");
  expect(agoText(0 + 1, 3 * 60_000 + 1)).toBe("3분 전");
});

test("그래프 단계와 되돌림 여백", () => {
  const w = wf([node("a"), node("b"), node("c"), node("d")], [["a", "b"], ["a", "c"], ["b", "d"], ["c", "d"], ["d", "b", true]]);
  const l = graphLayout(w);
  expect(l.levels).toEqual({ a: 0, b: 1, c: 1, d: 2 });
  expect(l.width).toBe(3 * 194 - 44);
  expect(l.height).toBe(2 * 60 - 14 + 14 + 20); // 되돌림 가로 길 하나
  expect(l.pos.a[1]).toBeGreaterThan(0); // 가운데 맞춤
});

test("배율은 0.35~1", () => {
  expect(fitScale(2000, 2000, [{ x: 0, y: 0 }])).toBe(1);
  expect(fitScale(50, 50, [{ x: 0, y: 0 }])).toBeLessThan(0.35); // 아주 먼 노드도 보이게 최소 0.1
  expect(fitScale(500, 2000, [{ x: 300, y: 0 }])).toBeCloseTo(500 / 500);
});

test("파일 보기 글", () => {
  const y = yamlText(addEdge(chain, "c", "b"));
  expect(y).toContain("max_rounds: 3");
  expect(y).toContain("loop_back_from: [c]");
  expect(y).toContain("confirm: true");
  expect(y).toContain("model: 기본");
});

test("환경에 맞는 셸", () => {
  const sh = [{ id: "powershell" }, { id: "wsl:Ubuntu" }];
  expect(shellForEnv("WSL", sh)).toBe("wsl:Ubuntu");
  expect(shellForEnv("Windows", sh, "wsl:Ubuntu")).toBe("powershell");
  expect(shellForEnv("WSL", [{ id: "powershell" }])).toBeUndefined();
});

test("담당을 Codex·사용자로 바꾸면 계정을 비운다(Claude만 계정을 쓴다)", () => {
  const c = node("a", "claude", { account: "a@x.com" });
  expect(setAgent(c, "codex").account).toBe("");
  expect(setAgent(c, "user").account).toBe("");
  expect(setAgent(c, "claude").account).toBe("a@x.com");
});

test("hold면 모두 완료여도 사용자 확인 대기가 먼저", () => {
  const w = wf([node("a")]);
  const run = { key: "s:1", workflowId: "w", workflow: w, projectId: "p", nodeState: { a: "done" as const }, round: 3, hold: true, lastReportAt: 0, startedAt: 0, lessonsOn: false, sessions: [] } as WorkflowRun;
  expect(gst(run, false).label).toBe("사용자 확인 대기");
  expect(gst({ ...run, hold: false }, false).label).toBe("완료");
});

test("지침서 검증: .md만, 사용자 노드 불가, 담당을 user로 바꾸면 비운다", async () => {
  const { validate, setAgent, GUIDE_OK } = await import("./workflow");
  expect(GUIDE_OK("D:\\a\\b.MD")).toBe(true);
  expect(GUIDE_OK("a.txt")).toBe(false);
  expect(GUIDE_OK("a\n.md")).toBe(false);
  expect(GUIDE_OK("a".repeat(258) + ".md")).toBe(false);
  expect(setAgent({ id: "a", title: "t", agent: "claude", model: "", account: "", skills: [], readonly: false, prompt: "", guide: "x.md", x: 0, y: 0 }, "user").guide).toBe("");
  void validate;
});

test("M2: 사용자 노드가 선행해도 첫 담당은 위상 순서상 첫 비-사용자 노드", async () => {
  const { firstComboIndex } = await import("./workflow");
  const nd = (id: string, agent: "claude" | "codex" | "user") => ({ id, title: id, agent, model: "", account: "", skills: [], readonly: false, prompt: "", guide: "", x: 0, y: 0 });
  const nodes = [nd("a", "claude"), nd("b", "codex"), nd("u", "user")];
  const e = (from: string, to: string, loop = false) => ({ from, to, loop });
  expect(firstComboIndex({ nodes, edges: [e("u", "b"), e("b", "a")] })).toBe(1); // 사용자→B→A: B(codex)
  expect(firstComboIndex({ nodes, edges: [e("a", "b")] })).toBe(0);
  expect(firstComboIndex({ nodes, edges: [e("b", "a"), e("a", "b", true)] })).toBe(1);
  // 같은 조합이어도 노드마다 세션: 사용자→B2→B1(둘 다 codex)이면 첫 담당은 B2의 세션 번호
  const same = [nd("b1", "codex"), nd("u", "user"), nd("b2", "codex")];
  expect(firstComboIndex({ nodes: same, edges: [e("u", "b2"), e("b2", "b1")] })).toBe(1);
});

test("nextStep: 같은 에이전트 3단계도 세션 1·2·3, 옛 Run(세션 수 불일치)은 세션을 가리키지 않는다", () => {
  const w = wf([node("a"), node("b"), node("c")], [["a", "b"], ["b", "c"]]);
  const base = { workflow: w, nodeState: { a: "done" }, hold: false } as never;
  const ns = nextStep({ ...(base as object), sessions: ["s1", "s2", "s3"] } as never)!;
  expect([ns.session, ns.sessionId, ns.prev]).toEqual([2, "s2", [1]]);
  expect(nextStep({ ...(base as object), sessions: ["s1"] } as never)!.sessionId).toBeNull();
});

test("nextStep: 완료 다음 단계·담당 세션·앞 단계 세션, 멈춤·완료면 null", () => {
  const w = wf([node("a", "claude"), node("b", "codex"), node("u", "user"), node("c", "claude")], [["a", "b"], ["b", "u"], ["u", "c"]]);
  const run = (nodeState: WorkflowRun["nodeState"], hold = false) => ({ workflow: w, nodeState, sessions: ["s1", "s2", "s3"], hold });
  expect(nextStep(run({ a: "run" }))).toMatchObject({ no: 1, session: 1, sessionId: "s1", hasPred: false });
  expect(nextStep(run({ a: "done" }))).toMatchObject({ no: 2, session: 2, sessionId: "s2", prev: [1], hasPred: true });
  expect(nextStep(run({ a: "done", b: "done", u: "ask" }))).toMatchObject({ no: 3, session: null, sessionId: null });
  expect(nextStep(run({ a: "done", b: "done", u: "done" }))).toMatchObject({ no: 4, session: 3, prev: [] });
  expect(nextStep(run({ a: "done", b: "done", u: "done", c: "done" }))).toBeNull();
  expect(nextStep(run({ a: "done" }, true))).toBeNull();
  // 되돌림으로 상태가 지워진 단계는 선행이 끝나 있으면 다시 현재 단계
  expect(nextStep(run({ a: "done" }))?.no).toBe(2);
});

test("nextStep: 선행 미완료 단계 번호(missing) — 순서 어긋나게 시작한 합류 단계", () => {
  const w = wf([node("c", "claude"), node("a", "claude"), node("b", "codex")], [["a", "c"], ["b", "c"]]);
  const run = (nodeState: WorkflowRun["nodeState"]) => ({ workflow: w, nodeState, sessions: ["s1", "s2", "s3"], hold: false });
  expect(nextStep(run({ c: "run", a: "done" }))).toMatchObject({ no: 1, missing: [3] });
  expect(nextStep(run({ a: "done", b: "done" }))).toMatchObject({ no: 1, missing: [] });
});
