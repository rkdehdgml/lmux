import { open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useRef, useState } from "react";
import { api, type Lesson, type VaultEntry, type VaultInfo, type VaultNote } from "./api";
import { linkTarget, renderNote } from "./obsidianMd";
import "./homeTabs.css";

const DOWNLOAD = "https://obsidian.md/download";

/** 옵시디언 화면: 보관함 경로, 노트 보기·편집(이미 있는 노트만 저장), 실수 규칙 관리. */
export default function SetObsidian({ onDirtyChange }: { onDirtyChange?: (dirty: boolean) => void }) {
  const [info, setInfo] = useState<VaultInfo>();
  const [path, setPath] = useState("");
  const [msg, setMsg] = useState<{ ok: boolean; text: string }>();
  const [sub, setSub] = useState<"notes" | "rules">("notes");
  const [error, setError] = useState<string>();
  const [dirty, setDirty] = useState(false);
  const [goSub, setGoSub] = useState<"notes" | "rules">();
  const [goRoot, setGoRoot] = useState<string>();
  useEffect(() => { onDirtyChange?.(dirty); }, [dirty, onDirtyChange]);
  useEffect(() => () => onDirtyChange?.(false), [onDirtyChange]);
  const pick = (t: "notes" | "rules") => (dirty && t !== sub ? setGoSub(t) : setSub(t));

  useEffect(() => {
    api.vaultGet().then((i) => { setInfo(i); setPath(i.root ?? ""); }, (e) => setError(String(e)));
  }, []);

  /** 편집 중이면 먼저 이탈 확인(보관함이 바뀌면 편집 중인 노트는 버려진다). */
  const check = async (picked?: string) => {
    const v = (picked ?? path).trim();
    if (!v) return setMsg({ ok: false, text: "경로를 입력하세요" });
    if (dirty) return setGoRoot(v);
    return applyRoot(v);
  };
  const applyRoot = async (v: string) => {
    try {
      const r = await api.vaultSetRoot(v);
      setInfo((i) => ({ installed: i?.installed ?? false, root: r.root }));
      setPath(r.root);
      setMsg({ ok: true, text: "✓ 확인됨" });
    } catch (e) {
      setMsg({ ok: false, text: String(e) });
    }
  };

  const browse = async () => {
    try {
      const dir = await open({ directory: true, multiple: false, title: "보관함 폴더", defaultPath: path.trim() || undefined });
      if (typeof dir !== "string") return setMsg({ ok: false, text: "폴더 선택을 취소했어요" });
      setPath(dir);
      await check(dir);
    } catch (e) {
      setMsg({ ok: false, text: `폴더 선택 창을 열지 못했어요: ${e}` });
    }
  };

  return (
    <div className="set-obsidian">
      <h3>옵시디언</h3>
      {error && <div className="dialog-error" role="alert">{error}</div>}
      <details className="home-card ob-path" open={info && !info.root ? true : undefined}>
        <summary title={info?.root ?? undefined}>보관함 {info?.root ?? "경로를 정해 주세요"}</summary>
        <div className="field">
          <label htmlFor="ob-path">보관함(Vault) 경로</label>
          <div className="ob-row">
            <input id="ob-path" className="input" value={path} onChange={(e) => setPath(e.target.value)} placeholder="예: D:\Obsidian\업무" />
            <button type="button" className="btn" onClick={() => void browse()}>찾아보기</button>
            <button type="button" className="btn primary" onClick={() => void check()}>경로 확인</button>
          </div>
          <span className="hint dim">보관함 폴더 경로를 입력하거나 찾아보기로 고르세요.</span>
        </div>
      </details>
      <div className={`hint ${msg?.ok ? "done-text" : "warn"}`} role="status">{msg?.text}</div>
      {goRoot && (
        <div className="dialog-error" role="alertdialog" aria-label="보관함 변경 확인">
          저장하지 않은 변경이 있어요. 버리고 보관함을 바꿀까요?{" "}
          <button type="button" className="btn" onClick={() => { const v = goRoot; setGoRoot(undefined); setDirty(false); void applyRoot(v); }}>버리고 변경</button>{" "}
          <button type="button" className="btn" onClick={() => setGoRoot(undefined)}>계속 편집</button>
        </div>
      )}
      {info && !info.installed && (
        <div className="home-card" aria-label="설치 안내">
          <b>Obsidian이 설치되어 있지 않아요</b>
          <p className="dim">노트 편집·그래프·플러그인은 Obsidian 앱이 필요해요. 설치하지 않아도 위에서 보관함 폴더를 직접 지정하면 노트를 읽을 수 있어요.</p>
          <a className="btn primary" href={DOWNLOAD} target="_blank" rel="noopener noreferrer">Obsidian 다운로드 페이지 열기 ↗</a>
          <span className="dim"> {DOWNLOAD} </span>
          <button type="button" className="btn" onClick={() => void navigator.clipboard?.writeText(DOWNLOAD)}>주소 복사</button>
        </div>
      )}
      {info?.root && (
        <>
          <div className="wf-actions">
            <button type="button" className={`btn${sub === "notes" ? " primary" : ""}`} onClick={() => pick("notes")}>보관함 보기</button>
            <button type="button" className={`btn${sub === "rules" ? " primary" : ""}`} onClick={() => pick("rules")}>실수 규칙 관리</button>
          </div>
          {goSub && (
            <div className="dialog-error" role="alertdialog" aria-label="이탈 확인">
              저장하지 않은 변경이 있어요. 버리고 이동할까요?{" "}
              <button type="button" className="btn" onClick={() => { setDirty(false); setSub(goSub); setGoSub(undefined); }}>버리고 이동</button>{" "}
              <button type="button" className="btn" onClick={() => setGoSub(undefined)}>계속 편집</button>
            </div>
          )}
          {sub === "notes" ? <Notes key={info.root} root={info.root} onDirty={setDirty} /> : <Rules />}
        </>
      )}
    </div>
  );
}

