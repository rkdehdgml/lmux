import type { Point, Rect } from "./edgeRoute";

/** 되돌림(점선)끼리 떨어져 있어야 하는 최소 거리. */
export const LOOP_GAP = 8;
export type LoopPath = { d: string; pts: Point[] };

const P = (x: number, y: number): Point => ({ x, y });

/** 직각으로 꺾이는 점열을 모서리가 둥근 경로로. */
export function roundPath(pts: Point[], radius = 8): string {
  let d = `M${pts[0].x} ${pts[0].y}`;
  for (let i = 1; i < pts.length - 1; i++) {
    const [a, b, c] = [pts[i - 1], pts[i], pts[i + 1]];
    const la = Math.hypot(b.x - a.x, b.y - a.y), lc = Math.hypot(c.x - b.x, c.y - b.y);
    const r = Math.min(radius, la / 2, lc / 2);
    if (!r) continue;
    d += ` L${b.x - ((b.x - a.x) / la) * r} ${b.y - ((b.y - a.y) / la) * r}`;
    d += ` Q${b.x} ${b.y} ${b.x + ((c.x - b.x) / lc) * r} ${b.y + ((c.y - b.y) / lc) * r}`;
  }
  const last = pts[pts.length - 1];
  return `${d} L${last.x} ${last.y}`;
}

type Seg = { a: Point; b: Point };
export const segments = (pts: Point[]): Seg[] =>
  pts.slice(1).map((b, i) => ({ a: pts[i], b })).filter((s) => s.a.x !== s.b.x || s.a.y !== s.b.y);

/** 두 직각 선분이 나란히 붙어 겹쳐 보이는지(교차는 겹침이 아니다). */
export function overlaps(s: Seg, t: Seg, gap = LOOP_GAP): boolean {
  const sv = s.a.x === s.b.x, tv = t.a.x === t.b.x;
  if (sv !== tv) return false;
  const [near, s0, s1, t0, t1] = sv
    ? [Math.abs(s.a.x - t.a.x), s.a.y, s.b.y, t.a.y, t.b.y]
    : [Math.abs(s.a.y - t.a.y), s.a.x, s.b.x, t.a.x, t.b.x];
  return near < gap && Math.min(Math.max(s0, s1), Math.max(t0, t1)) > Math.max(Math.min(s0, s1), Math.min(t0, t1));
}

const side = (a: Point, b: Point, c: Point) => Math.sign((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x));
const crosses = (s: Seg, t: Seg) =>
  side(s.a, s.b, t.a) * side(s.a, s.b, t.b) < 0 && side(t.a, t.b, s.a) * side(t.a, t.b, s.b) < 0;

/** 직각 선분이 상자(여백 포함)를 지나는지. */
const hitsRect = (s: Seg, r: Rect, m: number) =>
  Math.max(s.a.x, s.b.x) > r.x - m && Math.min(s.a.x, s.b.x) < r.x + r.w + m &&
  Math.max(s.a.y, s.b.y) > r.y - m && Math.min(s.a.y, s.b.y) < r.y + r.h + m;

/** 0, 1, 2… → .5, .25, .75, .125… 몇 개가 와도 서로 다른 자리. */
function slot(i: number): number {
  let f = 0, step = 0.5;
  for (let k = i + 1; k > 0; k = Math.floor(k / 2), step /= 2) f += step * (k % 2);
  return f;
}

type Side = "left" | "right" | "top" | "bottom";
type End = { side: Side; port: Point; stub?: number; extra?: number };
const COST = { overlap: 1e4, outside: 300, cross: 120, against: 200 };
const opposite = { top: "bottom", bottom: "top" } as const;
/** 노드와의 여백과 그때 쓸 짧은 길이. 틈이 좁아 길이 없으면 다음 것으로 다시 찾는다. */
const TRIES = [{ m: 8, stubs: [12, 22, 9] }, { m: 2, stubs: [4] }];
const LANE_FIRST = 18, LANE_STEP = 12, MAX_TRIES = 8;

