import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";

/** 세션의 다음 지시 대기열. 앱 메모리에만 있어 Lmux를 다시 시작하면 사라진다. */
export type QueueItem = { id: number; text: string };
/** `rev`는 앱이 붙이는 변경 번호(늘어나기만 한다). 더 작은 번호의 응답은 늦게 온 옛 모습이다. */
/** `held`는 잠시 보내지 않는 이유(사람이 입력 중 등). 저절로 풀린다. */
export type QueueView = { items: QueueItem[]; error: string | null; rev: number; held?: string | null };

export const MAX_QUEUE = 5;

type Props = { sessionId: string };

/**
 * 사람이 넣어 두는 다음 지시. 세션이 쉬는 중이 되면 앱이 맨 앞부터 하나씩 보낸다
 * (승인 대기·상태 모름이면 보내지 않는다). 보내다 실패하면 남겨 두고 사유를 보인다.
 */
export default function NextQueue({ sessionId }: Props) {
  const [queue, setQueueState] = useState<QueueView>({ items: [], error: null, rev: -1 });
  const latest = useRef(-1);
  /** 늦게 도착한 옛 응답·이벤트는 버린다. */
  const setQueue = (q: QueueView) => {
    if (q.rev < latest.current) return;
    latest.current = q.rev;
    setQueueState(q);
  };
  const [text, setText] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  /** 넣기 요청이 끝나기 전에는 다시 넣지 않는다(Enter를 두 번 눌러 같은 지시가 둘 생기지 않게). */
  const [adding, setAdding] = useState(false);

  useEffect(() => {
    let alive = true;
    // 구독을 먼저 건 뒤 목록을 읽는다(그 사이 바뀐 것을 놓치지 않게).
    const off = listen<QueueView & { id: string }>("queue-changed", (ev) => {
      if (alive && ev.payload.id === sessionId) setQueue({ items: ev.payload.items, error: ev.payload.error, rev: ev.payload.rev, held: ev.payload.held });
    });
    void off
      .then(() => invoke<QueueView>("queue_list", { id: sessionId }))
      .then((q) => alive && setQueue(q))
      .catch((e) => alive && setProblem(String(e)));
    return () => {
      alive = false;
      void off.then((f) => f());
    };
  }, [sessionId]);

  /** 성공하면 true. 실패하면 사유를 보이고 false. */
  const run = (call: Promise<QueueView>) =>
    call.then((q) => { setQueue(q); setProblem(null); return true; }).catch((e) => { setProblem(String(e)); return false; });

  const add = () => {
    if (adding || !text.trim()) return;
    const sent = text;
    setAdding(true);
    void run(invoke<QueueView>("queue_add", { id: sessionId, text: sent })).then((ok) => {
      // 실패하면 쓴 글을 남기고, 기다리는 동안 고쳐 쓴 글도 지우지 않는다.
      if (ok) setText((now) => (now === sent ? "" : now));
      setAdding(false);
    });
  };

  const full = queue.items.length >= MAX_QUEUE;
  return (
    <div className="queue-row" role="group" aria-label="다음 지시">
      <div className="queue-input">
        <input
          className="input"
          value={text}
          placeholder={full ? `${MAX_QUEUE}개까지 넣을 수 있어요` : "작업이 끝나면 보낼 지시"}
          aria-label="다음 지시 입력"
          disabled={full}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.nativeEvent.isComposing) add();
          }}
        />
        <button className="btn" onClick={add} disabled={full || adding || !text.trim()}>
          넣기
        </button>
      </div>
      {queue.items.length > 0 && (
        <ol className="queue-list">
          {queue.items.map((item, i) => (
            <li key={item.id} className="queue-chip" title={item.text}>
              <span className="queue-chip-text">{item.text}</span>
              <button
                className="queue-chip-x"
                aria-label={`${i + 1}번째 다음 지시 지우기`}
                onClick={() => void run(invoke<QueueView>("queue_remove", { id: sessionId, itemId: item.id }))}
              >
                ×
              </button>
            </li>
          ))}
        </ol>
      )}
      {queue.held && !queue.error && <div className="queue-held">{queue.held}</div>}
      {(queue.error || problem) && (
        <div className="queue-error" role="alert">
          {queue.error ? `멈췄어요: ${queue.error}` : problem}
        </div>
      )}
    </div>
  );
}
