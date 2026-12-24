import type { ChangedFile } from "./api";

/* 변경 사항 화면의 폴더 트리와 숨김 규칙. 경로는 모두 `/`로 잇고, Windows처럼 대소문자를 가리지 않고 견준다. */

/** 규칙과 견줄 때의 경로. 폴더는 끝에 `/`가 붙는다. */
export const keyOf = (f: ChangedFile) => {
  const path = f.relPath.replace(/\\/g, "/").replace(/\/$/, "");
  return !f.isDir ? path : path === "." ? "./" : `${path}/`;
};

// ───────────── 숨김 규칙 ─────────────
// `*.log` 확장자 · `/upload/` 이름이 같은 모든 폴더 · `src/upload/` 그 폴더 · `a/b.txt` 그 파일

/** 트리에서 고른 폴더·파일 규칙(직접 적은 `*.log`·`/upload/`가 아닌 것). */
export const isPathRule = (rule: string) => !/^[*/]/.test(rule);

/**
 * 규칙들을 미리 풀어 두고 경로 하나를 빠르게 견준다(규칙 수백 개 × 파일 수만 개).
 * 폴더 규칙은 같은 이름의 항목 자체도 가린다: 지운 폴더는 디스크에 없어 파일처럼 온다.
 */
export function matcher(rules: string[]): (key: string) => boolean {
  const exts: string[] = [];
  const names: string[] = [];
  const paths = new Set<string>();
  for (const rule of rules) {
    const r = rule.toLowerCase();
    if (r.startsWith("*.")) exts.push(r.slice(1));
    else if (r.startsWith("/")) names.push(r);
    else paths.add(r);
  }
  return (key) => {
    const k = key.toLowerCase();
    if (exts.some((x) => k.endsWith(x)) || paths.has(k)) return true;
    const dir = k.endsWith("/") ? k : `${k}/`;
    if (names.some((x) => `/${dir}`.includes(x))) return true;
    if (paths.size) for (let i = dir.indexOf("/"); i >= 0; i = dir.indexOf("/", i + 1)) if (paths.has(dir.slice(0, i + 1))) return true;
    return false;
  };
}
export const hits = (rule: string, key: string) => matcher([rule])(key);

export const ruleKind = (rule: string) =>
  rule.startsWith("*.") ? "확장자" : rule.startsWith("/") ? "이름이 같은 모든 폴더" : rule.endsWith("/") ? "폴더 · 하위 포함" : "파일";

/** 트리에서 고른 규칙이 이 폴더나 파일을 덮는지. */
export const covered = (rules: string[], key: string) => matcher(rules.filter(isPathRule))(key);

const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
/** 규칙이 key 자신이거나 그 폴더 안의 것인지. */
const within = (rule: string, key: string) => isPathRule(rule) && (same(rule, key) || (key.endsWith("/") && hits(key, rule)));

/** 폴더나 파일을 숨긴다. 폴더면 그 안에 따로 걸어 둔 규칙은 필요 없어진다. */
export const hide = (rules: string[], key: string) =>
  covered(rules, key) ? rules : [...rules.filter((r) => !within(r, key)), key];

/** 다시 보이게 한다. 상위 폴더 규칙에 덮여 있으면 그 규칙을 나머지 항목으로 나눈다(`split`이 나눈 규칙). */
export function show(rules: string[], key: string, tree: Folder): { rules: string[]; split?: string } {
  let next = rules.filter((r) => !within(r, key));
  // 겹쳐 적은 상위 규칙이 여럿이어도 가장 바깥 것 하나로 나누면 된다.
  const ups = next.filter((r) => isPathRule(r) && r.endsWith("/") && hits(r, key)).sort((a, b) => a.length - b.length);
  if (!ups.length) return { rules: next };
  next = next.filter((r) => !ups.includes(r));
  const add = (folder: Folder) => {
    for (const d of folder.dirs.values()) if (!same(d.path, key)) (hits(d.path, key) ? add(d) : next.push(d.path));
    for (const f of folder.files) if (!same(f.path, key)) next.push(f.path);
  };
  const top = find(tree, ups[0]);
  if (top) add(top);
  return { rules: next, split: ups[0] };
}

