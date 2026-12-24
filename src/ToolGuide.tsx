import { useState } from "react";
import { api, type VcsTool, type VcsToolInfo } from "./api";
import { Dialog } from "./Dialog";

const TEXT: Record<VcsTool, { name: string; note?: string }> = {
  git: { name: "git" },
  svn: { name: "svn", note: "TortoiseSVN만 설치하면 svn 명령은 빠져 있을 수 있어요. 직접 받을 때는 설치 화면에서 command line client tools를 함께 골라 주세요." },
};

/** `git`·`svn` 명령이 없을 때 변경 사항 자리에 보이는 설치 안내. */
export function ToolGuide({ tool, info, onRetry }: { tool: VcsTool; info: VcsToolInfo; onRetry: () => Promise<void> }) {
  const { name, note } = TEXT[tool];
  const [asking, setAsking] = useState(false);
  const [checking, setChecking] = useState(false);
  const [status, setStatus] = useState("");
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(info.command);
      setStatus("명령을 복사했어요.");
    } catch {
      setStatus("복사하지 못했어요. 명령을 직접 골라 복사해 주세요.");
    }
  };
  // 찾으면 이 안내가 사라지므로, 남아 있으면 아직 없는 것이다.
  const retry = async () => {
    setChecking(true);
    setStatus("확인하는 중…");
    await onRetry();
    setChecking(false);
    setStatus(`아직 찾지 못했어요. ${name} 설치가 끝났는지 확인해 주세요.`);
  };
  return (
    <div className="tool-guide">
      <h3>{name} 명령이 설치되어 있지 않아요</h3>
      <p className="muted">변경 사항을 보고 커밋하려면 {name} 명령이 필요해요.</p>
      {info.winget ? (
        <>
          <code>{info.command}</code>
          <div className="tool-actions">
            <button type="button" className="btn primary" onClick={() => setAsking(true)}>설치하기</button>
            <button type="button" className="btn" onClick={() => void copy()}>명령 복사</button>
          </div>
        </>
      ) : (
        <p className="muted">이 PC에는 winget이 없어서 다운로드 페이지에서 받아야 해요.</p>
      )}
      <div className="tool-actions">
        <a className="btn" href={info.page} target="_blank" rel="noopener noreferrer">다운로드 페이지 열기 ↗</a>
        <button type="button" className="btn" disabled={checking} onClick={() => void retry()}>다시 확인</button>
      </div>
      <p className="tool-status" role="status">{status}</p>
      {note && <p className="hint dim">{note}</p>}
      {asking && (
        <Dialog title={`${name} 설치`} description="새 창에서 아래 명령을 실행해요. 설치하는 동안 관리자 권한을 묻는 창이 뜰 수 있어요." submit="설치 시작" onClose={() => setAsking(false)} onSubmit={async () => {
          await api.vcsToolInstall(tool);
          setAsking(false);
          setStatus("새 창에서 설치하고 있어요. 끝나면 [다시 확인]을 눌러 주세요.");
        }}>
          <code className="tool-command">{info.command}</code>
        </Dialog>
      )}
    </div>
  );
}