const LESSON_DIR = "AI작업법/실수기록/";
const lf = (t: string) => t.replace(/\r\n/g, "\n");

type Edit = { rel: string; text: string; baseHash: string };

function Notes({ root, onDirty }: { root: string; onDirty: (d: boolean) => void }) {
  const [dirs, setDirs] = useState<Record<string, VaultEntry[]>>({});
  const [open, setOpen] = useState<Record<string, boolean>>({ "": true });
  const [note, setNote] = useState<VaultNote>();
  const [error, setError] = useState<string>();
  const [edit, setEdit] = useState<Edit>(); // 편집 중이면 {대상, textarea 내용, 시작 때 해시}
  const [saving, setSaving] = useState(false);
  const [pending, setPending] = useState<() => void>();
  const seq = useRef(0); // 노트 열기·저장 후 재조회의 요청 순번(현재 순번이 아닌 응답은 버린다)
  const dirty = edit !== undefined && note?.rel === edit.rel && edit.text !== lf(note.raw);
  useEffect(() => { onDirty(dirty); return () => onDirty(false); }, [dirty, onDirty]);
  /** 변경이 있으면 인라인 확인을 거쳐 실행한다. 저장 중에는 이동하지 않는다. */
  const guard = (action: () => void) => (saving ? undefined : dirty ? setPending(() => action) : action());
  const leave = () => { setEdit(undefined); setPending(undefined); };

  const save = async () => {
    if (!edit || saving) return;
    const e = edit;
    const my = ++seq.current;
    setSaving(true);
    try {
      const hash = await api.vaultWriteNote(root, e.rel, e.text, e.baseHash);
      if (my !== seq.current) return; // 그 사이 다른 노트로 옮겼다(파일은 이미 저장됨)
      setNote((n) => (n && n.rel === e.rel ? { ...n, raw: e.text, hash } : n));
      setError(undefined);
      setEdit(undefined);
      const my2 = ++seq.current;
      api.vaultRead(e.rel).then((n) => { if (my2 === seq.current) setNote(n); }, () => {}); // 속성·본문 갱신
    } catch (err) {
      if (my === seq.current) setError(String(err));
    } finally {
      setSaving(false);
    }
  };

  const load = useCallback((dir: string) => {
    api.vaultList(dir).then((l) => setDirs((d) => ({ ...d, [dir]: l })), (e) => setError(String(e)));
  }, []);
  useEffect(() => load(""), [load]);

  const read = (rel: string) => {
    setError(undefined);
    const my = ++seq.current;
    api.vaultRead(rel).then((n) => { if (my === seq.current) { setNote(n); setEdit(undefined); } }, (e) => { if (my === seq.current) setError(String(e)); });
  };
  const follow = async (link: string) => {
    if (!note) return;
    try {
      const rel = await api.vaultResolveLink(note.rel, linkTarget(link));
      if (rel) guard(() => read(rel));
      else setError(`"${linkTarget(link)}" 노트를 찾지 못했어요`);
    } catch (e) {
      setError(String(e));
    }
  };
  const tree = (dir: string, depth: number): React.ReactNode =>
    (dirs[dir] ?? []).map((e) =>
      e.isDir ? (
        <div key={e.rel}>
          <button type="button" className="ob-fd" style={{ paddingLeft: 10 + depth * 14 }} onClick={() => { setOpen((o) => ({ ...o, [e.rel]: !o[e.rel] })); if (!dirs[e.rel]) load(e.rel); }}>
            {open[e.rel] ? "▾" : "▸"} 📁 {e.name}
          </button>
          {open[e.rel] && tree(e.rel, depth + 1)}
        </div>
      ) : (
        <button type="button" key={e.rel} className={`ob-fl${note?.rel === e.rel ? " on" : ""}`} style={{ paddingLeft: 10 + depth * 14 }} onClick={() => guard(() => read(e.rel))}>
          {e.name}
        </button>
      ),
    );
  return (
    <>
      {error && <div className="dialog-error" role="alert">{error}</div>}
      <div className="ob-view">
        <div className="ob-tree" aria-label="노트 목록">{tree("", 0)}</div>
        <div className="ob-note" aria-label="노트 본문">
          {note ? (
            <>
              <div className="ob-head">
                {note.rel}{" "}
                {edit === undefined ? (
                  <button type="button" className="btn" onClick={() => { seq.current++; setEdit({ rel: note.rel, text: lf(note.raw), baseHash: note.hash }); }}>편집</button>
                ) : (
                  <>
                    <button type="button" className="btn primary" disabled={saving || !dirty} onClick={() => void save()}>저장</button>{" "}
                    <button type="button" className="btn" disabled={saving} onClick={() => guard(leave)}>취소</button>
                  </>
                )}
              </div>
              {pending && (
                <div className="dialog-error" role="alertdialog" aria-label="이탈 확인">
                  저장하지 않은 변경이 있어요. 버리고 이동할까요?{" "}
                  <button type="button" className="btn" onClick={() => { const a = pending; leave(); a(); }}>버리고 이동</button>{" "}
                  <button type="button" className="btn" onClick={() => setPending(undefined)}>계속 편집</button>
                </div>
              )}
              {edit !== undefined && note.rel.startsWith(LESSON_DIR) && (
                <p className="tip">실수 규칙 노트를 고치면 승인을 다시 받아야 해요.</p>
              )}
              {edit !== undefined ? (
                <textarea className="input" aria-label="노트 원문" style={{ width: "100%", minHeight: 320, fontFamily: "var(--mono)" }} value={edit.text} readOnly={saving} onChange={(e) => setEdit({ ...edit, text: e.target.value })} />
              ) : (
              <>              {Object.keys(note.props).length > 0 && (
                <div className="ob-props">
                  <div className="dim">속성</div>
                  {Object.entries(note.props).map(([k, v]) => (
                    <div className="ob-pr" key={k}><span>{k}</span><b>{v}</b></div>
                  ))}
                </div>
              )}
              {renderNote(note.body, follow)}
              </>
              )}
            </>
          ) : (
            <p className="dim">왼쪽에서 노트를 고르세요.</p>
          )}
        </div>
      </div>
      <p className="tip">※ 편집한 내용은 이미 있는 노트에만 저장돼요(새 노트 만들기·삭제는 Obsidian에서). 개인정보가 든 노트는 화면에 그대로 보이니 주의하세요.</p>
    </>
  );
}

