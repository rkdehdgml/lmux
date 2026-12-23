import { describe, expect, test } from "vitest";
import type { Workflow } from "./api";
import { type Rect } from "./edgeRoute";
import { overlaps, routeLoops, segments } from "./loopRoute";
import { addEdge, G, graphLayout, NODE_H, NODE_W } from "./workflow";

const wf = (ids: string[], edges: [string, string][], at = (i: number): [number, number] => [0, i * 115]): Workflow =>
  edges.reduce((w, [a, b]) => addEdge(w, a, b), {
    id: "w", name: "n", env: "WSL", maxRounds: 3, edges: [],
    nodes: ids.map((id, i) => ({ id, title: id, agent: "claude", prompt: "", x: at(i)[0], y: at(i)[1] })),
  } as unknown as Workflow);

type Path = { pts: { x: number; y: number }[] };
/** 서로 다른 되돌림의 선분 가운데 나란히 붙은 쌍 수. */
const touching = (paths: Path[], gap?: number) =>
  paths.flatMap((p, i) => paths.slice(i + 1).flatMap((q) => segments(p.pts).flatMap((s) => segments(q.pts).filter((t) => overlaps(s, t, gap))))).length;
const throughNode = (paths: Path[], rects: Rect[]) =>
  paths.flatMap((p) => segments(p.pts)).filter((s) => rects.some((r) =>
    Math.max(s.a.x, s.b.x) > r.x + 1 && Math.min(s.a.x, s.b.x) < r.x + r.w - 1 && Math.max(s.a.y, s.b.y) > r.y + 1 && Math.min(s.a.y, s.b.y) < r.y + r.h - 1)).length;

const editor = (w: Workflow) => {
  const rects = Object.fromEntries(w.nodes.map((n) => [n.id, { x: n.x, y: n.y, w: NODE_W, h: NODE_H }]));
  return { paths: routeLoops(w.edges.filter((e) => e.loop), rects), rects: Object.values(rects) };
};
const home = (w: Workflow) => {
  const l = graphLayout(w);
  return { paths: l.loops, rects: Object.values(l.pos).map(([x, y]) => ({ x, y, w: G.NW, h: G.NH })), l };
};

const chain: [string, string][] = [["a", "b"], ["b", "c"], ["c", "d"]];
const cases: Record<string, Workflow> = {
  // 사용자 화면에서 본 배치: 점선이 자기 시작·도착 노드 뒤로 지나가 세 토막으로 보였다
  "되돌림 하나, 가운데 노드가 옆으로": wf(["a", "b", "c"], [["a", "b"], ["b", "c"], ["c", "a"]], (i) => [i === 1 ? 648 : 410, 115 * (i + 1)]),
  "한 노드로 여럿이 돌아옴": wf(["a", "b", "c", "d"], [...chain, ["b", "a"], ["c", "a"], ["d", "a"]]),
  "한 노드에서 여럿으로 돌아감": wf(["a", "b", "c", "d"], [...chain, ["d", "a"], ["d", "b"], ["d", "c"]]),
  "구간이 엇갈림": wf(["a", "b", "c", "d"], [...chain, ["c", "a"], ["d", "b"]]),
  "양옆과 아래가 막힌 노드": wf(["a", "b", "c", "d", "e"], [["a", "b"], ["b", "a"]], (i) => [[200, 0], [200, 200], [20, 200], [380, 200], [200, 278]][i] as [number, number]),
  "막힌 노드 위 틈이 18px": wf(["a", "b", "c", "d", "e"], [["a", "b"], ["b", "a"]], (i) => [[200, 114], [200, 200], [20, 200], [380, 200], [200, 278]][i] as [number, number]),
  "막힌 노드 위 틈이 10px": wf(["a", "b", "c", "d", "e"], [["a", "b"], ["b", "a"]], (i) => [[200, 122], [200, 200], [20, 200], [380, 200], [200, 278]][i] as [number, number]),
  "사방이 7px로 막힌 노드": wf(["a", "b", "c", "d", "e"], [["a", "b"], ["b", "a"]], (i) => [[200, 125], [200, 200], [23, 200], [377, 200], [200, 275]][i] as [number, number]),
  "옆 틈으로 도는 되돌림 둘": wf(["a", "aa", "b", "bb", "c"], [["a", "b"], ["aa", "bb"], ["b", "c"], ["b", "a"], ["c", "a"]], (i) => [[0, 0], [230, 0], [0, 115], [230, 115], [0, 230]][i] as [number, number]),
  "나란한 가지에서 각각 돌아옴": wf(["a", "b", "c", "d", "e"], [["a", "b"], ["a", "c"], ["a", "d"], ["b", "e"], ["c", "e"], ["d", "e"], ["b", "a"], ["c", "a"], ["d", "a"], ["e", "b"], ["e", "c"], ["e", "d"]],
    (i) => [[230, 0], [0, 130], [230, 130], [460, 130], [230, 260]][i] as [number, number]),
};

describe.each(Object.entries(cases))("%s", (_name, w) => {
  test.each([["편집기", editor], ["홈 그래프", home]] as const)("%s: 되돌림끼리 겹치지 않고 노드를 지나지 않는다", (_where, draw) => {
    const { paths, rects } = draw(w);
    expect(paths).toHaveLength(w.edges.filter((e) => e.loop).length);
    expect(touching(paths, 4)).toBe(0);
    expect(throughNode(paths, rects)).toBe(0);
  });
});

test("홈 그래프: 되돌림 선과 글이 그림 안에 들어온다", () => {
  for (const w of Object.values(cases)) {
    const { paths, l } = home(w);
    for (const p of paths) {
      expect(p.pts.every((q) => q.x >= 0 && q.x <= l.width && q.y >= 0 && q.y <= l.height)).toBe(true);
      expect(p.label.y).toBeLessThanOrEqual(l.height);
      // "↩ 되돌림" 글자(폭 약 52) 위로 다른 되돌림의 세로선이 지나지 않는다
      const over = paths.flatMap((q) => segments(q.pts)).filter((s) => s.a.x === s.b.x && Math.abs(s.a.x - p.label.x) < 26
        && Math.min(s.a.y, s.b.y) < p.label.y && Math.max(s.a.y, s.b.y) > p.label.y - 10);
      expect(over).toEqual([]);
    }
  }
});

test("무작위 워크플로 300개에서도 되돌림이 겹치지 않는다", () => {
  let seed = 7;
  const rnd = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
  for (let t = 0; t < 300; t++) {
    const ids = Array.from({ length: 3 + rnd(5) }, (_, i) => `n${i}`);
    const edges: [string, string][] = ids.slice(1).map((id, i) => [ids[rnd(i + 1)], id]);
    for (let k = 0; k < 5; k++) edges.push([ids[rnd(ids.length)], ids[rnd(ids.length)]]);
    const w = wf(ids, edges, (i) => [rnd(3) * 230, i * 115]);
    expect(touching(home(w).paths, 1), `home ${JSON.stringify(edges)}`).toBe(0);
    expect(throughNode(home(w).paths, home(w).rects)).toBe(0);
    const ed = editor(w);
    expect(touching(ed.paths, 4), `editor ${JSON.stringify(edges)}`).toBe(0);
    expect(throughNode(ed.paths, ed.rects)).toBe(0);
  }
});
