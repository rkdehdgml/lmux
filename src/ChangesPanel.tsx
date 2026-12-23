import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, type ChangedFile, type ChangeSummary, type GitWorktreeInfo, type Project, type SessionRecord } from "./api";
import useEsc from "./useEsc";

type Props = {
  project: Project;
  sessions: SessionRecord[];
  onClose: () => void;
};

type SessionFilter = "all" | string;

const STATUS_LABEL: Record<string, string> = {
  M: "M", A: "A", D: "D", "?": "?", C: "C", "!": "!",
};

const STATUS_COLOR: Record<string, string> = {
  M: "var(--waiting)", A: "var(--done)", D: "var(--error)", "?": "var(--working)", C: "var(--conflict, #FF6B6B)", "!": "var(--alert, #FF9800)",
};

function KindBadge({ kind }: { kind: "svn" | "git" | "folder" }) {
  const color = `color-mix(in srgb, var(--${kind === "svn" ? "svn" : "git"}-text) 18%, transparent)`;
  const text = kind === "svn" ? "SVN" : "Git";
  const textColor = `var(--${kind === "svn" ? "svn" : "git"}-text)`;
  if (kind === "folder") return null;
  return (
    <span style={{ background: color, color: textColor, fontSize: "10.5px", fontWeight: 600, borderRadius: 5, padding: "1px 6px", lineHeight: "16px" }}>
      {text}
    </span>
  );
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
        <span className="changes-file-name">{file.relPath}</span>
        <SessionBadge sessionIds={file.sessionIds} sessions={sessions} />
      </button>
    </div>
  );
}

