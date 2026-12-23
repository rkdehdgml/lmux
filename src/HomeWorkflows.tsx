import { useEffect, useRef, useState } from "react";
import { api, type WfEnv, type Workflow } from "./api";
import { Dialog } from "./Dialog";
import { WorkflowEditor } from "./WorkflowEditor";
import { WorkflowGraph } from "./WorkflowGraph";
import { ExportDialog, ImportDialog } from "./WorkflowShareDialogs";
import { combos, newWorkflow, validate } from "./workflow";
import { uniqueImportName } from "./workflowJson";
import { josa } from "./josa";
import "./homeTabs.css";

type Props = {
  /** 새로 만들 때의 실행 환경. 이 PC에 없는 환경이면 시작할 수 없다. */
  newEnv?: WfEnv;
};

/** 워크플로 화면: 저장된 목록 + ＋ 추가. 추가·수정은 별도 모달(편집기)에서 하고, 고친 것이 있으면 닫기 전에 묻는다. */
export function HomeWorkflows({ newEnv }: Props) {
  const [list, setList] = useState<Workflow[] | null>(null);
  const [draft, setDraft] = useState<{ wf: Workflow; isNew: boolean }>();
  const [confirmDel, setConfirmDel] = useState<Workflow>();
  const [selId, setSelId] = useState<string>();
  const [exporting, setExporting] = useState<Workflow>();
  const [importing, setImporting] = useState(false);
  const [error, setError] = useState<string>();

  useEffect(() => {
    api.workflowList().then((l) => setList(l), (e) => setError(String(e)));
  }, []);

  // 편집기를 열 때의 내용. 달라졌으면 닫기 전에 묻는다.
  const opened = useRef("");
  const [leaving, setLeaving] = useState(false);
  const openDraft = (wf: Workflow, isNew: boolean) => {
    opened.current = JSON.stringify(wf);
    setDraft({ wf, isNew });
  };
  const closeDraft = () => {
    setLeaving(false);
    setDraft(undefined);
    setConfirmDel(undefined);
  };

  const sel = list?.find((w) => w.id === selId) ?? list?.[0];

  return (
    <div className="set-workflow">
      {error && <div className="dialog-error" role="alert">{error}</div>}
      <div className="wf-actions">
        <button type="button" className="btn primary" onClick={() => openDraft(newWorkflow(newEnv), true)}>＋ 추가</button>
        <button type="button" className="btn" onClick={() => setImporting(true)}>가져오기</button>
      </div>
      {list?.length === 0 && <p className="dim">저장된 워크플로가 없어요. ＋ 추가로 만드세요.</p>}
      {!!list?.length && <p className="dim">시작하려면 새 세션 창에서 워크플로를 고르세요.</p>}
      {list === null && !error && <p className="dim">불러오는 중</p>}
      {!!list?.length && (
        <div className="wf-split">
          <div className="wf-split-list">
            {list.map((w) => (
              <button key={w.id} type="button" className="home-card wf-li" aria-current={w.id === sel?.id} onClick={() => setSelId(w.id)}>
                <b>{w.name || "(이름 없음)"}</b>
                <span className="wf-origin">{w.imported ? "외부" : "내부"}</span>
                <span className="dim"> · {w.nodes.length}단계 · {w.env} · 세션 {combos(w).length}개</span>
              </button>
            ))}
          </div>
          {sel && (
            <section className="home-card wf-split-view" aria-label="워크플로 미리보기">
              <div className="wf-actions">
                <button type="button" className="btn primary" onClick={() => openDraft(sel, false)}>수정</button>
                <button type="button" className="btn" onClick={() => {
                  const name = uniqueImportName(sel.name, new Set(list.map((w) => w.name)));
                  openDraft({ ...sel, id: newWorkflow().id, name }, true);
                }}>복제</button>
                <button type="button" className="btn" aria-label={`${sel.name} 내보내기`} onClick={() => setExporting(sel)}>내보내기</button>
                <button type="button" className="btn danger" aria-label={`${sel.name} 삭제`} onClick={() => setConfirmDel(sel)}>삭제</button>
              </div>
              <div className="wf-split-graph">
                <WorkflowGraph run={{ workflow: sel, nodeState: {} }} label={`${sel.name} 흐름 미리보기`} />
              </div>
            </section>
          )}
        </div>
      )}
      <p className="tip">저장 위치는 Lmux 앱 데이터 폴더예요. 프로젝트 폴더에는 아무것도 만들지 않아요. 편집한 내용은 새로 시작하는 묶음부터 적용돼요.</p>
      {draft && (
        <Dialog
          wide
          full
          title={draft.isNew ? "워크플로 추가" : "워크플로 수정"}
          submit="저장"
          subject={draft.wf}
          onClose={() => (JSON.stringify(draft.wf) === opened.current ? closeDraft() : setLeaving(true))}
          onSubmit={async () => {
            const bad = validate(draft.wf);
            if (bad) throw new Error(bad);
            setList(await api.workflowSave(draft.wf)); // 실패하면 Dialog가 이유를 보여 주고 창을 유지한다
            setSelId(draft.wf.id);
            setDraft(undefined);
          }}
        >
          <WorkflowEditor key={draft.wf.id} workflow={draft.wf} onChange={(wf) => setDraft((d) => d && { ...d, wf })} />
          {!draft.isNew && (
            <div className="wf-actions">
              <button type="button" className="btn" onClick={() => setExporting(draft.wf)}>내보내기</button>
              <button type="button" className="btn danger" onClick={() => setConfirmDel(draft.wf)}>이 워크플로 삭제</button>
            </div>
          )}
        </Dialog>
      )}
      {leaving && (
        <Dialog
          title="저장하지 않은 변경"
          description="고친 내용이 저장되지 않았어요. 버리고 닫을까요?"
          submit="버리고 닫기"
          danger
          onClose={() => setLeaving(false)}
          onSubmit={async () => closeDraft()}
        />
      )}
      {exporting && <ExportDialog workflow={exporting} onClose={() => setExporting(undefined)} />}
      {importing && (
        <ImportDialog
          existing={list ?? []}
          onClose={() => setImporting(false)}
          onImport={async (wf) => {
            setList(await api.workflowSave(wf));
            setSelId(wf.id); // 방금 가져온 것을 바로 보여 준다
          }}
        />
      )}
      {confirmDel && (
        <Dialog
          title="워크플로 삭제"
          description={`"${confirmDel.name}"${josa(confirmDel.name, "을", "를")} 지워요. 진행 중인 묶음은 시작 당시 복사본을 쓰므로 영향이 없어요.`}
          submit="삭제"
          danger
          onClose={() => setConfirmDel(undefined)}
          onSubmit={async () => {
            setList(await api.workflowDelete(confirmDel.id));
            setConfirmDel(undefined);
            setDraft(undefined);
          }}
        />
      )}
    </div>
  );
}
