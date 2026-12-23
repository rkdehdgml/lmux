import { useState } from "react";
import type { Workflow } from "./api";
import { Dialog } from "./Dialog";
import { AGENT_NAME } from "./workflow";
import { exportFileName, exportWorkflow, hasHidden, parseWorkflow, SHARE_MAX_BYTES, showHidden, uniqueImportName } from "./workflowJson";
import { workflowRules } from "./workflowLaunch";
import { josa } from "./josa";

/** 공유용 JSON 내보내기: 파일 저장 또는 클립보드 복사. 계정은 기본으로 뺀다. */
export function ExportDialog({ workflow, onClose }: { workflow: Workflow; onClose: () => void }) {
  const [withAccount, setWithAccount] = useState(false);
  const [msg, setMsg] = useState<string>();
  const json = () => exportWorkflow(workflow, withAccount);
  const tooBig = (t: string) => new TextEncoder().encode(t).length > SHARE_MAX_BYTES;
  // 저장 위치를 묻는 탐색기 창(showSaveFilePicker, WebView2 지원). 없으면 다운로드 폴더로 저장한다.
  const save = async () => {
    const t = json();
    if (tooBig(t)) return setMsg("내보낼 내용이 256KB를 넘어서 가져오기가 거절돼요. 지시문을 줄여 주세요");
    const name = exportFileName(workflow.name);
    type Picker = (o: object) => Promise<{ name: string; createWritable: () => Promise<{ write: (d: string) => Promise<void>; close: () => Promise<void> }> }>;
    const pick = (window as unknown as { showSaveFilePicker?: Picker }).showSaveFilePicker;
    if (pick) {
      try {
        const h = await pick({ suggestedName: name, types: [{ description: "Lmux 워크플로", accept: { "application/json": [".json"] } }] });
        const w = await h.createWritable();
        await w.write(t);
        await w.close();
        return setMsg(`저장했어요: ${h.name}`);
      } catch (e) {
        if ((e as { name?: string }).name === "AbortError") return setMsg("저장을 취소했어요");
        // 그 밖의 실패는 아래 다운로드 방식으로 다시 시도한다
      }
    }
    const url = URL.createObjectURL(new Blob([t], { type: "application/json" }));
    const a = document.createElement("a");
    a.href = url;
    a.download = name;
    a.click();
    URL.revokeObjectURL(url);
    setMsg("다운로드 폴더에 저장했어요");
  };
  const copy = async () => {
    const t = json();
    if (tooBig(t)) return setMsg("내보낼 내용이 256KB를 넘어서 가져오기가 거절돼요. 지시문을 줄여 주세요");
    try {
      await navigator.clipboard.writeText(t);
      setMsg("클립보드로 복사했어요");
    } catch {
      setMsg("복사하지 못했어요. 파일로 저장해 주세요");
    }
  };
  return (
    <Dialog title="워크플로 내보내기" description={`"${workflow.name}"${josa(workflow.name, "을", "를")} 공유용 JSON으로 내보내요`} submit="닫기" onClose={onClose} onSubmit={async () => onClose()}>
      <label className="wf-ck">
        <input type="checkbox" checked={withAccount} onChange={(e) => setWithAccount(e.target.checked)} /> 계정 포함
      </label>
      {withAccount && <p className="tip warn">계정(이메일)은 개인정보예요. 받는 사람에게 보여도 되는지 확인하세요.</p>}
      <div className="wf-share">
        <button type="button" className="btn" onClick={save}>파일로 저장</button>
        <button type="button" className="btn" onClick={copy}>클립보드로 복사</button>
        {msg && <span className="dim" role="status">{msg}</span>}
      </div>
    </Dialog>
  );
}

