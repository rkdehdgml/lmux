/** 비교 화면의 한쪽 줄. */
export type Side = { no: number; text: string };
/** 좌우 한 줄. `gap`은 담지 않은 부분이 있다는 표시다. */
export type Row = { kind: "same" | "mod" | "del" | "add" | "gap"; left?: Side; right?: Side };
export type Block = { kind: "mod" | "del" | "add"; at: number; n: number };
export type SideBySide = {
  rows: Row[];
  /** 이어진 같은 종류의 차이. `at`은 시작하는 줄(rows의 순서), `n`은 줄 수. */
  blocks: Block[];
};

const HUNK = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/;

/** 통합 diff를 좌우로 줄 맞춘 목록으로 바꾼다. 줄 수는 머리글(`@@`)을 믿어, `---`로 시작하는 본문을 머리글로 잘못 읽지 않는다. */
export function sideBySide(diff: string): SideBySide {
  const rows: Row[] = [];
  const blocks: Block[] = [];
  let dels: Side[] = [];
  let adds: Side[] = [];
  const flush = () => {
    const n = Math.max(dels.length, adds.length);
    for (let i = 0; i < n; i++) {
      const [left, right] = [dels[i], adds[i]];
      const kind = left && right ? "mod" : left ? "del" : "add";
      if (i > 0 && blocks[blocks.length - 1].kind === kind) blocks[blocks.length - 1].n++;
      else blocks.push({ kind, at: rows.length, n: 1 });
      rows.push({ kind, left, right });
    }
    dels = [];
    adds = [];
  };
  let [oldNo, newNo, oldLeft, newLeft] = [1, 1, 0, 0];
  for (const raw of diff.split("\n")) {
    if (oldLeft <= 0 && newLeft <= 0) {
      const h = HUNK.exec(raw);
      if (!h) continue;
      flush();
      oldLeft = Number(h[2] ?? 1);
      newLeft = Number(h[4] ?? 1);
      // 길이가 0이면 시작 번호는 바로 앞 줄을 가리킨다.
      const [nextOld, nextNew] = [Number(h[1]) + (oldLeft ? 0 : 1), Number(h[3]) + (newLeft ? 0 : 1)];
      if (nextOld > oldNo || nextNew > newNo) rows.push({ kind: "gap" });
      [oldNo, newNo] = [nextOld, nextNew];
      continue;
    }
    const text = raw.slice(1).replace(/\r$/, "");
    if (raw[0] === "-") {
      dels.push({ no: oldNo++, text });
      oldLeft--;
    } else if (raw[0] === "+") {
      adds.push({ no: newNo++, text });
      newLeft--;
    } else if (raw[0] === " " || raw === "" || raw === "\r") {
      // git 설정(diff.suppressBlankEmpty)에 따라 빈 줄은 앞 공백 없이 온다.
      flush();
      rows.push({ kind: "same", left: { no: oldNo++, text }, right: { no: newNo++, text } });
      oldLeft--;
      newLeft--;
    }
  }
  flush();
  return { rows, blocks };
}

/** 고친 줄에서 달라진 가운데 부분의 [시작, 왼쪽 끝, 오른쪽 끝]. 겹치는 곳이 거의 없으면 줄 전체가 바뀐 것으로 본다. */
export function changedPart(a: string, b: string): [number, number, number] | undefined {
  const max = Math.min(a.length, b.length);
  let start = 0;
  while (start < max && a[start] === b[start]) start++;
  let end = 0;
  while (end < max - start && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
  const shared = (a.slice(0, start) + a.slice(a.length - end)).trim().length;
  if (shared * 3 < Math.max(a.trim().length, b.trim().length)) return undefined;
  return [start, a.length - end, b.length - end];
}

const DOCS = new Set(
  ("hwp hwpx hwt doc docx docm dot dotx xls xlsx xlsm xlsb xlt xltx ppt pptx pptm pps ppsx odt ods odp pdf rtf " +
    "png jpg jpeg gif bmp ico webp tif tiff psd ai mp3 mp4 avi mov wav zip 7z rar gz tar jar war ear class dll exe so " +
    "woff woff2 ttf otf eot db sqlite").split(" "),
);

/** 한글·엑셀 같은 문서와 이미지·압축 파일은 줄로 비교할 소스가 아니다. */
export function isSource(path: string): boolean {
  const name = path.split(/[\\/]/).pop() ?? "";
  const dot = name.lastIndexOf(".");
  return dot < 0 || !DOCS.has(name.slice(dot + 1).toLowerCase());
}
