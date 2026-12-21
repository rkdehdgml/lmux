import type { ReactNode } from "react";

/** 위키링크 `[[노트|별칭#제목]]`의 노트 이름 부분. */
export const linkTarget = (inner: string) => inner.split("|")[0].split("#")[0].trim();

/** 아주 작은 마크다운 표시: 제목·목록·문단·위키링크. HTML은 만들지 않고 React 노드로 그려 주입 위험이 없다. */
export function renderNote(body: string, onLink: (link: string) => void): ReactNode[] {
  const inline = (text: string, key: string): ReactNode[] =>
    text.split(/(\[\[.+?\]\])/g).map((part, i) => {
      const m = /^\[\[(.+?)\]\]$/.exec(part);
      if (!m) return part;
      const label = m[1].includes("|") ? m[1].split("|").slice(1).join("|") : m[1];
      return (
        <button type="button" className="ob-wl" key={`${key}${i}`} onClick={() => onLink(m[1])}>
          {label}
        </button>
      );
    });
  return body.split("\n").map((line, i) => {
    if (line.startsWith("## ")) return <h2 key={i}>{inline(line.slice(3), `h${i}`)}</h2>;
    if (line.startsWith("# ")) return <h1 key={i}>{inline(line.slice(2), `h${i}`)}</h1>;
    if (/^\s*[-*] /.test(line)) return <li key={i}>{inline(line.replace(/^\s*[-*] /, ""), `l${i}`)}</li>;
    return line.trim() ? <p key={i}>{inline(line, `p${i}`)}</p> : <br key={i} />;
  });
}
