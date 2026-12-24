import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { api, type ChangedFile, type ChangeSummary, type FileDiff, type GitWorktreeInfo, type Project, type SessionRecord } from "./api";
import { DiffView } from "./DiffView";
import { CloseIcon } from "./icons";
import { isSource } from "./sideBySide";
import "./changes.css";

type Props = {
  project: Project;
  sessions: SessionRecord[];
  /** 다른 화면으로 옮긴 동안 숨긴다. 쓰던 메시지·고른 파일·작업 폴더·진행 중인 커밋을 잃지 않게 지우지 않는다. */
  hidden?: boolean;
  onClose: () => void;
  /** 숨어 있는 동안 끝난 커밋·되돌리기의 결과를 알린다. */
  onNotice?: (text: string) => void;
};

type SessionFilter = "all" | string;

const STATUS_LABEL: Record<string, string> = {
  M: "M", A: "A", D: "D", "?": "?", C: "C", "!": "!",
};

const STATUS_COLOR: Record<string, string> = {
  M: "var(--waiting)", A: "var(--done)", D: "var(--error)", "?": "var(--working)", C: "var(--conflict, #FF6B6B)", "!": "var(--alert, #FF9800)",
};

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

function FileLine({
  file,
  sessions,
  selected,
  checked,
  onSelect,
  onCheck,
}: {
  file: ChangedFile;
  sessions: SessionRecord[];
  selected: boolean;
  checked: boolean;
  onSelect: () => void;
  onCheck: (v: boolean) => void;
}) {
  const bg = selected ? "var(--control)" : file.isConflict ? "color-mix(in srgb, var(--waiting) 18%, var(--surface))" : "transparent";
  return (
    // label로 감싸지 않는다: 내용을 보려고 이름을 누를 때 커밋 선택까지 바뀐다.
    <div className="changes-file-row" style={{ background: bg }}>
      <input
        type="checkbox"
        checked={checked}
        style={{ accentColor: "var(--accent)" }}
        onChange={e => onCheck(e.target.checked)}
        aria-label={`${file.relPath} 커밋에 포함`}
      />
      <button type="button" className="changes-file-open" aria-pressed={selected} title={file.relPath} onClick={onSelect}>
        <span className="mono" style={{ color: STATUS_COLOR[file.status] ?? "var(--muted)", fontSize: 11 }}>
          {STATUS_LABEL[file.status] ?? file.status}
        </span>
        <span className="changes-file-name">
          <span>{file.relPath.split(/[\\/]/).pop()}</span>
          <span className="dim changes-file-dir">{file.relPath.split(/[\\/]/).slice(0, -1).join("/")}</span>
        </span>
        <SessionBadge sessionIds={file.sessionIds} sessions={sessions} />
      </button>
    </div>
  );
}

