import { useEffect, useState } from "react";
import { api, type UpdateInfo } from "./api";
import { Dialog } from "./Dialog";
import { josa } from "./josa";
import { describeUpdate, nextStartPhase, type StartPhase } from "./updateStatus";

type Props = {
  update: UpdateInfo;
  /** 다른 창이 열려 있으면 닫힐 때까지 띄우지 않는다. */
  hold: boolean;
  onNotice: (text: string) => void;
};

/** 앱을 켰을 때 뜨는 업데이트 창. 켜면서 설치했으면 알리고, 켠 뒤 첫 확인에서 새 버전을 찾았으면 한 번만 묻는다. */
export function StartUpdate({ update: { status, updated }, hold, onNotice }: Props) {
  const [phase, setPhase] = useState<StartPhase>("before");
  const [told, setTold] = useState(false);
  useEffect(() => setPhase((now) => nextStartPhase(now, status)), [status]);

  if (hold) return null;
  if (updated && !told) {
    const close = () => setTold(true);
    return (
      <Dialog
        key="updated"
        title={`v${updated} 버전으로 업데이트했어요`}
        description="새 버전으로 다시 켰어요. 쓰던 세션과 설정은 그대로예요."
        submit="확인"
        cancel={null}
        onClose={close}
        onSubmit={async () => close()}
      />
    );
  }
  if (phase !== "ask" || status.type !== "ready") return null;
  const later = () => setPhase("done");
  const install = async () => {
    await api.updateInstall();
    // 바로 설치했으면 앱이 꺼져 여기까지 오지 않는다.
    const { status: now } = await api.updateState();
    if (now.type === "ready" && now.waiting) onNotice(describeUpdate(now));
    later();
  };
  return (
    <Dialog
      key="ask"
      title={`새 버전 v${status.version}${josa(status.version, "이", "가")} 나왔어요`}
      description="내려받아 두었어요. 지금 업데이트하면 Lmux가 꺼졌다가 새 버전으로 다시 켜져요."
      submit="지금 업데이트"
      cancel="나중에"
      onClose={later}
      onSubmit={install}
    >
      <p className="muted update-note">
        실행 중인 세션과 명령은 모두 멈춰요. {status.failed ? "지난번에는 설치하지 못했어요." : "나중에를 누르면 다음에 켤 때 설치돼요."}
      </p>
    </Dialog>
  );
}
