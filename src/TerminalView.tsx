import { Channel, invoke } from "@tauri-apps/api/core";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { useEffect, useRef, useState } from "react";
import { fitHeld, onFitRelease } from "./fitGate";
import { landFocus } from "./focus";
import { terminalOptions } from "./fonts";
import { clipboardAction, isImageOnlyPaste, isTerminalReply } from "./keys";
import { terminalContrast, terminalTheme } from "./theme";
import { latestOnly } from "./serial";
import { getTerminalPrefs, subscribeTerminalPrefs } from "./terminalPrefs";

const ACK_EVERY = 256 * 1024;
// 화면(viewer) 번호는 웹뷰를 새로 고쳐도 겹치지 않아야 한다.
let viewerSeq = Date.now();

type Size = { cols: number; rows: number };
const resizers = new Map<string, (size: Size) => Promise<void>>();

/** 늦게 도착한 이전 크기가 적용되지 않도록 세션마다 한 번에 하나씩 보낸다. */
function resizer(id: string) {
  let resize = resizers.get(id);
  if (!resize) {
    resize = latestOnly((size: Size) => invoke("session_resize", { id, ...size }));
    resizers.set(id, resize);
  }
  return resize;
}

type Props = {
  sessionId: string;
  /** 보고 있는 실행 번호. 다시 시작하면 컴포넌트를 새로 만든다. */
  run: number;
  osBuild: number;
  /** 초점 패널이면 붙자마자 키 입력을 받는다. 그 뒤의 초점 이동은 패널이 맡는다. */
  focused: boolean;
  /** 붙었을 때 이미 끝난 세션이면 알려 준다(웹뷰를 새로 고친 경우). */
  onExited?: (run: number, code: number) => void;
};

/** 글꼴을 기다리는 최대 시간. 넘으면 대체 글꼴로 먼저 연다. */
const FONT_WAIT_MS = 1000;