/** 직접 적은 글을 규칙으로 바꾼다. 알 수 없거나 그런 경로가 없으면 undefined. */
export function typedRule(text: string, tree: Folder): string | undefined {
  const t = text.trim().replace(/\\/g, "/");
  if (/^\*\.[^*?/\s]+$/.test(t)) return t;
  const path = t.replace(/^\/+|\/+$/g, "").replace(/\/{2,}/g, "/");
  if (!path || /[*?:]/.test(path) || /^\.{1,2}(\/|$)/.test(path)) return undefined;
  if (!t.startsWith("/")) {
    const folder = find(tree, `${path}/`);
    if (folder) return folder.path;
    const file = find(tree, path.split("/").slice(0, -1).join("/") + "/")?.files.find((f) => same(f.path, path));
    if (file) return file.path;
    // 찾지 못한 이름을 폴더로 짐작하면, 숨겼다고 여긴 파일이 커밋된다.
    if (!t.endsWith("/")) return undefined;
  }
  return `/${path}/`;
}

// ───────────── 트리 ─────────────

export type Leaf = { path: string; name: string; file?: ChangedFile };
export type Folder = {
  /** 끝에 `/`가 붙는다. 맨 위는 빈 글. */
  path: string;
  name: string;
  dirs: Map<string, Folder>;
  files: Leaf[];
  /** 폴더 자체의 변경(SVN에 새로 추가한 폴더 등). */
  own?: ChangedFile;
};

const folder = (path: string, name: string): Folder => ({ path, name, dirs: new Map(), files: [] });

export function find(tree: Folder, path: string): Folder | undefined {
  let at: Folder | undefined = tree;
  for (const part of path.toLowerCase().split("/").filter(Boolean)) at = at?.dirs.get(part);
  return at;
}

/** 바뀐 파일과(있으면) 나머지 파일 이름으로 트리를 만든다. 폴더 먼저, 이름순. */
export function buildTree(name: string, changed: ChangedFile[], others: string[] = []): Folder {
  const root = folder("", name);
  const into = (parts: string[]) => {
    let at = root;
    for (const part of parts) {
      const key = part.toLowerCase();
      let next = at.dirs.get(key);
      if (!next) at.dirs.set(key, (next = folder(`${at.path}${part}/`, part)));
      at = next;
    }
    return at;
  };
  const put = (path: string, file?: ChangedFile) => {
    const parts = path.split("/");
    const last = parts.pop()!;
    into(parts).files.push({ path, name: last, file });
  };
  const seen = new Set<string>();
  for (const f of changed) {
    if (f.isDir) continue;
    const key = keyOf(f);
    seen.add(key.toLowerCase());
    put(key, f);
  }
  for (const path of others) if (!seen.has(path.toLowerCase())) put(path);
  for (const f of changed) {
    if (!f.isDir) continue;
    const key = keyOf(f);
    if (f.propOnly) {
      // 폴더 속성은 안의 파일과 따로 커밋하므로 그 폴더 안에 한 줄로 보인다.
      into(key === "./" ? [] : key.split("/").filter(Boolean)).files.unshift({ path: key, name: "폴더 속성", file: f });
      continue;
    }
    const at = find(root, key);
    if (at) at.own = f;
    else {
      const parts = key.split("/").filter(Boolean);
      const last = parts.pop()!;
      into(parts).files.push({ path: key, name: last, file: f });
    }
  }
  const order = new Intl.Collator("ko", { numeric: true });
  const sort = (at: Folder) => {
    at.dirs = new Map([...at.dirs].sort((a, b) => order.compare(a[1].name, b[1].name)));
    at.files.sort((a, b) => order.compare(a.name, b.name));
    at.dirs.forEach(sort);
  };
  sort(root);
  return root;
}