/**
 * 편집기의 되돌림 경로들. 짧은 것부터 하나씩, 노드를 지나지 않고 먼저 놓은 되돌림과 겹치지 않는 세로 길을 골라 준다.
 * 나가고 들어오는 점도 되돌림마다 달라 같은 노드에 여럿이 닿아도 갈라져 보인다.
 * ponytail: 후보(나가는 쪽×들어오는 쪽×세로 길)를 모두 매겨 가장 싼 것을 고른다. 전체 최적은 아니다.
 */
export function routeLoops(loops: { from: string; to: string }[], nodes: Record<string, Rect>, forward: Point[][] = []): LoopPath[] {
  const rects = Object.entries(nodes);
  const fwd = forward.flatMap(segments);
  const used = new Map<string, number>();
  const placed: Seg[] = [];
  const out: LoopPath[] = [];
  const key = (id: string, s: Side) => `${id}|${s}`;
  const port = (id: string, s: Side): Point => {
    const r = nodes[id];
    const taken = used.get(key(id, s)) ?? 0;
    // 위·아래 가운데는 앞으로 가는 연결의 자리라 비워 둔다
    const f = slot(s === "top" || s === "bottom" ? taken + 1 : taken);
    if (s === "left" || s === "right") return P(s === "left" ? r.x : r.x + r.w, r.y + r.h * f);
    return P(r.x + r.w * f, s === "top" ? r.y : r.y + r.h);
  };
  const ends = (id: string, vertical: "top" | "bottom", stubs: number[]): End[] => [
    { side: "right", port: port(id, "right") },
    { side: "left", port: port(id, "left") },
    ...stubs.map((stub) => ({ side: vertical, port: port(id, vertical), stub })),
    // 양옆과 제 방향이 모두 막힌 노드를 위한 반대쪽 길
    ...stubs.map((stub) => ({ side: opposite[vertical], port: port(id, opposite[vertical]), stub, extra: COST.against })),
  ];
  const stubY = (e: End) => e.port.y + (e.side === "top" ? -1 : 1) * (e.stub ?? 0);
  /** 끝점에서 노드에 막히지 않고 옆으로 갈 수 있는 구간(없으면 빈 배열). */
  const reach = (e: End, id: string, m: number): { e: End; lo: number; hi: number }[] => {
    const y = stubY(e);
    let lo = e.side === "right" ? e.port.x : -Infinity, hi = e.side === "left" ? e.port.x : Infinity;
    for (const [rid, r] of rects) {
      if (rid === id) continue;
      if (e.stub && hitsRect({ a: e.port, b: P(e.port.x, y) }, r, m)) return [];
      if (y <= r.y - m || y >= r.y + r.h + m) continue;
      if (e.port.x > r.x - m && e.port.x < r.x + r.w + m) return [];
      if (r.x > e.port.x) hi = Math.min(hi, r.x - m);
      else lo = Math.max(lo, r.x + r.w + m);
    }
    return lo < hi ? [{ e, lo, hi }] : [];
  };
  const span = (l: { from: string; to: string }) =>
    Math.abs(nodes[l.from].y - nodes[l.to].y) + Math.abs(nodes[l.from].x - nodes[l.to].x);
  const order = loops.map((l, i) => ({ l, i })).sort((a, b) => span(a.l) - span(b.l) || a.i - b.i);

  for (const { l, i } of order) {
    const lanes = new Set<number>();
    for (const [, r] of rects) {
      for (let k = 0; k <= Math.min(out.filter(Boolean).length, MAX_TRIES); k++) {
        lanes.add(r.x + r.w + LANE_FIRST + k * LANE_STEP);
        lanes.add(r.x - LANE_FIRST - k * LANE_STEP);
      }
    }
    type Best = { cost: number; pts: Point[]; a: End; b: End };
    const make = (a: End, b: End, x: number): Point[] => {
      const ay = stubY(a), by = stubY(b);
      return [a.port, ...(a.stub ? [P(a.port.x, ay)] : []), P(x, ay), P(x, by), ...(b.stub ? [P(b.port.x, by)] : []), b.port];
    };
    let best: Best | undefined;
    for (const { m, stubs } of TRIES) {
      if (best) break;
      const starts = ends(l.from, "bottom", stubs).flatMap((e) => reach(e, l.from, m)), stops = ends(l.to, "top", stubs).flatMap((e) => reach(e, l.to, m));
      for (const { e: a, lo: alo, hi: ahi } of starts) {
        for (const { e: b, lo: blo, hi: bhi } of stops) {
          const ay = stubY(a), by = stubY(b), lo = Math.max(alo, blo), hi = Math.min(ahi, bhi);
          const fixed = (a.stub ?? 0) + (b.stub ?? 0) + Math.abs(ay - by) + (a.extra ?? 0) + (b.extra ?? 0);
          for (const x of lanes) {
            if (x <= lo || x >= hi) continue;
            let cost = fixed + Math.abs(x - a.port.x) + Math.abs(x - b.port.x) + (x < 0 ? COST.outside : 0);
            const limit = best?.cost ?? Infinity;
            if (cost >= limit) continue; // 이미 더 싼 길이 있으면 나머지는 재지 않는다
            const lane = { a: P(x, ay), b: P(x, by) };
            if (rects.some(([, r]) => hitsRect(lane, r, m))) continue;
            const pts = make(a, b, x), segs = segments(pts);
            for (const s of segs) for (const t of placed) cost += overlaps(s, t) ? COST.overlap : crosses(s, t) ? COST.cross : 0;
            if (cost >= limit) continue;
            for (const s of segs) for (const t of fwd) if (crosses(s, t)) cost += COST.cross;
            if (cost < limit) best = { cost, pts, a, b };
          }
        }
      }
    }
    if (!best) {
      // 노드가 서로 포개져 빈 길이 없을 때: 맨 오른쪽 바깥으로 크게 돈다
      const a = ends(l.from, "bottom", [])[0], b = ends(l.to, "top", [])[0];
      best = { cost: Infinity, pts: make(a, b, Math.max(...lanes) + placed.length * LANE_STEP), a, b };
    }
    used.set(key(l.from, best.a.side), (used.get(key(l.from, best.a.side)) ?? 0) + 1);
    used.set(key(l.to, best.b.side), (used.get(key(l.to, best.b.side)) ?? 0) + 1);
    placed.push(...segments(best.pts));
    out[i] = { d: roundPath(best.pts), pts: best.pts };
  }
  return out;
}

