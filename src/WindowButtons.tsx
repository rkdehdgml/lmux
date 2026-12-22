import { getCurrentWindow, type Window } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";

/** 최소화·최대화·닫기 그림. Windows 기본 단추처럼 10px 안에 얇은 선으로 그린다. */
const Glyph = ({ d }: { d: string }) => (
  <svg className="win-glyph" viewBox="0 0 10 10" aria-hidden="true">
    <path d={d} />
  </svg>
);

type Props = { onError?: (message: string) => void };

/** 기본 제목 표시줄 대신 쓰는 창 단추(D148). 전체를 덮는 창이 열려 있어도 눌리도록 상단 header 밖에 둔다. */
export function WindowButtons({ onError }: Props) {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    const win = getCurrentWindow();
    let alive = true;
    // 상태를 못 읽어도 단추는 그대로 동작한다(그림과 이름만 "최대화"로 남는다).
    const check = () => void win.isMaximized().then((m) => alive && setMaximized(m), () => {});
    const unlisten = win.onResized(check);
    check();
    // 구독에 실패해도 단추는 동작한다. 해제할 것이 없을 뿐이다.
    const off = unlisten.catch(() => () => {});
    return () => {
      alive = false;
      void off.then((stop) => stop());
    };
  }, []);

  const run = (action: (win: Window) => Promise<void>) => () =>
    void action(getCurrentWindow()).catch((error) => onError?.(`창을 조작하지 못했어요: ${error}`));

  return (
    // 누를 때 기본 동작을 막아 터미널의 초점을 그대로 둔다.
    <div className="win-buttons" role="group" aria-label="창" onMouseDown={(e) => e.preventDefault()}>
      <button type="button" aria-label="최소화" title="최소화" onClick={run((w) => w.minimize())}>
        <Glyph d="M0 5.5h10" />
      </button>
      <button
        type="button"
        aria-label={maximized ? "이전 크기로" : "최대화"}
        title={maximized ? "이전 크기로" : "최대화"}
        onClick={run((w) => w.toggleMaximize())}
      >
        <Glyph d={maximized ? "M.5 2.5h7v7h-7zM2.5 2.5v-2h7v7h-2" : "M.5.5h9v9h-9z"} />
      </button>
      {/* destroy()가 아니라 close(): 트레이로 숨기는 설정(CloseRequested)을 그대로 탄다. */}
      <button type="button" className="win-close" aria-label="닫기" title="닫기" onClick={run((w) => w.close())}>
        <Glyph d="M.5.5l9 9M9.5.5l-9 9" />
      </button>
    </div>
  );
}
