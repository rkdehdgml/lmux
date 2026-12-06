import type { ClaudeSwitchInfo } from "./api";

/** 세션의 위치 키: WSL 셸이면 셸 id 전체, 아니면 "default"(Windows). */
export const scopeOf = (shell: string) => (shell.startsWith("wsl:") ? shell : "default");

/** 그 위치의 현재 로그인(없으면 null)과 고를 수 있는 다른 계정들(소문자, 현재 계정 제외). */
export function accountChoices(infos: ClaudeSwitchInfo[], shell: string) {
  const info = infos.find((i) => i.scope === scopeOf(shell));
  const current = info?.current?.toLowerCase() ?? null;
  const options = (info?.saved ?? []).map((e) => e.toLowerCase()).filter((e) => e !== current);
  return { current, options };
}

export const defaultLabel = (current: string | null) => (current ? `기본 계정(${current})` : "기본 계정");
export const chipText = (account: string) => account.split("@")[0];