function Rules() {
  const [lessons, setLessons] = useState<Lesson[]>();
  const [error, setError] = useState<string>();
  const load = useCallback(() => {
    api.lessonsList("").then((l) => { setLessons(l); }, (e) => setError(String(e)));
  }, []);
  useEffect(load, [load]);
  const act = (job: Promise<void>) => job.then(load, (e) => { setError(`${e} — 노트가 바뀌었을 수 있어 목록을 새로 불러왔어요. 내용을 다시 보고 확인하세요.`); load(); });
  const card = (l: Lesson) => (
        <div className="home-card" key={l.id}>
          <div className="home-card-head">
            <b>{l.when || l.title}</b>
            <span className="wf-chip">{l.scope === "전체" ? "전체" : l.project}</span>
            <span className={`wf-tag ${l.approved ? "old" : "new"}`}>{l.approved ? "확인됨" : l.status === "확인됨" ? "다시 확인 필요" : l.status}</span>
            <span className="dim home-ago">재발 {l.recur}회</span>
          </div>
          <div>하지 말 것: {l.dont}</div>
          <div className="dim">대신: {l.instead}</div>
          <div className="wf-actions">
            {l.approved ? (
              <button type="button" className="btn" onClick={() => act(api.lessonRevoke(l.id))}>해제</button>
            ) : (
              <button type="button" className="btn primary" onClick={() => act(api.lessonApprove(l.id, l.hash))}>확인</button>
            )}
          </div>
        </div>
  );
  return (
    <>
      <p className="tip">
        Obsidian <code>AI작업법/실수기록/</code>의 노트 한 개가 규칙 한 개예요. 여기서 <b>확인</b>한 규칙만 에이전트에게 전달돼요. 노트 내용을 고치면 확인이 풀려 다시 확인해야 해요.
      </p>
      {error && <div className="dialog-error" role="alert">{error}</div>}
      {lessons?.length === 0 && <p className="dim">규칙 노트가 없어요(front matter에 "하지 말 것"이 있는 노트만 보여요).</p>}
      {lessons &&
        ([
          ["확인이 필요해요", lessons.filter((l) => !l.approved && (l.status === "초안" || l.status === "확인됨"))],
          ["에이전트에게 전달 중", lessons.filter((l) => l.approved)],
          ["그 밖의 상태", lessons.filter((l) => !l.approved && l.status !== "초안" && l.status !== "확인됨")],
        ] as const).map(([name, group]) =>
          group.length === 0 ? null : (
            <section key={name} aria-label={name}>
              <h4>{name} {group.length}</h4>
              {group.map(card)}
            </section>
          ),
        )}
    </>
  );
}