/** 가져오기: 파일 선택 또는 붙여넣기 → 검사 → 지시문까지 보여 주는 미리보기 → 확정하면 저장. */
export function ImportDialog({ existing, onImport, onClose }: { existing: Workflow[]; onImport: (w: Workflow) => Promise<void>; onClose: () => void }) {
  const [text, setText] = useState("");
  const [preview, setPreview] = useState<Workflow>();
  const [ignoredGuide, setIgnoredGuide] = useState(false);
  const [fileErr, setFileErr] = useState<string>();

  const pick = async (f: File | undefined) => {
    setFileErr(undefined);
    if (!f) return;
    if (f.size > SHARE_MAX_BYTES) return setFileErr("파일이 너무 커요(256KB 초과)");
    try {
      setText(await f.text());
    } catch {
      setFileErr("파일을 읽지 못했어요");
    }
  };

  if (preview) {
    const fp = workflowRules(preview, true);
    const strs = [preview.name, fp, ...preview.nodes.flatMap((n) => [n.prompt, n.title, n.model, n.account, ...n.skills])];
    const hidden = strs.some(hasHidden);
    const risky = preview.nodes.some((n) => (n.agent === "codex" && !n.readonly) || n.account);
    return (
      <Dialog key="preview" wide title="가져오기 미리보기" submit="가져오기" onClose={onClose} onSubmit={async () => {
        const names = new Set(existing.map((w) => w.name));
        await onImport({ ...preview, imported: true, name: uniqueImportName(preview.name, names) });
        onClose();
      }}>
        <p className="tip warn">공유받은 지시문은 에이전트에게 그대로 전달돼요. 내용을 확인한 뒤 가져오세요.</p>
        {risky && <p className="tip warn"><b>공유받은 노드가 파일을 수정할 수 있어요.</b> 쓰기 가능한 Codex 노드나 지정된 계정이 있어요. 아래 설정을 꼭 확인하세요.</p>}
        {hidden && <p className="tip warn"><b>눈에 안 보이는 제어 문자가 있어요.</b> 내용이 다르게 보일 수 있어 ⟦U+코드⟧로 표시했어요.</p>}
        {ignoredGuide && <p className="tip">지침서 경로는 가져오지 않아요.</p>}
        <div className="wf-prev">
          <b>{showHidden(preview.name)}</b> <span className="dim">· {preview.env} · {preview.nodes.length}단계</span>
          {preview.nodes.map((n, i) => (
            <div key={n.id}>
              <b>{i + 1}. {showHidden(n.title)}</b>
              <span className="dim"> · {AGENT_NAME[n.agent]} · 모델 {n.model ? showHidden(n.model) : "기본"} · 스킬 {n.skills.length ? showHidden(n.skills.join(", ")) : "없음"}{n.account ? ` · 계정 ${showHidden(n.account)}` : ""}{n.agent === "codex" ? (n.readonly ? " · 읽기 전용" : " · 쓰기 가능") : ""}</span>
              <pre>{n.prompt ? showHidden(n.prompt) : "(지시문 없음)"}</pre>
            </div>
          ))}
          <div><b>에이전트에 시스템 지침으로 전달될 규칙</b><p className="dim">단계별 지시문은 에이전트가 필요할 때 이 세션의 담당 단계만 읽어 가요. 세션 번호는 세션마다 달라져요</p><pre>{showHidden(fp)}</pre></div>
        </div>
      </Dialog>
    );
  }
  return (
    <Dialog key="input" title="워크플로 가져오기" description="공유받은 .json 파일을 고르거나 내용을 붙여 넣으세요" submit="미리보기" onClose={onClose} onSubmit={async () => {
      const r = parseWorkflow(text);
      if (!r.ok) throw new Error(r.error);
      setIgnoredGuide(!!r.guideIgnored);
      setPreview(r.workflow);
    }}>
      <div className="field">
        <label htmlFor="wf-imp-f">파일 선택</label>
        <input id="wf-imp-f" type="file" accept=".json,application/json" onChange={(e) => void pick(e.target.files?.[0])} />
        {fileErr && <span className="warn">{fileErr}</span>}
      </div>
      <div className="field">
        <label htmlFor="wf-imp-t">붙여넣기</label>
        <textarea id="wf-imp-t" className="input" rows={8} value={text} onChange={(e) => setText(e.target.value)} />
      </div>
    </Dialog>
  );
}