/** 보이는 세션에만 마운트한다. 해제하면 출력은 Rust 링버퍼에만 쌓이고, 다시 마운트하면 그린다. */
export function TerminalView({ sessionId, run, osBuild, onExited, ...props }: Props) {
  const host = useRef<HTMLDivElement>(null);
  const focused = useRef(props.focused);
  focused.current = props.focused;
  const [attempt, setAttempt] = useState(0);
  const [notice, setNotice] = useState<string>();
  // 크기 오류는 크기 맞추기가 성공해야 지운다. 입력 성공으로는 지우지 않는다.
  const [resizeNotice, setResizeNotice] = useState<string>();

  useEffect(() => {
    const el = host.current!;
    const viewer = ++viewerSeq;
    let disposed = false;
    let onPaste: ((e: ClipboardEvent) => void) | undefined;
    let observer: ResizeObserver | undefined;
    let stopPrefs: (() => void) | undefined;
    let stopRelease: (() => void) | undefined;
    let frame = 0;
    const report = (error: unknown) => {
      if (!disposed) setNotice(String(error));
    };

    // 설정 화면에서 고른 글꼴·크기·줄 간격·커서 모양.
    const look = terminalOptions(getTerminalPrefs());
    const loadFont = (o: { fontSize: number; fontFamily: string }) =>
      document.fonts.load(`${o.fontSize}px ${o.fontFamily}`).catch(() => {});
    // 설정을 저장하면 열려 있는 터미널도 바로 바뀐다. 처음 글꼴을 부르는 동안의 변경도 놓치지 않도록
    // 터미널을 만들자마자 구독하고, 글꼴이 준비된 뒤에 옵션을 바꿔야 글자 크기를 정확히 잰다.
    // 글꼴 파일은 도착 순서가 뒤바뀔 수 있어 가장 나중 요청만 반영한다.
    let opened = false;
    let applySeq = 0;
    const term = new Terminal({
      ...look,
      cursorBlink: true,
      scrollback: getTerminalPrefs().scrollbackLines,
      windowsPty: { backend: "conpty", buildNumber: osBuild },
      theme: terminalTheme(),
      minimumContrastRatio: terminalContrast(),
    });
    const onTheme = () => {
      term.options.theme = terminalTheme();
      term.options.minimumContrastRatio = terminalContrast();
    };
    window.addEventListener("lmux-theme", onTheme);
    const fit = new FitAddon();
    term.loadAddon(fit);
    // 경계선을 끄는 중에는 맞추지 않는다. 놓을 때 한 번 맞춘다(fitGate).
    const refit = () => {
      if (!fitHeld()) fit.fit();
    };
    const scheduleFit = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(refit);
    };
    // 글꼴 응답이 오지 않아도 터미널 열기와 설정 반영은 해야 한다. 늦게 도착하면 글자 크기를 다시 잰다.
    const loadFontSoon = async (o: { fontSize: number; fontFamily: string }) => {
      let ready = false;
      const font = loadFont(o).then(() => {
        ready = true;
      });
      await Promise.race([font, new Promise((done) => setTimeout(done, FONT_WAIT_MS))]);
      if (ready) return;
      void font.then(() => {
        if (disposed || !opened) return;
        // xterm은 값이 바뀔 때만 글자를 다시 재므로 잠깐 다른 글꼴로 바꿨다가 되돌린다.
        const family = term.options.fontFamily;
        term.options.fontFamily = "monospace";
        term.options.fontFamily = family;
        term.clearTextureAtlas(); // GPU가 기억한 대체 글꼴 글자를 버린다
        scheduleFit();
      });
    };
    stopPrefs = subscribeTerminalPrefs(() => {
      const mine = ++applySeq;
      const next = terminalOptions(getTerminalPrefs());
      void loadFontSoon(next).then(() => {
        if (disposed || mine !== applySeq) return;
        Object.assign(term.options, next, { scrollback: getTerminalPrefs().scrollbackLines });
        if (opened) refit(); // 칸 수가 바뀌면 onResize가 셸에 알린다
      });
    });
    term.attachCustomKeyEventHandler((e) => {
      const action = clipboardAction(e, term.hasSelection());
      if (action === "copy") {
        e.preventDefault();
        // 복사에 실패하면 선택을 남겨 다시 시도할 수 있게 한다.
        navigator.clipboard
          .writeText(term.getSelection())
          .then(() => term.clearSelection())
          .catch(() => report("클립보드에 복사하지 못했어요"));
      }
      // false면 xterm이 키를 처리하지 않는다. 붙여넣기는 브라우저 paste 이벤트가 이어서 처리한다.
      return action === null;
    });

    const start = async () => {
      await loadFontSoon(look);
      if (disposed) return;
      term.open(el);
      opened = true;
      // GPU 가속을 끄면 붙이지 않는다(새로 여는 터미널부터).
      if (getTerminalPrefs().webgl) {
        try {
          const webgl = new WebglAddon();
          webgl.onContextLoss(() => webgl.dispose());
          term.loadAddon(webgl);
        } catch (error) {
          console.warn("WebGL을 쓸 수 없어 기본 렌더러를 씁니다", error);
        }
      }
      fit.fit(); // 첫 크기는 끄는 중이어도 잰다
      // 아래 await 사이에 경계선을 놓아도 놓치지 않도록 먼저 연결한다.
      stopRelease = onFitRelease(scheduleFit);
      const sendSize = resizer(sessionId);
      const resize = (size: Size) =>
        sendSize(size).then(
          () => setResizeNotice(undefined),
          (error) => {
            if (!disposed) setResizeNotice(String(error));
          },
        );
      // 처음 크기를 보내는 동안 글꼴이 바뀌어 칸 수가 달라져도 놓치지 않도록 알림을 먼저 연결한다.
      term.onResize(({ cols, rows }) => void resize({ cols, rows }));
      // 크기 맞추기에 실패해도 출력은 이어서 받는다.
      await resize({ cols: term.cols, rows: term.rows });

      // 과거 출력을 다시 그리는 동안 xterm이 만드는 질의 응답은 셸에 보내지 않는다.
      let replaying = true;
      let replayReceived = false;
      let unacked = 0;
      const ack = () => {
        if (disposed || unacked === 0) return;
        void invoke("session_ack", { id: sessionId, viewer, bytes: unacked });
        unacked = 0;
      };
      const channel = new Channel<ArrayBuffer>();
      channel.onmessage = (message) => {
        if (disposed) return;
        const data = new Uint8Array(message);
        if (data.length === 0) {
          if (replayReceived) {
            // 응답이 늦어 백엔드가 연결을 끊었다. 처음부터 다시 붙는다.
            setAttempt((n) => n + 1);
            return;
          }
          replayReceived = true;
          term.write("", () => {
            replaying = false;
            ack();
          });
          return;
        }
        term.write(data, () => {
          unacked += data.length;
          if (unacked >= ACK_EVERY) ack();
        });
      };
      // 입력 순서가 바뀌지 않도록 앞의 전송이 끝난 뒤 다음을 보낸다.
      let sending: Promise<void> = Promise.resolve();
      const send = (data: string, binary: boolean) => {
        if (replaying && isTerminalReply(data)) return;
        sending = sending
          .then(() => invoke("session_write", { id: sessionId, run, viewer, data, binary }))
          .then(() => setNotice(undefined), report);
      };
      term.onData((data) => send(data, false));
      term.onBinary((data) => send(data, true));
      // 클립보드가 이미지뿐이면 xterm은 글자가 없어 아무것도 못 넣는다. Alt+V(Claude Code의 Windows 이미지 붙여넣기 키)를 대신 보내면 에이전트가 클립보드 이미지를 직접 읽는다.
      onPaste = (e: ClipboardEvent) => {
        if (!isImageOnlyPaste(e.clipboardData)) return;
        e.preventDefault();
        e.stopPropagation();
        send("\x1bv", false);
      };
      el.addEventListener("paste", onPaste, true);
      const info = await invoke<{ run: number; exit_code: number | null }>("session_attach", {
        id: sessionId,
        viewer,
        onOutput: channel,
      });
      if (disposed) {
        void invoke("session_detach", { id: sessionId, viewer });
        return;
      }
      if (info.exit_code !== null) onExited?.(info.run, info.exit_code);
      observer = new ResizeObserver(scheduleFit);
      observer.observe(el);
      refit();
      const pane = el.closest<HTMLElement>("[data-pane]");
      if (focused.current && pane) landFocus(pane, true);
    };
    start().catch((error) => report(`터미널 연결 실패: ${error}`));

    return () => {
      disposed = true;
      window.removeEventListener("lmux-theme", onTheme);
      stopPrefs?.();
      if (onPaste) el.removeEventListener("paste", onPaste, true);
      observer?.disconnect();
      stopRelease?.();
      cancelAnimationFrame(frame);
      void invoke("session_detach", { id: sessionId, viewer });
      term.dispose();
    };
    // onExited가 바뀌어도 터미널을 다시 만들지 않는다.
  }, [sessionId, run, osBuild, attempt]);

  return (
    <div className="term-box">
      <div className="term-host" ref={host} />
      {(notice ?? resizeNotice) && (
        <div className="term-notice" role="alert">
          {notice ?? resizeNotice}
        </div>
      )}
    </div>
  );
}
