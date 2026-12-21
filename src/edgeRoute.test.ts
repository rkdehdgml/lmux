import { expect, test } from "vitest";
import { type Rect, routeEdge } from "./edgeRoute";

const a = { x: 100, y: 0 }, b = { x: 100, y: 400 };
const inside = (p: { x: number; y: number }, r: Rect) => p.x > r.x && p.x < r.x + r.w && p.y > r.y && p.y < r.y + r.h;

test("장애물이 없으면 기본 곡선(경유점 없는 한 구간)", () => {
  const r = routeEdge(a, b, []);
  expect(r.d.match(/C/g)).toHaveLength(1);
});
test("가운데 카드가 있으면 표본이 카드와 겹치지 않는다", () => {
  const card: Rect = { x: 20, y: 180, w: 170, h: 68 };
  const r = routeEdge(a, b, [card]);
  expect(r.d.match(/C/g)!.length).toBeGreaterThan(1);
  expect(r.pts.some((p) => inside(p, card))).toBe(false);
});
test("출발·도착 카드는 호출 쪽이 장애물에서 빼면 우회하지 않는다", () => {
  const r = routeEdge(a, b, []); // 편집기는 from/to 노드를 넘기지 않는다
  expect(r.d.match(/C/g)).toHaveLength(1);
});
test("위로 되돌아가는 선도 계산된다", () => {
  const r = routeEdge(b, a, []);
  expect(r.pts.every((p) => Number.isFinite(p.x) && Number.isFinite(p.y))).toBe(true);
});