/** 변경 사항 페이지. 가운데 화면을 덮고, 왼쪽에서 고른 파일을 오른쪽에서 기존과 비교한다. */
export default function ChangesPanel({ project: base, sessions, hidden = false, onClose, onNotice }: Props) {
  // worktree 세션이 있으면 그 세션의 작업 폴더로 바꿔 볼 수 있다.
  const [root, setRoot] = useState(base.path);
  // 앱 상태가 바뀔 때마다 base는 새 객체로 온다. 값이 같으면 다시 읽지 않는다(숨은 페이지까지 모두 읽게 된다).
  const { id, name, kind } = base;
  const project = useMemo(() => ({ id, name, kind, path: root }), [id, name, kind, root]);
  const [summary, setSummary] = useState<ChangeSummary | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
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
  const [toast, setToast] = useState<string | null>(null);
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
  const showToast = useCallback((msg: string) => {
    if (!aliveRef.current || hiddenRef.current) return noticeRef.current?.(`${base.name}: ${msg}`);
    setToast(msg);
    if (toastRef.current) clearTimeout(toastRef.current);
    toastRef.current = setTimeout(() => setToast(null), 3000);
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
      if (!stale()) {
        // 옛 목록으로 커밋하지 않게 한다.
        setSummary(null);
        setError(String(e));
      }
    } finally {
      if (!stale()) setLoading(false);
    }
  }, [project]);

  useEffect(() => { load(); }, [load]);

  /** 작업 폴더를 바꾼다. 이전 폴더의 목록·선택·diff를 비워, 새 목록이 오기 전에 잘못 커밋하지 않게 한다. */
  const changeRoot = useCallback((to: string) => {
    setSummary(null);
    known.current = new Set();
    setCheckedFiles(new Set());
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
    if (!isSource(relPath)) return setDiffLoading(false); // 문서는 읽지 않고 안내만 보인다
    setDiffLoading(!again);
    try {
      const d = await api.getDiff(project.path, relPath, project.kind === "git");
      if (current()) setDiff(d);
    } catch (e) {
      if (current()) { setDiff(undefined); setDiffError(String(e)); }
    } finally {
      if (current()) setDiffLoading(false);
    }
  }, [project]);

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

  const toggleCheck = useCallback((relPath: string, v: boolean) => {
    setCheckedFiles(prev => {
      const next = new Set(prev);
      if (v) next.add(relPath); else next.delete(relPath);
      return next;
    });
  }, []);

  // 고른 세션의 파일이 모두 사라지면 그 단추도 없어지므로 전체로 돌아간다.
  const filter: SessionFilter = summary?.files.some(f => f.sessionIds.includes(picked)) ? picked : "all";
  const visibleFiles = useMemo(
    () => summary?.files.filter(f => filter === "all" || f.sessionIds.includes(filter)) ?? [],
    [summary, filter],
  );
  // 걸러서 보이지 않는 파일은 체크돼 있어도 커밋·되돌리기에 넣지 않는다.
  const targetFiles = useMemo(
    () => visibleFiles.map(f => f.relPath).filter(p => checkedFiles.has(p)),
    [visibleFiles, checkedFiles],
  );
  const checkedCount = targetFiles.length;

  const handleCommit = useCallback(async () => {
    if (busyRef.current || loading || !summary) return;
    if (!commitMsg.trim()) { showToast("커밋 메시지를 입력해 주세요."); return; }
    const files = targetFiles;
    if (files.length === 0) { showToast("커밋할 파일을 선택해 주세요."); return; }
    busyRef.current = true;
    setBusy(true);
    try {
      // Tauri dialog 플러그인의 confirm은 Promise를 돌려준다.
      const ok = await window.confirm(`${files.length}개 파일을 커밋할까요?`);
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
  }, [project, targetFiles, commitMsg, loading, summary, load, showToast, clearDiff]);

  const handleRevert = useCallback(async () => {
    if (busyRef.current || project.kind !== "svn") return;
    const files = targetFiles;
    if (files.length === 0) { showToast("되돌릴 파일을 선택해 주세요."); return; }
    busyRef.current = true;
    setBusy(true);
    try {
      const ok = await window.confirm(`${files.length}개 파일을 되돌릴까요?`);
      if (ok !== true || !aliveRef.current || rootRef.current !== project.path) return;
      await api.svnRevert(project.path, files);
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
  }, [project, targetFiles, load, showToast, clearDiff]);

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

  const revisionLine = summary
    ? summary.kind === "svn"
      ? `작업 사본 ${summary.revision ?? ""}`
      : summary.branch
        ? `브랜치 ${summary.branch}`
        : ""
    : "";

  const uniqueSessions = Array.from(
    new Set(summary?.files.flatMap(f => f.sessionIds) ?? [])
  ).map(id => sessions.find(s => s.id === id)).filter(Boolean) as SessionRecord[];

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
        if (e.key !== "Escape" || e.nativeEvent.isComposing || (e.target as HTMLElement).matches("textarea, select")) return;
        e.preventDefault();
        onClose();
      }}
    >
      <div className="changes-head">
        <h2 id={`${uid}-title`}>변경 사항 · {project.name}</h2>
        <KindBadge kind={project.kind} />
        {!loading && summary && (
          <span className="muted">
            {revisionLine} · 파일 {summary.files.length}개{" "}
            {summary.addCount !== null && <span className="mono" style={{ color: "var(--done)" }}>+{summary.addCount}</span>}{" "}
            {summary.delCount !== null && <span className="mono" style={{ color: "var(--error)" }}>−{summary.delCount}</span>}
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

      <div className="changes-body">
        <div className="changes-left">
          <div className="changes-files">
            {loading && !summary ? (
              <p role="status" className="changes-empty">불러오는 중…</p>
            ) : error ? (
              <p role="alert" className="changes-empty error">{error}</p>
            ) : visibleFiles.length === 0 ? (
              <p className="changes-empty">변경된 파일이 없어요.</p>
            ) : (
              visibleFiles.map(f => (
                <FileLine
                  key={f.relPath}
                  file={f}
                  sessions={sessions}
                  selected={selectedFile === f.relPath}
                  checked={checkedFiles.has(f.relPath)}
                  onSelect={() => selectFile(f.relPath)}
                  onCheck={v => toggleCheck(f.relPath, v)}
                />
              ))
            )}
          </div>
          <div className="changes-commit">
            <label htmlFor={`${uid}-msg`}>커밋 메시지</label>
            <textarea id={`${uid}-msg`} rows={3} value={commitMsg} readOnly={busy} onChange={e => setCommitMsg(e.target.value)} placeholder="체크한 파일만 커밋돼요" />
            <div className="row">
              {project.kind === "svn" && (
                <>
                  <button className="btn" disabled={busy} title="커밋하기 전에 서버의 변경을 먼저 받아요" onClick={handleUpdate}>업데이트 (svn update)</button>
                  <button className="btn" disabled={busy || loading || !summary} onClick={handleRevert}>되돌리기 (svn revert)</button>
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
          ) : !isSource(selectedFile) || diff?.binary ? (
            <p className="changes-empty">문서·이미지 같은 파일은 내용을 비교하지 않아요. 소스 파일만 비교해요.</p>
          ) : (
            diff && <DiffView diff={diff} before={beforeLabel} after="바뀐 내용 · 지금 파일" />
          )}
        </div>
      </div>

      {toast && <div role="alert" className="changes-toast">{toast}</div>}
    </div>
  );
}
