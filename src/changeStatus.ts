import type { ChangedFile } from "./api";

const WORDS: Record<string, [word: string, tone: string]> = {
  M: ["수정", "mod"],
  R: ["바꿈", "mod"],
  "~": ["종류 바뀜", "mod"],
  A: ["추가", "add"],
  "?": ["새 파일", "add"],
  D: ["삭제", "del"],
  "!": ["없어짐", "del"],
  C: ["충돌", "warn"],
};

/** 목록 오른쪽에 적는 말과 색. */
export function statusOf(f: ChangedFile): { word: string; tone: string } {
  if (f.propOnly) return { word: "속성", tone: "mod" };
  if (f.isDir && f.status === "?") return { word: "새 폴더", tone: "add" };
  const [word, tone] = WORDS[f.status] ?? [f.status, ""];
  return { word, tone };
}
