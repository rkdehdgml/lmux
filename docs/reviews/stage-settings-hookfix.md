# Codex 교차검증 — 훅 파일 버그 + 저장 피드백

**날짜:** 2026-11-29  
**검토 대상:** `src-tauri/src/workspace.rs`, `src/SettingsPanel.tsx`, `src/SettingsPanel.test.tsx`, `src/styles.css`  
**결과:** ✅ 통과 (높음·중간 항목 없음)

## 변경 1: 훅 설정 파일 조기 삭제 버그 (workspace.rs)

**원인:** `launched()` → `forget()` → `remove_hook_settings()` 호출로 세션 시작 직후 훅 JSON 파일 삭제.  
Claude Code가 `--settings s2.json` 읽으려 할 때 파일 없어 `Settings file not found` 에러.

**수정:** `launched()`는 `prompts.remove(id)`만 실행. 훅 파일·토큰은 `forget()`(명시적 삭제) 또는 앱 종료 시에만 제거.

| 항목 | 결과 |
|------|------|
| 훅 파일·토큰 유지 | ✅ 통과. `workspace.rs:87`, `:127` |
| 새 테스트 `launched_keeps_hook_settings_file_alive` | ✅ cargo test 10/10 통과 |

## 변경 2: 설정 저장 완료 피드백 (SettingsPanel.tsx + styles.css)

**수정:**
- `saved` state + `savedTimer` ref 추가
- 저장 성공 시 버튼 "저장됨 ✓" + `saved-ok` 클래스 2초 표시 (초록 `#1A7A45` + 팝 애니메이션)
- `handleSave` 시작 시 `setSaved(false)` → 재저장 실패 후 이전 표시 초기화
- `useEffect` 반환부에서 `clearTimeout(savedTimer.current)` 언마운트 클린업

| 항목 | 결과 |
|------|------|
| 재저장 실패 시 이전 "저장됨 ✓" 초기화 | ✅ 통과. `SettingsPanel.tsx:54` |
| 색상 대비 `#1A7A45` / 흰 텍스트 | ✅ 약 5.37:1 — WCAG AA 충족 |
| 낮음: 모달 닫힌 뒤 비동기 성공 시 타이머 | 낮음 (다음 모달에 영향 없음) |
| vitest 3/3 | ✅ 통과 |

## 수정 사항

중간 항목 1건 수정 후 재검증 → 통과.