export type GraphBox = { nw: number; nh: number; gx: number; colH: number };
export const GRAPH_LANE = { first: 14, step: 20, label: 56 }; // label = "↩ 되돌림" 글자 폭 + 여백

/**
 * 홈 가로 그래프의 되돌림 경로들. 노드 아래에 되돌림마다 가로 길을 하나씩 준다(구간이 안 겹치면 같은 길을 나눠 쓴다).
 * 세로로 쌓인 열의 맨 아래가 아닌 노드는 아래 노드를 지나지 않게 옆 틈으로 돌아 나간다.
 */
export function graphLoops(
  loops: { from: string; to: string }[],
  pos: Record<string, [number, number]>,
  levels: Record<string, number>,
  box: GraphBox,
): { paths: (LoopPath & { label: Point })[]; lanes: number } {
  const spans = loops.map((l, i) => ({ ...l, i, lo: Math.min(levels[l.from], levels[l.to]), hi: Math.max(levels[l.from], levels[l.to]) }));
  const lane: number[] = [];
  const rows: { lo: number; hi: number }[][] = [];
  for (const s of [...spans].sort((a, b) => a.hi - a.lo - (b.hi - b.lo) || a.i - b.i)) {
    let k = rows.findIndex((r) => r.every((o) => o.hi < s.lo || o.lo > s.hi));
    if (k < 0) k = rows.push([]) - 1;
    rows[k].push(s);
    lane[s.i] = k;
  }
  const isBottom = (id: string) => Object.keys(pos).every((o) => levels[o] !== levels[id] || pos[o][1] <= pos[id][1]);
  // 오른쪽에서 돌아 들어오는 끝(도착)은 긴 것이 왼쪽, 왼쪽으로 나가는 끝(출발)은 긴 것이 오른쪽이어야 서로 엇갈리지 않는다
  type Stop = { i: number; start: boolean };
  const byLane = (a: Stop, b: Stop) =>
    a.start !== b.start ? (a.start ? -1 : 1) : a.start ? lane[a.i] - lane[b.i] : lane[b.i] - lane[a.i];
  const stops: Stop[] = spans.flatMap((s) => [{ i: s.i, start: true }, { i: s.i, start: false }]);
  const idOf = (s: Stop) => (s.start ? loops[s.i].from : loops[s.i].to);
  const gutter = (s: Stop) => levels[idOf(s)] - (s.start ? 1 : 0); // n번 틈 = n단계 열의 오른쪽
  const legs = stops.map((s) => {
    const id = idOf(s), [x, y] = pos[id], y2 = box.colH + GRAPH_LANE.first + lane[s.i] * GRAPH_LANE.step;
    if (isBottom(id)) {
      const mates = stops.filter((o) => idOf(o) === id).sort(byLane);
      const px = x + (box.nw * (mates.indexOf(s) + 1)) / (mates.length + 1);
      return { s, pts: [P(px, y + box.nh), P(px, y2)] };
    }
    const mates = stops.filter((o) => idOf(o) === id && o.start === s.start).sort((a, b) => lane[a.i] - lane[b.i]);
    const py = y + box.nh * (0.62 + (0.33 * (mates.indexOf(s) + 0.5)) / mates.length); // 가운데는 앞으로 가는 연결의 자리
    const g = gutter(s);
    // 같은 틈: 도착 쪽(왼쪽 열)이 먼저, 출발 쪽(오른쪽 열)이 나중
    const all = stops.filter((o) => gutter(o) === g && !isBottom(idOf(o))).sort((a, b) => (a.start !== b.start ? (a.start ? 1 : -1) : byLane(a, b)));
    const gx = g * (box.nw + box.gx) + box.nw + (box.gx * (all.indexOf(s) + 1)) / (all.length + 1);
    return { s, pts: [P(s.start ? x : x + box.nw, py), P(gx, py), P(gx, y2)] };
  });
  /** 글자 자리: 제 길 가운데에서 가장 가깝고, 더 아래 길로 내려가는 세로선과 같은 줄의 다른 글자를 피하는 곳. */
  const width = (Math.max(0, ...Object.values(levels)) + 1) * (box.nw + box.gx) - box.gx;
  const labels: { x: number; k: number }[] = [];
  const labelX = (i: number, x0: number, x1: number) => {
    const mid = (x0 + x1) / 2, half = GRAPH_LANE.label / 2;
    const cuts = legs.filter((l) => lane[l.s.i] > lane[i]).map((l) => l.pts[l.pts.length - 1].x);
    const mates = labels.filter((l) => l.k === lane[i]).map((l) => l.x);
    const free = (x: number) => x >= half && x <= width - half && cuts.every((c) => Math.abs(c - x) >= half) && mates.every((c) => Math.abs(c - x) >= 2 * half);
    const spots = [mid, ...cuts.flatMap((c) => [c - half, c + half]), ...mates.flatMap((c) => [c - 2 * half, c + 2 * half]), half, width - half];
    const x = spots.filter(free).sort((p, q) => Math.abs(p - mid) - Math.abs(q - mid))[0] ?? mid;
    labels.push({ x, k: lane[i] });
    return x;
  };
  const paths = spans.map((s) => {
    const a = legs[2 * s.i].pts, b = legs[2 * s.i + 1].pts;
    const pts = [...a, ...[...b].reverse()];
    return { d: roundPath(pts), pts, label: P(labelX(s.i, a[a.length - 1].x, b[b.length - 1].x), a[a.length - 1].y + 12) };
  });
  return { paths, lanes: rows.length };
}