/** 폴더 안의 모든 파일(하위 포함). */
export function leaves(at: Folder, out: Leaf[] = []): Leaf[] {
  at.dirs.forEach((d) => leaves(d, out));
  for (const f of at.files) out.push(f);
  return out;
}

/** 폴더 안의 모든 변경(하위 포함, 폴더 자체의 변경도). */
export function changesIn(at: Folder, out: ChangedFile[] = []): ChangedFile[] {
  if (at.own) out.push(at.own);
  at.dirs.forEach((d) => changesIn(d, out));
  for (const f of at.files) if (f.file) out.push(f.file);
  return out;
}

export type TreeRow = { depth: number; name: string } & ({ folder: Folder; open: boolean; leaf?: undefined } | { leaf: Leaf; folder?: undefined });

/** 화면에 보일 줄. `join`이면 하위 폴더 하나뿐인 폴더를 `java/sample`처럼 한 줄로 합친다. */
export function flatten(tree: Folder, isOpen: (f: Folder) => boolean, join: boolean): TreeRow[] {
  const rows: TreeRow[] = [];
  const walk = (at: Folder, name: string, depth: number) => {
    while (join && at !== tree && at.files.length === 0 && at.dirs.size === 1) {
      at = at.dirs.values().next().value!;
      name += `/${at.name}`;
    }
    const open = isOpen(at);
    rows.push({ folder: at, name, depth, open });
    if (!open) return;
    at.dirs.forEach((d) => walk(d, d.name, depth + 1));
    for (const leaf of at.files) rows.push({ leaf, name: leaf.name, depth: depth + 1 });
  };
  walk(tree, tree.name, 0);
  return rows;
}

// ───────────── 커밋·되돌리기 대상 ─────────────

const isNewFolder = (f: ChangedFile) => !!f.isDir && !f.propOnly && (f.status === "A" || f.status === "R");
/** SVN에 새로 추가했거나 지운 폴더. 안의 파일과 떼어 다룰 수 없다. 지운 것은 폴더인지 알 수 없어 모두 넣는다. */
const wholeFolder = (f: ChangedFile) => f.status === "D" || isNewFolder(f);

/**
 * 고른 파일로 실제 작업 대상을 정한다. `all`은 숨긴 것까지 모든 변경, `visible`은 화면에 보이는 것이다.
 * - 새 폴더는 안의 파일을 하나라도 고르면 함께 커밋한다(부모가 없으면 svn이 거절한다). 고른 개수에는 넣지 않는다.
 * - 지운 폴더를 커밋하면 안이 모두 지워지므로, 안의 변경을 하나라도 뺐거나 숨겼으면 커밋하지 않는다.
 * - 되돌릴 때 폴더는 안의 변경을 모두 골랐을 때만 통째로 되돌린다. 숨긴 파일이 딸려 가지 않게 한다.
 */
export function targets(all: ChangedFile[], visible: ChangedFile[], checked: Set<string>) {
  const inside = (list: ChangedFile[], dir: ChangedFile) => {
    const key = keyOf(dir).replace(/\/?$/, "/");
    return list.filter((f) => f !== dir && hits(key, keyOf(f)));
  };
  const chosen = new Set(visible.filter((f) => checked.has(f.relPath)));
  const allChosen = (f: ChangedFile) => inside(all, f).every((x) => chosen.has(x));
  const picked = [...chosen].filter((f) => (f.status === "D" ? allChosen(f) : !(isNewFolder(f) && inside(visible, f).length > 0)));
  const pickedSet = new Set(picked);
  const parents = all.filter((f) => isNewFolder(f) && !pickedSet.has(f) && inside(picked, f).length > 0);
  const whole = [...picked.filter(wholeFolder), ...parents].filter(allChosen);
  return {
    count: picked.length,
    commit: [...parents, ...picked].map((f) => f.relPath),
    revertFiles: picked.filter((f) => !wholeFolder(f)).map((f) => f.relPath),
    revertFolders: whole.map((f) => f.relPath),
  };
}
