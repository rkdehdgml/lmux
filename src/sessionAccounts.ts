import type { ClaudeSwitchInfo } from "./api";

/** 세션의 위치 키: WSL 셸이면 셸 id 전체, 아니면 "default"(Windows). */
export const scopeOf = (shell: string) => (shell.startsWith("wsl:") ? shell : "default");

/** 그 위치의 현재 로그인(없으면 null)과 고정할 수 있는 등록 계정들(소문자, 현재 로그인도 포함).
 * "기본 계정"은 기본 로그인을 따라가고, 계정을 고르면 기본 로그인이 바뀌어도 그 계정으로 고정된다. */
export function accountChoices(infos: ClaudeSwitchInfo[], shell: string) {
  const info = infos.find((i) => i.scope === scopeOf(shell));
  const current = info?.current?.toLowerCase() ?? null;
  const options = [...new Set((info?.saved ?? []).map((e) => e.toLowerCase()))];
  // 고를 다른 계정이 없으면 선택 칸을 보이지 않는다(현재 로그인 하나뿐이면 고정할 이유가 거의 없다).
  return { current, options, hasOther: options.some((e) => e !== current) };
}

export const defaultLabel = (current: string | null) =>
  current ? `기본 계정 따라가기(지금 ${current})` : "기본 계정 따라가기";
/** 고정 선택지 글자: 지금 기본 로그인과 같은 계정은 고정이라는 것을 밝힌다. */
export const optionLabel = (email: string, current: string | null) =>
  email === current ? `${email} 고정(지금 기본 로그인)` : email;
export const chipText = (account: string) => account.split("@")[0];
