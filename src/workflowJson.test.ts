import { expect, test } from "vitest";
import { parseWorkflow } from "./workflowJson";

const base = (over: object = {}, node: object = {}) =>
  JSON.stringify({ format: "lmux-workflow", version: 1, workflow: { name: "n", env: "WSL", maxRounds: 3, nodes: [{ title: "t", agent: "claude", ...node }], edges: [], ...over } });

test("정상 파일은 통과하고 거절 사례는 한국어 이유를 준다", () => {
  expect(parseWorkflow(base()).ok).toBe(true);
  const err = (t: string) => { const r = parseWorkflow(t); return r.ok ? "" : r.error; };
  expect(err("x".repeat(256 * 1024 + 1))).toContain("256KB");
  expect(err("{")).toContain("JSON");
  expect(err(JSON.stringify({ format: "x", version: 1 }))).toContain("format");
  expect(err(JSON.stringify({ format: "lmux-workflow", version: 2, workflow: {} }))).toContain("버전");
  expect(err(base({ nodes: Array.from({ length: 31 }, () => ({ title: "t", agent: "claude" })) }))).toContain("상한 30");
  expect(err(base({}, { agent: "gpt" }))).toContain("agent");
  expect(err(base({ edges: [{ from: 0, to: 5, loop: false }] }))).toContain("연결");
});

import { hasHidden, showHidden, uniqueImportName } from "./workflowJson";
const e2 = (node: object, over: object = {}) => { const r = parseWorkflow(base(over, node)); return r.ok ? "" : r.error; };

test("스킬 이름 규칙·readonly boolean·상한 초과는 거절한다", () => {
  expect(e2({ skills: ["ok.skill", "a b"] })).toContain("노드 1번의 스킬");
  expect(e2({ skills: ["x".repeat(81)] })).toContain("스킬");
  expect(e2({ agent: "codex", readonly: "true" })).toContain("readonly");
  expect(e2({ agent: "codex", readonly: 1 })).toContain("readonly");
  expect(e2({ agent: "codex" })).toBe("");
  expect(e2({ account: "a".repeat(255) })).toContain("계정");
  expect(e2({ account: "a".repeat(254) })).toBe("");
  expect(e2({ prompt: "가".repeat(2001) })).toContain("지시문");
  expect(e2({ title: "t".repeat(41) })).toContain("이름");
});

test("좌표는 0~5000으로 자르고 비정상이면 전체 재배치한다", () => {
  const nodes = (a: object, b: object) => [{ title: "a", agent: "claude", ...a }, { title: "b", agent: "claude", ...b }];
  const r = parseWorkflow(base({ nodes: nodes({ x: 99999, y: -5 }, { x: 10, y: 20 }) }));
  expect(r.ok && [r.workflow.nodes[0].x, r.workflow.nodes[0].y]).toEqual([5000, 0]);
  const r2 = parseWorkflow(base({ nodes: nodes({ x: 1, y: 1 }, { x: "zz", y: 20 }) }));
  expect(r2.ok && r2.workflow.nodes.map((n) => n.y)).toEqual([30, 145]);
});

test("위험 문자 가시화와 이름 충돌 처리", () => {
  expect(hasHidden("a\u202Eb")).toBe(true);
  expect(hasHidden("abc\n가\t❤️ 👍🏽")).toBe(false);
  expect(hasHidden("a\uFE0F")).toBe(true);
  expect(showHidden("a\u202Eb\u200B")).toBe("a⟦U+202E⟧b⟦U+200B⟧");
  expect(uniqueImportName("a", new Set(["a"]))).toBe("a (2)");
  expect(uniqueImportName("a", new Set(["a", "a (2)"]))).toBe("a (3)");
  const long = "가".repeat(60);
  const n = uniqueImportName(long, new Set([long]));
  expect([...n].length).toBeLessThanOrEqual(60);
  expect(n.endsWith(" (2)")).toBe(true);
});

test("readonly null·선행 점 스킬 거절, 필드 없음은 통과", () => {
  expect(e2({ readonly: null })).toContain("readonly");
  expect(e2({ skills: [".hidden"] })).toContain("스킬");
  expect(e2({ skills: ["ok.skill"] })).toBe("");
  expect(e2({})).toBe("");
});

test("지침서(guide): 내보내기엔 항상 빠지고 가져오기에선 무시한다", async () => {
  const { exportWorkflow, parseWorkflow } = await import("./workflowJson");
  const w = { id: "w", name: "x", env: "WSL" as const, maxRounds: 3, edges: [], nodes: [{ id: "n1", title: "a", agent: "claude" as const, model: "", account: "", skills: [], readonly: false, prompt: "", guide: "D:\\a.md", x: 0, y: 0 }] };
  const out = exportWorkflow(w, true);
  expect(out).not.toContain("guide");
  expect(out).not.toContain("a.md");
  const j = JSON.parse(out);
  j.workflow.nodes[0].guide = "/etc/passwd";
  const r = parseWorkflow(JSON.stringify(j));
  expect(r.ok && r.workflow.nodes[0].guide).toBe("");
  expect(r.ok && r.guideIgnored).toBe(true);
});
