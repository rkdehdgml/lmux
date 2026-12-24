import { useMemo, useState } from "react";
import type { ChangedFile } from "./api";
import { buildTree, covered, find, flatten, hide, hits, isPathRule, keyOf, leaves, matcher, ruleKind, show, typedRule, type TreeRow } from "./changesTree";
import { Dialog } from "./Dialog";
import { ChevronIcon, CloseIcon, FileIcon, FolderIcon } from "./icons";
import { statusOf } from "./changeStatus";
import { VirtualRows } from "./VirtualRows";

type Props = {
  name: string;
  /** 모든 변경(숨긴 것 포함). */
  changed: ChangedFile[];
  /** 바뀌지 않은 것까지 모든 파일. 아직 읽는 중이면 undefined. */
  files?: string[];
  truncated?: boolean;
  rules: string[];
  onSave: (rules: string[]) => Promise<void>;
  onClose: () => void;
};

/** 숨길 폴더·파일·확장자를 고른다. 적용을 누르기 전까지는 아무것도 바뀌지 않는다. */
export function HideDialog({ name, changed, files, truncated, rules: saved, onSave, onClose }: Props) {
  const [rules, setRules] = useState(saved);
  const [query, setQuery] = useState("");
  const [shut, setShut] = useState<Set<string>>(new Set());
  const [opened, setOpened] = useState<Set<string>>(new Set());
  const [text, setText] = useState("");
  const [error, setError] = useState("");
  const [note, setNote] = useState("");

  const items = useMemo(() => changed.filter((f) => !(f.isDir && f.propOnly)), [changed]);
  const full = useMemo(() => buildTree(name, items, files), [name, items, files]);
  const q = query.trim().toLowerCase();
  const tree = useMemo(
    () => (q ? buildTree(name, items.filter((f) => keyOf(f).toLowerCase().includes(q)), files?.filter((f) => f.toLowerCase().includes(q))) : full),
    [q, name, items, files, full],
  );
  // 처음에는 맨 위 폴더만 보인다. 이미 숨긴 곳은 어디인지 보이게 펴 둔다.
  const isOpen = (path: string) =>
    path === "" || !!q || opened.has(path) || (!shut.has(path) && saved.some((r) => r.length > path.length && covered([path], r)));
  const rows = flatten(tree, (f) => isOpen(f.path), false).slice(1);
  const hidden = useMemo(() => {
    const match = matcher(rules);
    return changed.filter((f) => match(keyOf(f))).length;
  }, [changed, rules]);
  const byPath = useMemo(() => matcher(rules.filter(isPathRule)), [rules]);
  const typedRules = useMemo(() => rules.filter((r) => !isPathRule(r)), [rules]);

  const toggleOpen = (path: string) => {
    const [from, to] = isOpen(path) ? [setOpened, setShut] : [setShut, setOpened];
    from((s) => new Set([...s].filter((x) => x !== path)));
    to((s) => new Set(s).add(path));
  };
  const check = (key: string, on: boolean) => {
    if (on) {
      setRules(hide(rules, key));
      return setNote("");
    }
    const next = show(rules, key, full);
    // 모르는 파일은 나눈 규칙에 들어가지 않아 다시 보이게 된다.
    if (next.split && (!files || truncated)) return setNote(`파일 목록을 다 읽지 못해 ${next.split}에서 일부만 풀 수 없어요. 규칙을 지우고 다시 골라 주세요.`);
    setRules(next.rules);
    setNote(next.split ? `${next.split} 규칙을 나눴어요. 이 폴더에 새로 생기는 파일은 숨기지 않아요.` : "");
  };
  /** 입력칸의 글을 더한 규칙. 더할 수 없으면 이유를 돌려준다. */
  const withTyped = (): string[] | string => {
    const rule = typedRule(text, full);
    if (!rule) return "폴더는 /upload/, 확장자는 *.log, 파일은 src/a.txt처럼 프로젝트 안의 경로로 적어 주세요.";
    if (rules.some((r) => r.toLowerCase() === rule.toLowerCase()) || (isPathRule(rule) && byPath(rule))) return "이미 숨긴 항목이에요.";
    return isPathRule(rule) ? hide(rules, rule) : [...rules, rule];
  };
  const add = () => {
    const next = withTyped();
    if (typeof next === "string") return setError(next);
    setRules(next);
    setText("");
    setError("");
    setNote("");
  };
  /** 적어 두고 추가를 누르지 않은 글도 빠뜨리지 않는다. */
  const save = () => {
    const next = text.trim() ? withTyped() : rules;
    if (typeof next === "string") throw new Error(next);
    return onSave(next);
  };

  const line = (row: TreeRow) => {
    const key = row.folder ? row.folder.path : row.leaf.path;
    // 안에 걸린 규칙이 있는 폴더만 속을 들여다본다(파일이 수만 개일 때 느려지지 않게).
    const inner = !!row.folder && rules.some((r) => isPathRule(r) && hits(key, r));
    // 찾는 중에도 걸러지지 않은 전체 폴더로 따진다.
    const checked = byPath(key) || (inner && leaves(find(full, key)!).every((f) => byPath(f.path)));
    const typed = checked ? undefined : typedRules.find((r) => hits(r, key));
    const file = row.leaf?.file;
    const status = file && statusOf(file);
    return (
      <div key={key} className={`tree-row${checked || typed ? " off" : ""}`} style={{ paddingLeft: (row.depth - 1) * 16 }}>
        {row.folder ? (
          <button type="button" className="tree-twist" aria-expanded={row.open} aria-label={`${row.name} ${row.open ? "접기" : "펼치기"}`} onClick={() => toggleOpen(key)}>
            <ChevronIcon />
          </button>
        ) : (
          <span className="tree-twist" />
        )}
        <label title={key}>
          <input
            type="checkbox"
            aria-label={`${key} 숨기기`}
            checked={checked}
            ref={(el) => { if (el) el.indeterminate = !checked && inner; }}
            onChange={(e) => check(key, e.target.checked)}
          />
          {row.folder || file?.isDir ? <FolderIcon /> : <FileIcon />}
          <span>{row.name}</span>
        </label>
        {typed ? <span className="tree-by mono">{typed}</span> : status && <span className={`tree-status ${status.tone}`}>{status.word}</span>}
      </div>
    );
  };

  return (
    <Dialog title="숨길 파일 설정" submit="적용" wide subject={rules} onSubmit={async () => save()} onClose={onClose}>
      <div className="hide-grid">
        <section aria-label="프로젝트에서 고르기">
          <h3>프로젝트에서 고르기</h3>
          <p className="muted">폴더를 고르면 하위 폴더와 앞으로 생기는 파일까지 숨겨요.</p>
          <input className="input" type="search" data-autofocus aria-label="숨길 파일이나 폴더 찾기" placeholder="파일이나 폴더 찾기" value={query}
            onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") e.preventDefault(); }} />
          {rows.length > 0 ? (
            <VirtualRows rows={rows} label="숨길 폴더와 파일" className="hide-tree" render={line} />
          ) : (
            <p className="muted hide-tree">{files ? "찾는 파일이 없어요." : "파일 목록을 읽는 중…"}</p>
          )}
          {truncated && <p className="changes-note">파일이 너무 많아 일부만 보여요. 안 보이는 폴더는 직접 적어 주세요.</p>}
        </section>
        <section aria-label="직접 입력">
          <h3>직접 입력</h3>
          <p className="muted">폴더는 /upload/, 확장자는 *.log처럼 적어요.</p>
          <div className="hide-add">
            <input className="input" aria-label="숨길 폴더나 확장자" placeholder="/upload/ 또는 *.log" value={text}
              onChange={(e) => { setText(e.target.value); setError(""); }}
              onKeyDown={(e) => {
                if (e.key !== "Enter" || e.nativeEvent.isComposing) return;
                e.preventDefault(); // 창의 적용까지 눌리지 않게 한다
                add();
              }} />
            <button type="button" className="btn" onClick={add}>추가</button>
          </div>
          {error && <p role="alert" className="hide-error">{error}</p>}
          <h3>숨김 규칙 {rules.length}개</h3>
          <ul className="hide-rules">
            {rules.map((r) => (
              <li key={r}>
                <span><span className="mono">{r}</span><small className="muted">{ruleKind(r)} · 변경 {changed.filter((f) => hits(r, keyOf(f))).length}개</small></span>
                <button type="button" className="btn ghost icon-btn" aria-label={`${r} 규칙 지우기`} title="규칙 지우기" onClick={() => { setRules(rules.filter((x) => x !== r)); setNote(""); }}><CloseIcon /></button>
              </li>
            ))}
            {rules.length === 0 && <li className="muted">아직 숨긴 것이 없어요.</li>}
          </ul>
        </section>
      </div>
      <p role="status" className="muted hide-note">{note || `변경 ${hidden}개를 숨기고 커밋에서 빼요.`}</p>
    </Dialog>
  );
}
