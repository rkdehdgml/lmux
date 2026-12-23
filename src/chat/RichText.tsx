import { Fragment } from "react";
import type { Bot } from "./api";
import { splitMentions } from "./rules";

type Props = { text: string; bots: Bot[] };

const INLINE = /(`[^`\n]+`|\*\*[^*\n]+\*\*)/;

function Line({ text, bots }: Props) {
  return text.split(INLINE).map((part, i) => {
    // 같은 글을 다시 나누면 늘 같은 순서라 자리 번호를 열쇠로 쓴다.
    if (part.length > 2 && part.startsWith("`")) return <code key={i}>{part.slice(1, -1)}</code>;
    if (part.length > 4 && part.startsWith("**")) return <strong key={i}>{part.slice(2, -2)}</strong>;
    return (
      <Fragment key={i}>
        {splitMentions(part, bots).map((p, k) => (p.bot || p.all ? <span key={k} className="chat-at">{p.text}</span> : <Fragment key={k}>{p.text}</Fragment>))}
      </Fragment>
    );
  });
}

/** 봇의 답: 코드 상자, `코드`, **굵게**, @이름만 알아본다. HTML은 글자로만 보인다. */
export function RichText({ text, bots }: Props) {
  return (
    <div className="chat-bub">
      {text.split(/^```/m).map((part, i) =>
        i % 2 ? (
          <pre key={i} className="chat-code" tabIndex={0}>{part.replace(/^[^\n]*\n/, "").replace(/\n$/, "")}</pre>
        ) : (
          part && <Line key={i} text={i ? part.replace(/^\n/, "") : part.replace(/\n$/, "")} bots={bots} />
        ),
      )}
    </div>
  );
}
