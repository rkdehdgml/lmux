import { expect, test } from "vitest";
import { changedPart, isSource, sideBySide } from "./sideBySide";

const view = (diff: string) => sideBySide(diff).rows.map((r) => [r.kind, r.left?.no, r.left?.text, r.right?.no, r.right?.text]);

test("고친 줄은 나란히, 더하거나 지운 줄은 반대쪽을 비우고 줄 번호를 따로 센다", () => {
  const diff = "--- a\n+++ b\n@@ -1,4 +1,3 @@\n a\r\n-b\r\n-c\r\n+B\r\n d\r\n";
  expect(view(diff)).toEqual([
    ["same", 1, "a", 1, "a"],
    ["mod", 2, "b", 2, "B"],
    ["del", 3, "c", undefined, undefined],
    ["same", 4, "d", 3, "d"],
  ]);
  expect(sideBySide(diff).blocks).toEqual([{ kind: "mod", at: 1, n: 1 }, { kind: "del", at: 2, n: 1 }]);
});

test("본문이 --나 ++로 시작해도 머리글로 읽지 않고, 줄 끝 안내와 SVN 속성 글은 넘긴다", () => {
  const diff = "Index: q.sql\n--- q.sql\t(revision 1)\n+++ q.sql\n@@ -1 +1,2 @@\n--- 옛 주석\n+++ 새\n+x\n\\ No newline at end of file\n\nProperty changes on: q.sql\n## -0,0 +1 ##\n+native\n";
  expect(view(diff)).toEqual([
    ["mod", 1, "-- 옛 주석", 1, "++ 새"],
    ["add", undefined, undefined, 2, "x"],
  ]);
});

test("앞 공백 없이 온 빈 줄도 같은 줄로 센다", () => {
  expect(view("@@ -1,3 +1,3 @@\n a\n\n-b\n+c\n")).toEqual([["same", 1, "a", 1, "a"], ["same", 2, "", 2, ""], ["mod", 3, "b", 3, "c"]]);
});

test("새 파일과 지운 파일, 떨어진 두 곳(줄인 부분 표시), 빈 비교", () => {
  expect(view("@@ -0,0 +1,2 @@\n+a\n+\n")).toEqual([["add", undefined, undefined, 1, "a"], ["add", undefined, undefined, 2, ""]]);
  expect(view("@@ -1 +0,0 @@\n-a\n")).toEqual([["del", 1, "a", undefined, undefined]]);
  const two = sideBySide("@@ -5 +5 @@\n-a\n+b\n@@ -9,0 +10 @@\n+c\n");
  expect(two.rows.map((r) => r.kind)).toEqual(["gap", "mod", "gap", "add"]);
  expect(two.rows[3].right).toEqual({ no: 10, text: "c" });
  expect(two.blocks).toEqual([{ kind: "mod", at: 1, n: 1 }, { kind: "add", at: 3, n: 1 }]);
  expect(sideBySide("@@ -1,3 +0,0 @@\n-a\n-b\n-c\n").blocks).toEqual([{ kind: "del", at: 0, n: 3 }]);
  expect(sideBySide("")).toEqual({ rows: [], blocks: [] });
});

test("고친 줄에서 달라진 부분만 찾고, 겹치는 곳이 거의 없으면 줄 전체로 본다", () => {
  expect(changedPart("int a = 1;", "int a = 20;")).toEqual([8, 9, 10]);
  expect(changedPart("aa", "aaa")).toEqual([2, 2, 3]);
  expect(changedPart("return x;", "    // 주석을 새로 썼다")).toBeUndefined();
});

test("소스만 비교한다", () => {
  for (const p of ["src/A.java", "a.jsp", "Dockerfile", ".gitignore", "q.sql", "b.xml"]) expect(isSource(p)).toBe(true);
  for (const p of ["보고서.hwp", "a.HWPX", "표.xlsx", "x.pdf", "img/a.png", "lib.jar"]) expect(isSource(p)).toBe(false);
});