export default function ChangesPanel({ project: base, sessions, onClose }: Props) {
  // worktree 세션이 있으면 그 세션의 작업 폴더로 바꿔 볼 수 있다.
  const [root, setRoot] = useState(base.path);
  const project = useMemo(() => ({ ...base, path: root }), [base, root]);
  const [summary, setSummary] = useState<ChangeSummary | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [selectedFile, setSelectedFile] = useState<string | null>(null);
  const [diff, setDiff] = useState<string>("");
  const [diffError, setDiffError] = useState<string | null>(null);
  const [diffLoading, setDiffLoading] = useState(false);
  const [checkedFiles, setCheckedFiles] = useState<Set<string>>(new Set());
  const [commitMsg, setCommitMsg] = useState("");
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
  const closingRef = useRef(false);
  const aliveRef = useRef(true);
  useEffect(() => {
    aliveRef.current = true;
    return () => { aliveRef.current = false; };
  }, []);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    if (toastRef.current) clearTimeout(toastRef.current);
    toastRef.current = setTimeout(() => setToast(null), 3000);
  }, []);

  /** 보던 파일을 닫는다. 읽는 중이던 비교의 늦은 응답도 버린다. */
  const clearDiff = useCallback(() => {
    diffSeq.current += 1;
    setSelectedFile(null);
    setDiff("");
    setDiffError(null);
    setDiffLoading(false);
  }, []);

  const load = useCallback(async () => {
    const seq = ++loadSeq.current;
    const stale = () => seq !== loadSeq.current;
    setLoading(true);
    setError(null);
    try {
      const s = await api.getChanges(project.path);
      if (stale()) return;
      setSummary(s);
      setCheckedFiles(new Set(s.files.map(f => f.relPath)));
      if (project.kind === "git") {
        const wt = await api.gitWorktreeList(project.path);
        if (stale()) return;
        setWorktrees(wt);
      }
    } catch (e) {
      if (!stale()) setError(String(e));
    } finally {
      if (!stale()) setLoading(false);
    }
  }, [project]);

  useEffect(() => { load(); }, [load]);
  useEffect(() => () => { if (toastRef.current) clearTimeout(toastRef.current); }, []);

  const selectFile = useCallback(async (relPath: string) => {
    const seq = ++diffSeq.current;
    const current = () => seq === diffSeq.current && rootRef.current === project.path;
    setSelectedFile(relPath);
    setDiffLoading(true);
    setDiffError(null);
    try {
      const d = await api.getDiff(project.path, relPath, project.kind === "git");
      if (current()) setDiff(d);
    } catch (e) {
      if (current()) { setDiff(""); setDiffError(String(e)); }
    } finally {
      if (current()) setDiffLoading(false);
    }
  }, [project]);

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
    try {
      const r = await api.svnUpdate(project.path);
      if (rootRef.current !== project.path) {
        showToast("다른 폴더로 바꾼 사이 이전 폴더의 업데이트가 끝났어요.");
        return;
      }
      showToast(r || "svn update 완료!");
      load();
    } catch (e) {
      showToast(String(e));
    }
  }, [project, load, showToast]);

  // 작성한 커밋 메시지가 있으면 닫기 전에 확인한다.
  const close = async () => {
    if (closingRef.current) return;
    if (!commitMsg.trim()) return onClose();
    closingRef.current = true;
    try {
      if ((await window.confirm("작성한 커밋 메시지가 사라져요. 닫을까요?")) === true) onClose();
    } catch (e) {
      showToast(String(e));
    } finally {
      closingRef.current = false;
    }
  };
  useEsc(() => void close());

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

  return (
    <div className="changes-overlay" data-overlay role="dialog" aria-labelledby="mg-title">
      <div className="changes-panel">
        {/* Header */}
        <div style={{ display: "flex", alignItems: "center", gap: 12, padding: "20px 24px", flexWrap: "wrap" }}>
          <div style={{ flex: 1, minWidth: 240 }}>
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <h2 id="mg-title" style={{ margin: 0, fontSize: 18, fontWeight: 700 }}>
                변경 사항 · {project.name}
              </h2>
              <KindBadge kind={project.kind} />
            </div>
            {sessions.some((x) => x.worktreePath) && (
              <label className="muted" style={{ fontSize: "12.5px", display: "block", marginTop: 3 }}>
                작업 폴더{" "}
                <select
                  className="input"
                  aria-label="작업 폴더"
                  value={root}
                  onChange={(e) => {
                    // 이전 폴더의 목록·선택·diff를 비워, 새 목록이 오기 전에 잘못 커밋하지 않게 한다.
                    setSummary(null);
                    setCheckedFiles(new Set());
                    clearDiff();
                    setRoot(e.target.value);
                  }}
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
            {!loading && summary && (
              <div className="muted" style={{ fontSize: "12.5px", marginTop: 3 }}>
                {revisionLine} · 파일 {summary.files.length}개&nbsp;
                {summary.addCount !== null && <span className="mono" style={{ color: "var(--done)" }}>+{summary.addCount}</span>}&nbsp;
                {summary.delCount !== null && <span className="mono" style={{ color: "var(--error)" }}>−{summary.delCount}</span>}
              </div>
            )}
          </div>

          {/* Session filter tabs */}
          {uniqueSessions.length > 0 && (
            <div role="group" aria-label="세션별 보기" style={{ display: "flex", gap: 4, background: "var(--bg)", borderRadius: 9, padding: 3 }}>
              <button
                className="btn"
                style={{ padding: "6px 10px", background: filter === "all" ? "var(--control)" : "transparent", color: filter === "all" ? undefined : "var(--muted)" }}
                onClick={() => setFilter("all")}
              >
                전체
              </button>
              {uniqueSessions.map(s => (
                <button
                  key={s.id}
                  className="btn"
                  style={{ padding: "6px 10px", background: filter === s.id ? "var(--control)" : "transparent", color: filter === s.id ? undefined : "var(--muted)" }}
                  onClick={() => setFilter(s.id)}
                >
                  {s.name}
                </button>
              ))}
            </div>
          )}

          <button className="btn" style={{ background: "transparent", padding: 6 }} onClick={() => void close()} aria-label="닫기">
            <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">
              <path d="M6 6l12 12M18 6L6 18" />
            </svg>
          </button>
        </div>

        {/* Body */}
        <div style={{ display: "flex", flexWrap: "wrap", minHeight: 420, gap: 0, margin: "0 16px", background: "var(--bg)", borderRadius: 12, overflow: "hidden" }}>
          {/* Left: file list */}
          <div style={{ flex: "1 1 300px", maxWidth: 340, padding: "10px 8px", display: "flex", flexDirection: "column", gap: 2, background: "var(--surface-2)" }}>
            {loading ? (
              <div role="status" style={{ padding: "24px 10px", color: "var(--muted)", fontSize: 13, textAlign: "center" }}>
                불러오는 중…
              </div>
            ) : error ? (
              <div style={{ padding: "12px 10px", color: "var(--error)", fontSize: 13 }}>{error}</div>
            ) : visibleFiles.length === 0 ? (
              <div className="dim" style={{ padding: "12px 10px", fontSize: 13 }}>변경된 파일이 없어요.</div>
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
            <div className="dim" style={{ fontSize: "11.5px", padding: "10px 10px 0", lineHeight: "18px" }}>
              세션이 고친 파일을 자동으로 표시해요. 체크한 파일만 커밋돼요.
            </div>
          </div>

          {/* Right: diff viewer */}
          <div style={{ flex: "999 1 480px", minWidth: 0, overflow: "auto" }}>
            {selectedFile && (
              <div style={{ padding: "12px 18px", fontSize: 12, display: "flex", alignItems: "center", gap: 8, fontFamily: "var(--mono)", color: "var(--muted)" }}>
                {selectedFile}
              </div>
            )}
            {diffLoading ? (
              <div role="status" style={{ padding: "24px 18px", color: "var(--muted)", fontSize: 13 }}>불러오는 중…</div>
            ) : diffError ? (
              <div role="alert" style={{ padding: "24px 18px", color: "var(--error)", fontSize: 13, whiteSpace: "pre-wrap" }}>{diffError}</div>
            ) : diff ? (
              <pre className="changes-diff-code">{diff}</pre>
            ) : (
              <div className="dim" style={{ padding: "24px 18px", fontSize: 13 }}>{selectedFile ? "마지막 커밋과 비교해 달라진 내용이 없어요." : "파일을 클릭하면 diff가 표시돼요."}</div>
            )}
          </div>
        </div>

        {/* Footer */}
        <div style={{ display: "flex", flexDirection: "column", gap: 10, padding: "16px 24px 22px" }}>
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <label htmlFor="mg-msg" style={{ fontSize: 13, fontWeight: 500, color: "var(--text)", flex: 1 }}>커밋 메시지</label>
          </div>
          <textarea
            id="mg-msg"
            className="mono"
            rows={2}
            value={commitMsg}
            onChange={e => setCommitMsg(e.target.value)}
            placeholder="커밋 메시지를 입력하세요"
            style={{ fontSize: 13, background: "var(--bg)", border: "1px solid var(--control)", borderRadius: 9, color: "var(--text)", padding: "10px 12px", resize: "none", fontFamily: "var(--mono)" }}
          />
          <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
            {project.kind === "svn" && (
              <span className="dim" style={{ fontSize: 12, flex: 1 }}>
                커밋 전에 <span className="mono">svn update</span>로 서버 변경을 먼저 받아요
              </span>
            )}
            {project.kind === "svn" && (
              <>
                <button className="btn" onClick={handleUpdate}>업데이트 (svn update)</button>
                <button className="btn" disabled={busy} onClick={handleRevert}>되돌리기 (svn revert)</button>
              </>
            )}
            <button className="btn primary" disabled={busy || loading || !summary} onClick={handleCommit}>
              {project.kind === "svn" ? `파일 ${checkedCount}개 SVN 커밋` : `파일 ${checkedCount}개 Git 커밋`}
            </button>
          </div>

          {/* Git worktree section */}
          {project.kind === "git" && worktrees.length > 0 && (
            <div style={{ borderTop: "1px solid var(--control)", paddingTop: 10 }}>
              <div className="dim" style={{ fontSize: "11.5px", marginBottom: 6 }}>Git 워크트리</div>
              {worktrees.map(wt => (
                <div key={wt.path} style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12, padding: "4px 0" }}>
                  <span className="mono muted">{wt.branch}</span>
                  <span className="dim" style={{ flex: 1, fontSize: "11px" }}>{wt.path}</span>
                  {wt.isLocked && <span style={{ color: "var(--waiting)", fontSize: "10.5px" }}>잠김</span>}
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Toast */}
        {toast && (
          <div role="alert" style={{ position: "absolute", bottom: 20, left: "50%", transform: "translateX(-50%)", background: "var(--control)", color: "var(--text)", padding: "8px 16px", borderRadius: 8, fontSize: 13, boxShadow: "0 4px 16px #000A" }}>
            {toast}
          </div>
        )}
      </div>
    </div>
  );
}
