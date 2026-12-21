import { useEffect, useState } from "react";
import { api, type Workflow } from "./api";
import { Dialog } from "./Dialog";
import { WorkflowEditor } from "./WorkflowEditor";
import { ExportDialog, ImportDialog } from "./WorkflowShareDialogs";
import { combos, newWorkflow, validate } from "./workflow";

/** 홈 > 워크플로: 저장된 목록 + ＋ 추가. 추가·수정은 별도 모달(편집기)에서 하고, 저장 전 수정본은 모달을 닫으면 버린다. */
export function HomeWorkflows() {
  const [list, setList] = useState<Workflow[] | null>(null);
  const [draft, setDraft] = useState<{ wf: Workflow; isNew: boolean }>();
  const [confirmDel, setConfirmDel] = useState(false);
  const [exporting, setExporting] = useState<Workflow>();
  const [importing, setImporting] = useState(false);
  const [error, setError] = useState<string>();

  useEffect(() => {
    api.workflowList().then((l) => setList(l), (e) => setError(String(e)));
  }, []);

  return (
    <div className="set-workflow">
      {error && <div className="dialog-error" role="alert">{error}</div>}
      <div className="wf-actions">
        <button type="button" className="btn primary" onClick={() => setDraft({ wf: newWorkflow(), isNew: true })}>＋ 추가</button>
        <button type="button" className="btn" onClick={() => setImporting(true)}>가져오기</button>
      </div>
      {list?.length === 0 && <p className="dim">저장된 워크플로가 없어요. ＋ 추가로 만드세요.</p>}
      {list === null && !error && <p className="dim">불러오는 중</p>}
      {list?.map((w) => (
        <div key={w.id} style={{ display: "flex", gap: 6, alignItems: "stretch" }}>
          <button type="button" className="home-card wf-li" style={{ display: "block", flex: 1, textAlign: "left" }} onClick={() => setDraft({ wf: w, isNew: false })}>
            <b>{w.name || "(이름 없음)"}</b>
            <span className="wf-origin">{w.imported ? "외부" : "내부"}</span>
            <span className="dim"> · {w.nodes.length}단계 · {w.env} · 세션 {combos(w).length}개</span>
          </button>
          <button type="button" className="btn" aria-label={`${w.name} 내보내기`} onClick={() => setExporting(w)}>내보내기</button>
        </div>
      ))}
      <p className="tip">저장 위치는 Lmux 앱 데이터 폴더예요. 프로젝트 폴더에는 아무것도 만들지 않아요. 편집한 내용은 새로 시작하는 묶음부터 적용돼요.</p>
      {draft && (
        <Dialog
          wide
          full
          title={draft.isNew ? "워크플로 추가" : "워크플로 수정"}
          submit="저장"
          onClose={() => { setDraft(undefined); setConfirmDel(false); }}
          onSubmit={async () => {
            const bad = validate(draft.wf);
            if (bad) throw new Error(bad);
            setList(await api.workflowSave(draft.wf)); // 실패하면 Dialog가 이유를 보여 주고 창을 유지한다
            setDraft(undefined);
          }}
        >
          <WorkflowEditor key={draft.wf.id} workflow={draft.wf} onChange={(wf) => setDraft((d) => d && { ...d, wf })} />
          {!draft.isNew && (
            <div className="wf-actions">
              <button type="button" className="btn" onClick={() => setExporting(draft.wf)}>내보내기</button>
              <button type="button" className="btn danger" onClick={() => setConfirmDel(true)}>이 워크플로 삭제</button>
            </div>
          )}
        </Dialog>
      )}
      {exporting && <ExportDialog workflow={exporting} onClose={() => setExporting(undefined)} />}
      {importing && (
        <ImportDialog
          existing={list ?? []}
          onClose={() => setImporting(false)}
          onImport={async (wf) => { setList(await api.workflowSave(wf)); }}
        />
      )}
      {draft && confirmDel && (
        <Dialog
          title="워크플로 삭제"
          description={`"${draft.wf.name}"을 지워요. 진행 중인 묶음은 시작 당시 복사본을 쓰므로 영향이 없어요.`}
          submit="삭제"
          danger
          onClose={() => setConfirmDel(false)}
          onSubmit={async () => {
            setList(await api.workflowDelete(draft.wf.id));
            setConfirmDel(false);
            setDraft(undefined);
          }}
        />
      )}
    </div>
  );
}
