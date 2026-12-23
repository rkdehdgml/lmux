const HANGUL_FIRST = 0xac00;
const HANGUL_LAST = 0xd7a3;
const FINAL_COUNT = 28;
/** 읽을 때 받침으로 끝나는 숫자(영·일·삼·육·칠·팔). */
const DIGITS_WITH_FINAL = "013678";

/** 낱말 끝소리에 맞는 조사. 소리를 알 수 없으면(영문 등) `을(를)`처럼 둘 다 적는다. */
export function josa(word: string, withFinal: string, withoutFinal: string): string {
  const last = word.match(/[\p{L}\p{N}](?=[^\p{L}\p{N}]*$)/u)?.[0] ?? "";
  if (/^\d$/.test(last)) return DIGITS_WITH_FINAL.includes(last) ? withFinal : withoutFinal;
  const code = last.charCodeAt(0);
  if (code >= HANGUL_FIRST && code <= HANGUL_LAST) return (code - HANGUL_FIRST) % FINAL_COUNT ? withFinal : withoutFinal;
  return `${withFinal}(${withoutFinal})`;
}
