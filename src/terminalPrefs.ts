import { useSyncExternalStore } from "react";
import { type AppSettings, DEFAULT_SETTINGS } from "./api";
import type { TerminalPrefs } from "./fonts";

/** 터미널 모양 설정. 저장한 설정을 읽어 오거나 설정 화면에서 저장하면 바뀌고, 열려 있는 터미널이 바로 따른다. */
let prefs: TerminalPrefs = pick(DEFAULT_SETTINGS);
const listeners = new Set<() => void>();

function pick(s: AppSettings): TerminalPrefs {
  return {
    terminalFont: s.terminalFont,
    terminalFontSize: s.terminalFontSize,
    terminalLineHeight: s.terminalLineHeight,
    cursorShape: s.cursorShape,
  };
}

export const getTerminalPrefs = () => prefs;

/** 계정 사용량 갱신 주기(초). 저장한 설정을 따라 화면의 카운트다운과 선택값이 바뀐다. */
let refreshSecs = DEFAULT_SETTINGS.usageRefreshSecs;

export function setTerminalPrefs(settings: AppSettings): void {
  if (settings.usageRefreshSecs !== refreshSecs) {
    refreshSecs = settings.usageRefreshSecs;
    listeners.forEach((l) => l());
  }
  const next = pick(settings);
  if ((Object.keys(next) as (keyof TerminalPrefs)[]).every((k) => next[k] === prefs[k])) return;
  prefs = next;
  listeners.forEach((l) => l());
}

export function subscribeTerminalPrefs(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export const useRefreshSecs = () => useSyncExternalStore(subscribeTerminalPrefs, () => refreshSecs);

export const useTerminalPrefs = () => useSyncExternalStore(subscribeTerminalPrefs, getTerminalPrefs);
