# 교차검증 35차 (읽기 전용)
**어떤 파일도 수정하지 마라**. 한국어. 작업 폴더 `/mnt/d/dev/lmux`. 표 없이 글로, 전체 25줄 이내(화면이 잘리지 않게).
A. 34차 수정 확인(`src-tauri/src/control/`)
- 높음: `state.rs` `claude_input_is_empty` — 중단된 세션은 마지막 `❯` 줄에 글자가 없고 바로 아래가 구분선일 때만 보낸다(중단 표시에 기대지 않음).
- 중간: `delegate.rs` `interrupt_marks` — 중단 때의 작업 표식이 감시의 `mark`보다 크면 새 지시를 받은 뒤라도 `Fired::Interrupted`.
B. 새 수정: 설정·계정·변경 사항 창이나 홈이 덮고 있을 때 Alt+1~3이 가려진 세션에 승인을 보내던 결함. `src/keys.ts` `shortcutCovered`, `src/App.tsx` onKey(승인 키는 삼키고, 홈에서 세션 이동은 홈을 닫음).
C. `docs/design/orca-uiux-analysis.md`: 2절의 Lmux 근거(파일:줄) 중 틀린 것, 권장안(B안)의 약점이나 빠진 위험만.
답: A·B는 해결 여부와 새 높음·중간만. C는 틀린 근거와 중요한 약점만. 마지막 줄 "A·B 높음·중간 개수 / C 틀린 근거 개수".
