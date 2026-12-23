import type { AppSettings } from "./api";

type Props = { settings: AppSettings; onChange: (update: Partial<AppSettings>) => void };

/** 설정 > 워크플로: 사용/미사용만 정한다. 워크플로 추가·편집과 옵시디언은 홈 메뉴에서 한다. */
export default function SetWorkflow({ settings, onChange }: Props) {
  return (
    <div className="set-workflow">
      <h3>워크플로</h3>
      <label className="wf-ck">
        <input type="checkbox" checked={settings.workflowEnabled !== false} onChange={(e) => onChange({ workflowEnabled: e.target.checked })} /> 워크플로 사용
      </label>
      <p className="tip">
        끄면 왼쪽의 "워크플로"·"옵시디언" 메뉴, 새 세션 창의 워크플로 선택, 사이드바 진행 이름표를 숨겨요. 저장된 워크플로와 진행 기록은 지우지 않아요. 워크플로 추가·수정은 왼쪽의 "워크플로" 메뉴에서 해요.
      </p>
    </div>
  );
}
