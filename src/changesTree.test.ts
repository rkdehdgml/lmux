import { expect, test } from "vitest";
import type { ChangedFile } from "./api";
import { buildTree, covered, flatten, hide, hits, keyOf, show, targets, typedRule } from "./changesTree";

const f = (relPath: string, status = "M", over: Partial<ChangedFile> = {}) => ({ relPath, status, sessionIds: [], isConflict: false, ...over }) as ChangedFile;
const tree = buildTree("p", [f("src\\a.java")], ["src/b.java", "src/web/x.jsp", "src/web/upload/1.PNG", "src/web/upload/2.txt", "upload/3.txt", "README"]);
const seen = (t = tree, join = false) => flatten(t, () => true, join).map((r) => "  ".repeat(r.depth) + r.name);

test("폴더 먼저 이름순으로 늘어놓고, 하위 폴더 하나뿐인 폴더는 한 줄로 합친다", () => {
  expect(seen()).toEqual(["p", "  src", "    web", "      upload", "        1.PNG", "        2.txt", "      x.jsp", "    a.java", "    b.java", "  upload", "    3.txt", "  README"]);
  expect(seen(buildTree("p", [f("a/b/c/1.txt")]), true)).toEqual(["p", "  a/b/c", "    1.txt"]);
});

test("규칙은 확장자·이름이 같은 모든 폴더·그 폴더·그 파일을 대소문자 없이 가린다", () => {
  const all = ["src/web/upload/1.PNG", "upload/3.txt", "src/uploads/a", "README"];
  const by = (rule: string) => all.filter((k) => hits(rule, k));
  expect(by("*.png")).toEqual(["src/web/upload/1.PNG"]);
  expect(by("/upload/")).toEqual(["src/web/upload/1.PNG", "upload/3.txt"]);
  expect(by("upload/")).toEqual(["upload/3.txt"]);
  expect(by("readme")).toEqual(["README"]);
  expect(hits("upload/", keyOf(f("upload", "?", { isDir: true })))).toBe(true);
});

test("상위 폴더를 숨기면 하위가 모두 숨겨지고 안의 규칙은 합쳐진다", () => {
  const rules = hide(["src/web/x.jsp", "*.log"], "src/web/");
  expect(rules).toEqual(["*.log", "src/web/"]);
  expect(covered(rules, "src/web/upload/2.txt")).toBe(true);
  expect(hide(rules, "src/web/upload/")).toBe(rules);
});

test("숨긴 폴더 안의 하나만 풀면 나머지로 규칙을 나눈다", () => {
  const { rules, split } = show(["*.log", "src/"], "src/web/upload/2.txt", tree);
  expect(split).toBe("src/");
  expect([...rules].sort()).toEqual(["*.log", "src/a.java", "src/b.java", "src/web/upload/1.PNG", "src/web/x.jsp"]);
  expect(covered(rules, "src/web/upload/2.txt")).toBe(false);
  expect(show(["src/a.java", "src/web/"], "src/", tree)).toEqual({ rules: [] });
});

test("직접 적은 글은 있는 경로면 그 경로, 아니면 이름이 같은 모든 폴더로 본다", () => {
  const cases: Record<string, string | undefined> = {
    "*.log": "*.log", " SRC\\web ": "src/web/", "src/a.java": "src/a.java", readme: "README", "/upload/": "/upload/", "none/": "/none/", none: undefined, "a.java": undefined, "C:\\x": undefined,
    "": undefined, "/": undefined, "*": undefined, "*.": undefined, "a*b": undefined, "..": undefined, "../x": undefined, ".settings/": "/.settings/",
  };
  for (const [text, want] of Object.entries(cases)) expect(typedRule(text, tree), text).toBe(want);
});

test("폴더 속성은 안에 한 줄로, 새 폴더의 상태는 폴더 줄에 붙인다", () => {
  const list = [f(".", "M", { isDir: true, propOnly: true }), f("n", "A", { isDir: true }), f("n\\1.txt", "A"), f("empty", "?", { isDir: true })];
  const t = buildTree("p", list);
  expect(seen(t)).toEqual(["p", "  n", "    1.txt", "  폴더 속성", "  empty"]);
  expect(t.dirs.get("n")!.own).toBe(list[1]);
});

const added = [f("n", "A", { isDir: true }), f("n\\m", "A", { isDir: true }), f("n\\m\\1.txt", "A"), f("n\\2.log", "A"), f("x.txt")];
const pick = (...names: string[]) => new Set(names);
const every = pick(...added.map((x) => x.relPath));

test("새 폴더 안의 파일을 고르면 부모 폴더도 커밋하지만, 숨긴 파일은 커밋도 되돌리기도 하지 않는다", () => {
  const visible = added.filter((x) => !hits("*.log", keyOf(x)));
  const t = targets(added, visible, every);
  expect(t).toEqual({ count: 2, commit: ["n", "n\\m", "n\\m\\1.txt", "x.txt"], revertFiles: ["n\\m\\1.txt", "x.txt"], revertFolders: ["n\\m"] });
  expect(targets(added, added, every).revertFolders).toEqual(["n", "n\\m"]);
});

test("안의 파일을 모두 빼면 새 폴더도 커밋하지 않는다", () => {
  expect(targets(added, added, pick("n", "n\\m", "x.txt"))).toEqual({ count: 1, commit: ["x.txt"], revertFiles: ["x.txt"], revertFolders: [] });
});

test("숨긴 파일이 든 새 폴더는 통째로 되돌리지 않고, 지운 폴더는 통째로 되돌린다", () => {
  const list = [f("n", "A", { isDir: true }), f("n\\2.log", "A"), f("d", "D")];
  const t = targets(list, [list[0], list[2]], pick("n", "n\\2.log", "d"));
  expect([t.revertFiles, t.revertFolders]).toEqual([[], ["d"]]);
});

test("안의 변경을 하나라도 뺀 지운 폴더는 커밋하지 않고, 폴더 규칙은 지운 폴더도 가린다", () => {
  const list = [f("d", "D"), f("d\\x.log", "D"), f("d\\keep.txt", "D")];
  const names = pick(...list.map((x) => x.relPath));
  expect(targets(list, [list[0], list[2]], names).commit).toEqual(["d\\keep.txt"]);
  expect(targets(list, list, pick("d", "d\\x.log")).commit).toEqual(["d\\x.log"]);
  expect(targets(list, list, names).revertFolders).toContain("d");
  expect([hits("d/", keyOf(list[0])), hits("/d/", keyOf(list[0]))]).toEqual([true, true]);
});
