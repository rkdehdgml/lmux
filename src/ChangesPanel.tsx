import { type KeyboardEvent, type MouseEvent, useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { api, type ChangedFile, type ChangeSummary, type FileDiff, type GitWorktreeInfo, type Project, type SessionRecord, type VcsToolInfo } from "./api";
import { statusOf } from "./changeStatus";
import { buildTree, changesIn, flatten, type Folder, hide, hits, keyOf, matcher, targets, type TreeRow } from "./changesTree";
import { DiffView } from "./DiffView";
import { HideDialog } from "./HideDialog";
import { ChevronIcon, CloseIcon, CollapseAllIcon, ExpandAllIcon, FileIcon, FilterIcon, FolderIcon } from "./icons";
import { isSource } from "./sideBySide";
import { ToolGuide } from "./ToolGuide";
import { VirtualRows } from "./VirtualRows";
import "./changes.css";

type Props = {
  project: Project;
  sessions: SessionRecord[];
  /** 다른 화면으로 옮긴 동안 숨긴다. 쓰던 메시지·고른 파일·작업 폴더·진행 중인 커밋을 잃지 않게 지우지 않는다. */
  hidden?: boolean;
  onClose: () => void;
  /** 숨어 있는 동안 끝난 커밋·되돌리기의 결과를 알린다. */
  onNotice?: (text: string) => void;
  /** 숨김 규칙을 저장한다. 저장된 값은 `project.hiddenPaths`로 돌아온다. */
  onHide?: (rules: string[]) => Promise<void>;
};

type SessionFilter = "all" | string;

/** 폴더를 펴고 접은 상태. `flip`은 기본값과 반대로 둔 폴더다. */
type Folds = { base: "auto" | "open" | "shut"; flip: Set<string> };
type Menu = { x: number; y: number; items: { text: string; rule: string; show: string }[] };
const NO_RULES: string[] = [];

function KindBadge({ kind }: { kind: "svn" | "git" | "folder" }) {
  return kind === "folder" ? null : <span className={`changes-kind ${kind}`}>{kind === "svn" ? "SVN" : "Git"}</span>;
}

function SessionBadge({ sessionIds, sessions }: { sessionIds: string[]; sessions: SessionRecord[] }) {
  if (sessionIds.length === 0) return null;
  if (sessionIds.length === 1) {
    const name = sessions.find(s => s.id === sessionIds[0])?.name ?? sessionIds[0];
    const short = name.length > 6 ? name.slice(0, 6) + "…" : name;
    return (
      <span style={{ background: "var(--selected)", color: "var(--working)", fontSize: "10.5px", borderRadius: 5, padding: "1px 6px", lineHeight: "16px", fontFamily: "inherit" }}>
        {short}
      </span>
    );
  }
  return (
    <span style={{ background: "var(--warn-bg)", color: "var(--warn-text)", fontSize: "10.5px", borderRadius: 5, padding: "1px 6px", lineHeight: "16px", fontFamily: "inherit" }}>
      {sessionIds.length}개 세션
    </span>
  );
}

/** 변경 사항 페이지. 가운데 화면을 덮고, 왼쪽에서 고른 파일을 오른쪽에서 기존과 비교한다. */
export default function ChangesPanel({ project: base, sessions, hidden = false, onClose, onNotice, onHide }: Props) {
  // worktree 세션이 있으면 그 세션의 작업 폴더로 바꿔 볼 수 있다.
  const [root, setRoot] = useState(base.path);
  // 앱 상태가 바뀔 때마다 base는 새 객체로 온다. 값이 같으면 다시 읽지 않는다(숨은 페이지까지 모두 읽게 된다).
  const { id, name, kind } = base;
  const project = useMemo(() => ({ id, name, kind, path: root }), [id, name, kind, root]);
  const [summary, setSummary] = useState<ChangeSummary | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  /** `git`·`svn` 명령이 없으면 그 설치 방법. 다시 읽는 동안에도 안내를 그대로 둔다. */
  const [missing, setMissing] = useState<VcsToolInfo>();
  const tool = project.kind === "git" ? "git" : "svn";
  const [selectedFile, setSelectedFile] = useState<string | null>(null);
  const [diff, setDiff] = useState<FileDiff>();
  const [diffError, setDiffError] = useState<string | null>(null);
  const [diffLoading, setDiffLoading] = useState(false);
  const [checkedFiles, setCheckedFiles] = useState<Set<string>>(new Set());
  const uid = useId(); // 숨겨 둔 다른 프로젝트의 페이지와 겹치지 않게 한다
  const [commitMsg, setCommitMsg] = useState("");
  const pageRef = useRef<HTMLDivElement>(null);
  const [picked, setFilter] = useState<SessionFilter>("all");
  const [worktrees, setWorktrees] = useState<GitWorktreeInfo[]>([]);
  const [toast, setToast] = useState<{ text: string; undo?: () => void } | null>(null);
  const rules = base.hiddenPaths ?? NO_RULES;
  const [query, setQuery] = useState("");
  const [folds, setFolds] = useState<Folds>({ base: "auto", flip: new Set() });
  const [onlyChanged, setOnlyChanged] = useState(true);
  const [hiding, setHiding] = useState(false);
  const [menu, setMenu] = useState<Menu>();
  const [listing, setListing] = useState<{ files: string[]; truncated: boolean }>();
  const toastRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  // 폴더를 바꾸면 이전 폴더 조회의 늦은 응답이 새 폴더 화면을 덮지 않도록 요청마다 번호를 매긴다.
  const loadSeq = useRef(0);
  // 지금 보고 있는 폴더. 오래 걸리는 작업(커밋·되돌리기·diff)이 끝났을 때 폴더가 바뀌었는지 본다.
  const rootRef = useRef(root);
  rootRef.current = root;
  // diff는 폴더를 왕복하거나 파일을 연달아 눌러도 가장 마지막 요청의 응답만 보여 준다.
  const diffSeq = useRef(0);

  // 확인창이 비동기라 단추를 연달아 누를 수 있다. 잠금은 ref로 하고 busy는 화면 표시용이다.
  const busyRef = useRef(false);
  const [busy, setBusy] = useState(false);
  const aliveRef = useRef(true);
  useEffect(() => {
    aliveRef.current = true;
    return () => { aliveRef.current = false; };
  }, []);

  const noticeRef = useRef(onNotice);
  noticeRef.current = onNotice;
  const hiddenRef = useRef(hidden);
  hiddenRef.current = hidden;
  const showToast = useCallback((msg: string, undo?: () => void) => {
    if (!aliveRef.current || hiddenRef.current) return noticeRef.current?.(`${base.name}: ${msg}`);
    setToast({ text: msg, undo });
    if (toastRef.current) clearTimeout(toastRef.current);
    toastRef.current = setTimeout(() => setToast(null), undo ? 8000 : 3000);
  }, [base.name]);

  /** 보던 파일을 닫는다. 읽는 중이던 비교의 늦은 응답도 버린다. */
  const clearDiff = useCallback(() => {
    diffSeq.current += 1;
    setSelectedFile(null);
    setDiff(undefined);
    setDiffError(null);
    setDiffLoading(false);
  }, []);

  const known = useRef(new Set<string>());
  const load = useCallback(async () => {
    const seq = ++loadSeq.current;
    const stale = () => seq !== loadSeq.current;
    setLoading(true);
    setError(null);
    try {
      const s = await api.getChanges(project.path);
      if (stale()) return;
      setSummary(s);
      setMissing(undefined);
      // 새로 나온 파일은 고르고, 사용자가 뺀 파일은 다시 읽어도 뺀 채로 둔다.
      const seen = known.current;
      known.current = new Set(s.files.map(f => f.relPath));
      setCheckedFiles(prev => new Set([...known.current].filter(p => prev.has(p) || !seen.has(p))));
      if (project.kind === "git") {
        const wt = await api.gitWorktreeList(project.path);
        if (stale()) return;
        setWorktrees(wt);
      }
    } catch (e) {
      const info = await api.vcsTool(tool).catch(() => undefined);
      if (!stale()) {
        setMissing(info?.installed === false ? info : undefined);
        // 옛 목록으로 커밋하지 않게 한다.
        setSummary(null);
        setError(String(e));
      }
    } finally {
      if (!stale()) setLoading(false);
    }
  }, [project, tool]);

  useEffect(() => { load(); }, [load]);

  /** 작업 폴더를 바꾼다. 이전 폴더의 목록·선택·diff를 비워, 새 목록이 오기 전에 잘못 커밋하지 않게 한다. */
  const changeRoot = useCallback((to: string) => {
    setSummary(null);
    known.current = new Set();
    setCheckedFiles(new Set());
    setListing(undefined);
    clearDiff();
    setRoot(to);
  }, [clearDiff]);
  // 보던 worktree의 세션이 지워지면 프로젝트 폴더로 돌아간다.
  const rootGone = root !== base.path && !sessions.some((x) => x.worktreePath === root);
  useEffect(() => {
    if (rootGone) changeRoot(base.path);
  }, [rootGone, changeRoot, base.path]);
  useEffect(() => () => { if (toastRef.current) clearTimeout(toastRef.current); }, []);

  const selectFile = useCallback(async (relPath: string, again = false) => {
    const seq = ++diffSeq.current;
    const current = () => seq === diffSeq.current && rootRef.current === project.path;
    setSelectedFile(relPath);
    setDiffError(null);
    // 보던 파일을 다시 읽을 때는 새 내용이 올 때까지 그대로 두어 보던 줄을 잃지 않게 한다.
    if (!again) setDiff(undefined);
    const entry = summary?.files.find((f) => f.relPath === relPath);
    // 문서·바뀌지 않은 파일·속성만 바뀐 것은 읽지 않고 안내만 보인다. 보던 파일은 목록이 새로 오는 중이라 그대로 읽는다.
    if (!isSource(relPath) || (!again && (!entry || entry.propOnly))) return setDiffLoading(false);
    setDiffLoading(!again);
    try {
      const d = await api.getDiff(project.path, relPath, project.kind === "git");
      if (current()) setDiff(d);
    } catch (e) {
      if (current()) { setDiff(undefined); setDiffError(String(e)); }
    } finally {
      if (current()) setDiffLoading(false);
    }
  }, [project, summary]);

  /** 목록과 보던 비교를 다시 읽는다. */
  const reload = useCallback(() => {
    void load();
    if (selectedFile) void selectFile(selectedFile, true);
  }, [load, selectFile, selectedFile]);
  // 다시 보일 때마다 그사이 바뀐 것을 읽는다(커밋하는 중이면 끝난 뒤에 스스로 읽는다). 처음은 위에서 읽는다.
  const reloadRef = useRef(reload);
  reloadRef.current = reload;
  const shownBefore = useRef(false);
  useEffect(() => {
    if (hidden) return;
    pageRef.current?.focus();
    if (shownBefore.current && !busyRef.current) reloadRef.current();
    shownBefore.current = true;
  }, [hidden]);

  const checkAll = (files: ChangedFile[], on: boolean) => {
    setCheckedFiles(prev => {
      const next = new Set(prev);
      for (const f of files) if (on) next.add(f.relPath); else next.delete(f.relPath);
      return next;
    });
  };

  // 바뀌지 않은 파일의 이름은 보여 달라고 할 때만 읽는다. 목록을 다시 읽으면(summary) 함께 새로 읽는다.
  const needList = !hidden && (hiding || !onlyChanged);
  useEffect(() => {
    if (!needList || !summary) return;
    let live = true;
    api.listProjectFiles(project.path, project.kind === "git").then(
      (l) => { if (live) setListing(l); },
      (e) => {
        if (!live) return;
        setListing((now) => now ?? { files: [], truncated: true });
        showToast(String(e));
      },
    );
    return () => { live = false; };
  }, [needList, summary, project, showToast]);

  // 고른 세션의 파일이 모두 사라지면 그 단추도 없어지므로 전체로 돌아간다.
  const filter: SessionFilter = summary?.files.some(f => f.sessionIds.includes(picked)) ? picked : "all";
  const isHidden = useMemo(() => matcher(rules), [rules]);
  const shownFiles = useMemo(() => summary?.files.filter(f => !isHidden(keyOf(f))) ?? [], [summary, isHidden]);
  const hiddenCount = (summary?.files.length ?? 0) - shownFiles.length;
  const visibleFiles = useMemo(
    () => shownFiles.filter(f => filter === "all" || f.sessionIds.includes(filter)),
    [shownFiles, filter],
  );
  // 숨겼거나 세션으로 걸러 보이지 않는 파일은 체크돼 있어도 커밋·되돌리기에 넣지 않는다.
  const target = useMemo(() => targets(summary?.files ?? [], visibleFiles, checkedFiles), [summary, visibleFiles, checkedFiles]);
  const checkedCount = target.count;

  const q = query.trim().toLowerCase();
  const tree = useMemo(() => {
    const has = (path: string) => !q || path.toLowerCase().includes(q);
    const others = onlyChanged || filter !== "all" ? [] : listing?.files.filter((p) => has(p) && !isHidden(p)) ?? [];
    return buildTree(project.name, visibleFiles.filter((f) => has(keyOf(f))), others);
  }, [project.name, visibleFiles, listing, onlyChanged, filter, q, isHidden]);
  const rows = useMemo(() => {
    const changed = new Map<Folder, boolean>();
    const hasChange = (f: Folder): boolean => {
      let v = changed.get(f);
      if (v === undefined) changed.set(f, (v = f.files.some((x) => x.file) || [...f.dirs.values()].some(hasChange)));
      return v;
    };
    // 처음에는 바뀐 파일이 있는 폴더만 펴 둔다.
    const byDefault = (f: Folder) => f.path === "" || folds.base === "open" || (folds.base === "auto" && hasChange(f));
    return flatten(tree, (f) => !!q || byDefault(f) !== folds.flip.has(f.path), true);
  }, [tree, folds, q]);

  const applyRules = useCallback(async (next: string[], text: string) => {
    if (!onHide) return;
    const before = rules;
    await onHide(next);
    showToast(text, () => { setToast(null); onHide(before).catch((e) => showToast(String(e))); });
  }, [onHide, rules, showToast]);
  const hideNow = (rule: string) => {
    setMenu(undefined);
    const n = shownFiles.filter((f) => hits(rule, keyOf(f))).length;
    const next = rule.startsWith("*") ? [...rules, rule] : hide(rules, rule);
    applyRules(next, `${rule} 숨김 · ${n}개`).catch((e) => showToast(String(e)));
  };
  const openMenu = (e: MouseEvent, row: TreeRow) => {
    if (!onHide) return;
    const key = row.folder ? row.folder.path : row.leaf.path;
    if (!key || key === "./") return; // 프로젝트 전체는 숨기지 않는다
    e.preventDefault();
    const parts = key.split("/").filter(Boolean);
    const isDir = key.endsWith("/");
    const items: Menu["items"] = [];
    if (!isDir) items.push({ text: "이 파일 숨기기", rule: key, show: "" });
    const dir = isDir ? key : key.slice(0, key.lastIndexOf("/") + 1);
    if (dir) items.push({ text: "이 폴더 숨기기", rule: dir, show: `${dir.split("/").slice(-2)[0]}/` });
    const name = parts[parts.length - 1];
    const dot = name.lastIndexOf(".");
    if (!isDir && dot > 0 && dot < name.length - 1) items.push({ text: "이 확장자 숨기기", rule: `*${name.slice(dot)}`, show: `*${name.slice(dot)}` });
    const box = pageRef.current!.getBoundingClientRect();
    const [x, y] = [e.clientX - box.left, e.clientY - box.top];
    setMenu({ x: Math.max(8, Math.min(x, box.width - 288)), y: Math.max(8, Math.min(y, box.height - 48 - items.length * 34)), items });
  };
  const menuRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!menu) return;
    menuRef.current?.querySelector("button")?.focus();
    const close = (e: Event) => { if (!menuRef.current?.contains(e.target as Node)) setMenu(undefined); };
    document.addEventListener("pointerdown", close, true);
    document.addEventListener("wheel", close, true);
    return () => {
      document.removeEventListener("pointerdown", close, true);
      document.removeEventListener("wheel", close, true);
    };
  }, [menu]);
  const onMenuKey = (e: KeyboardEvent) => {
    const buttons = [...menuRef.current!.querySelectorAll("button")];
    const at = buttons.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "Escape" || e.key === "Tab") { setMenu(undefined); pageRef.current?.focus(); }
    else if (e.key === "ArrowDown") buttons[(at + 1) % buttons.length].focus();
    else if (e.key === "ArrowUp") buttons[(at + buttons.length - 1) % buttons.length].focus();
    else return;
    e.preventDefault();
    e.stopPropagation(); // Esc가 화면까지 닫지 않게 한다
  };

  const handleCommit = useCallback(async () => {
    if (busyRef.current || loading || !summary) return;
    if (!commitMsg.trim()) { showToast("커밋 메시지를 입력해 주세요."); return; }
    const files = target.commit;
    if (files.length === 0) { showToast("커밋할 파일을 선택해 주세요."); return; }
    busyRef.current = true;
    setBusy(true);
    try {
      // Tauri dialog 플러그인의 confirm은 Promise를 돌려준다.
      const ok = await window.confirm(`${target.count}개 파일을 커밋할까요?`);
      if (ok !== true || !aliveRef.current || rootRef.current !== project.path) return;
      if (project.kind === "svn") {
        await api.svnCommit(project.path, files, commitMsg);
      } else {
        await api.gitCommit(project.path, files, commitMsg);
      }
      if (rootRef.current !== project.path) {
        showToast("다른 폴더로 바꾼 사이 이전 폴더의 커밋이 끝났어요.");
        return;
      }
      showToast("커밋 완료!");
      setCommitMsg("");
      clearDiff(); // 방금 커밋한 내용이 아직 바뀐 것처럼 남지 않게 한다
      load();
    } catch (e) {
      showToast(String(e));
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }, [project, target, commitMsg, loading, summary, load, showToast, clearDiff]);

  const handleRevert = useCallback(async () => {
    if (busyRef.current || project.kind !== "svn") return;
    const { revertFiles, revertFolders } = target;
    if (revertFiles.length + revertFolders.length === 0) { showToast("되돌릴 파일을 선택해 주세요."); return; }
    busyRef.current = true;
    setBusy(true);
    try {
      const ok = await window.confirm(`${target.count}개 파일을 되돌릴까요?`);
      if (ok !== true || !aliveRef.current || rootRef.current !== project.path) return;
      await api.svnRevert(project.path, revertFiles, revertFolders);
      if (rootRef.current !== project.path) {
        showToast("다른 폴더로 바꾼 사이 이전 폴더의 되돌리기가 끝났어요.");
        return;
      }
      showToast("되돌리기 완료!");
      clearDiff();
      load();
    } catch (e) {
      showToast(String(e));
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }, [project, target, load, showToast, clearDiff]);

  const handleUpdate = useCallback(async () => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    try {
      const r = await api.svnUpdate(project.path);
      if (rootRef.current !== project.path) {
        showToast("다른 폴더로 바꾼 사이 이전 폴더의 업데이트가 끝났어요.");
        return;
      }
      showToast(r || "svn update 완료!");
      reloadRef.current();
    } catch (e) {
      showToast(String(e));
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }, [project, showToast]);

  const uniqueSessions = Array.from(
    new Set(summary?.files.flatMap(f => f.sessionIds) ?? [])
  ).map(id => sessions.find(s => s.id === id)).filter(Boolean) as SessionRecord[];

  const selectedEntry = summary?.files.find(f => f.relPath === selectedFile);
  const line = (row: TreeRow) => {
    if (row.folder) {
      const at = row.folder;
      const inside = changesIn(at);
      const on = inside.filter((f) => checkedFiles.has(f.relPath)).length;
      const status = at.own && inside.length === 1 ? statusOf(at.own) : undefined;
      return (
        <div key={at.path || "/"} className="tree-row" style={{ paddingLeft: row.depth * 14 }} onContextMenu={(e) => openMenu(e, row)}>
          {inside.length > 0 ? (
            <input type="checkbox" aria-label={`${at.path || project.name} 안의 변경 모두 커밋에 포함`} checked={on === inside.length}
              ref={(el) => { if (el) el.indeterminate = on > 0 && on < inside.length; }} onChange={(e) => checkAll(inside, e.target.checked)} />
          ) : <span className="tree-box" />}
          <button type="button" className="tree-open" aria-expanded={row.open} title={at.path || project.name}
            onClick={() => setFolds((s) => {
              const flip = new Set(s.flip);
              if (!flip.delete(at.path)) flip.add(at.path);
              return { ...s, flip };
            })}>
            <span className="tree-twist"><ChevronIcon /></span><FolderIcon /><span>{row.name}</span>
          </button>
          {status ? <span className={`tree-status ${status.tone}`}>{status.word}</span> : inside.length > 0 && <span className="tree-count">{inside.length}</span>}
          {at.path && onHide && <button type="button" className="tree-hide" aria-label={`${at.path} 숨기기`} onClick={() => hideNow(at.path)}>숨기기</button>}
        </div>
      );
    }
    const { leaf } = row;
    const file = leaf.file;
    const status = file && statusOf(file);
    const path = file?.relPath ?? leaf.path;
    return (
      <div key={`${leaf.path}|${leaf.name}`} className={`tree-row${selectedFile === path ? " on" : ""}${file?.isConflict ? " clash" : ""}`} style={{ paddingLeft: row.depth * 14 }} onContextMenu={(e) => openMenu(e, row)}>
        {/* 이름과 체크를 label로 묶지 않는다: 내용을 보려고 이름을 누를 때 커밋 선택까지 바뀐다. */}
        {file ? (
          <input type="checkbox" checked={checkedFiles.has(path)} aria-label={`${path} 커밋에 포함`} onChange={(e) => checkAll([file], e.target.checked)} />
        ) : <span className="tree-box" />}
        <button type="button" className={`tree-open${file ? "" : " same"}`} aria-pressed={selectedFile === path} title={leaf.path} onClick={() => selectFile(path)}>
          <span className="tree-twist" />{file?.isDir ? <FolderIcon /> : <FileIcon />}<span>{leaf.name}</span>
        </button>
        {file && <SessionBadge sessionIds={file.sessionIds} sessions={sessions} />}
        {status && <span className={`tree-status ${status.tone}`}>{status.word}</span>}
      </div>
    );
  };

  const beforeLabel = project.kind === "svn" ? "기존 · 받아 온 원본(BASE)" : "기존 · 마지막 커밋";
  return (
    <div
      className="changes-page"
      hidden={hidden}
      ref={pageRef}
      tabIndex={-1}
      role="region"
      aria-labelledby={`${uid}-title`}
      onKeyDown={(e) => {
        // 글을 쓰는 중이거나 한글을 조합하는 중의 Esc로 화면이 바뀌지 않게 한다.
        if (e.key !== "Escape" || e.nativeEvent.isComposing || (e.target as HTMLElement).matches("textarea, select, dialog, dialog *")) return;
        e.preventDefault();
        onClose();
      }}
    >
      <div className="changes-head">
        <h2 id={`${uid}-title`}>변경 사항 · {project.name}</h2>
        <KindBadge kind={project.kind} />
        {!loading && summary && project.kind !== "folder" && (
          <span className="muted">
            {summary.branch && `브랜치 ${summary.branch} · `}변경 {shownFiles.length}개{hiddenCount > 0 && ` · 숨김 ${hiddenCount}개`}
          </span>
        )}
        {sessions.some((x) => x.worktreePath) && (
          <label className="muted">
            작업 폴더{" "}
            <select
              className="input"
              aria-label="작업 폴더"
              value={root}
              onChange={(e) => changeRoot(e.target.value)}
            >
              <option value={base.path}>프로젝트 폴더</option>
              {sessions
                .filter((x) => x.worktreePath)
                .map((x) => (
                  <option key={x.id} value={x.worktreePath ?? ""}>
                    {x.name} (worktree)
                  </option>
                ))}
            </select>
          </label>
        )}
        <span className="spacer" />
        {uniqueSessions.length > 0 && (
          <div role="group" aria-label="세션별 보기" className="changes-filter">
            <button className="btn" aria-pressed={filter === "all"} onClick={() => setFilter("all")}>전체</button>
            {uniqueSessions.map(s => (
              <button key={s.id} className="btn" aria-pressed={filter === s.id} onClick={() => setFilter(s.id)}>{s.name}</button>
            ))}
          </div>
        )}
        <button className="btn" disabled={busy || loading} onClick={reload}>새로 고침</button>
        <button className="btn ghost icon-btn" onClick={onClose} aria-label="닫기" title="닫고 돌아가기 (Esc)"><CloseIcon /></button>
      </div>

      {project.kind === "folder" ? (
        <p className="changes-empty">SVN이나 Git으로 관리하는 폴더가 아니라서 변경 사항을 볼 수 없어요.</p>
      ) : missing ? (
        <ToolGuide tool={tool} info={missing} onRetry={load} />
      ) : (
      <div className="changes-body">
        <div className="changes-left">
          <div className="changes-tools">
            <input className="input" type="search" aria-label="파일이나 폴더 찾기" placeholder="파일이나 폴더 찾기" value={query} onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => { if (e.key === "Escape" && query && !e.nativeEvent.isComposing) { e.preventDefault(); e.stopPropagation(); setQuery(""); } }} />
            <button type="button" className="btn ghost icon-btn" aria-label="전체 펼치기" title="전체 펼치기" onClick={() => setFolds({ base: "open", flip: new Set() })}><ExpandAllIcon /></button>
            <button type="button" className="btn ghost icon-btn" aria-label="전체 접기" title="전체 접기" onClick={() => setFolds({ base: "shut", flip: new Set() })}><CollapseAllIcon /></button>
            <button type="button" className="btn ghost icon-btn" aria-label="변경된 것만 보기" title={onlyChanged ? "변경된 것만 보는 중 · 누르면 전체 파일을 보여요" : "변경된 것만 보기"} aria-pressed={onlyChanged} onClick={() => setOnlyChanged((v) => !v)}><FilterIcon /></button>
          </div>
            {loading && !summary ? (
              <p role="status" className="changes-empty">불러오는 중…</p>
            ) : error ? (
              <p role="alert" className="changes-empty error">{error}</p>
            ) : rows.length === 1 ? (
              <p className="changes-empty">
                {q ? "찾는 파일이 없어요." : !onlyChanged && !listing ? "파일 목록을 읽는 중…" : hiddenCount > 0 ? "숨긴 파일 말고는 변경된 파일이 없어요." : "변경된 파일이 없어요."}
              </p>
            ) : (
              <VirtualRows rows={rows} label="바뀐 파일" className="changes-files" render={line} />
            )}
          {listing?.truncated && !onlyChanged && <p className="changes-note changes-cut">파일이 너무 많아 일부만 보여요.</p>}
          {onHide && (
            <button type="button" className="changes-hidden" aria-haspopup="dialog" disabled={!summary} onClick={() => setHiding(true)}>
              숨긴 파일 {hiddenCount}개 <span>커밋에서 빠져요</span> <b>설정</b>
            </button>
          )}
          <div className="changes-commit">
            <label htmlFor={`${uid}-msg`}>커밋 메시지</label>
            <textarea id={`${uid}-msg`} rows={3} value={commitMsg} readOnly={busy} onChange={e => setCommitMsg(e.target.value)} placeholder="체크한 파일만 커밋돼요" />
            <div className="row">
              {project.kind === "svn" && (
                <>
                  <button className="btn" disabled={busy} title="커밋하기 전에 서버의 변경을 먼저 받아요" onClick={handleUpdate}>업데이트</button>
                  <button className="btn" disabled={busy || loading || !summary} title="체크한 파일을 받아 온 원본으로 되돌려요" onClick={handleRevert}>되돌리기</button>
                </>
              )}
              <button className="btn primary" disabled={busy || loading || !summary} onClick={handleCommit}>
                {project.kind === "svn" ? `파일 ${checkedCount}개 SVN 커밋` : `파일 ${checkedCount}개 Git 커밋`}
              </button>
            </div>
            {project.kind === "git" && worktrees.length > 1 && (
              <details>
                <summary className="muted">Git 워크트리 {worktrees.length}개</summary>
                {worktrees.map(wt => (
                  <div key={wt.path} className="dim" title={wt.path}>
                    <span className="mono muted">{wt.branch}</span> {wt.path} {wt.isLocked && <span style={{ color: "var(--waiting)" }}>잠김</span>}
                  </div>
                ))}
              </details>
            )}
          </div>
        </div>

        <div className="changes-right">
          {selectedFile && <div className="changes-path">{selectedFile}</div>}
          {diffLoading ? (
            <p role="status" className="changes-empty">불러오는 중…</p>
          ) : diffError ? (
            <p role="alert" className="changes-empty error">{diffError}</p>
          ) : !selectedFile ? (
            <p className="changes-empty">왼쪽에서 파일을 누르면 기존 내용과 바뀐 내용을 나란히 보여 줘요.</p>
          ) : summary && !selectedEntry ? (
            <p className="changes-empty">바뀐 내용이 없는 파일이에요.</p>
          ) : selectedEntry?.propOnly ? (
            <p className="changes-empty">내용은 그대로이고 SVN 속성만 바뀌었어요. 무엇이 바뀌었는지는 TortoiseSVN의 속성 보기에서 볼 수 있어요.</p>
          ) : !isSource(selectedFile) || diff?.binary ? (
            <p className="changes-empty">문서·이미지 같은 파일은 내용을 비교하지 않아요. 소스 파일만 비교해요.</p>
          ) : (
            diff && <DiffView diff={diff} before={beforeLabel} after="바뀐 내용 · 지금 파일" />
          )}
        </div>
      </div>
      )}

      {menu && (
        <div ref={menuRef} role="menu" aria-label="숨기기" className="changes-menu" style={{ left: menu.x, top: menu.y }} onKeyDown={onMenuKey}>
          {menu.items.map((m) => (
            <button key={m.text} type="button" role="menuitem" onClick={() => hideNow(m.rule)}>{m.text}<span className="mono">{m.show}</span></button>
          ))}
        </div>
      )}
      {hiding && summary && (
        <HideDialog
          name={project.name}
          changed={summary.files}
          files={listing?.files}
          truncated={listing?.truncated}
          rules={rules}
          onClose={() => setHiding(false)}
          onSave={async (next) => {
            await applyRules(next, "숨김 설정을 적용했어요");
            setHiding(false);
          }}
        />
      )}
      {toast && (
        <div role="alert" className="changes-toast">
          {toast.text}
          {toast.undo && <button type="button" onClick={toast.undo}>되돌리기</button>}
        </div>
      )}
    </div>
  );
}
