# 세션 묶음 교차검증 4차 (읽기 전용: 파일 수정·git·테스트 실행 금지)

3차 지적 2건을 고쳤다. `src/App.tsx`의 아래만 읽고, 해결 여부와 고침이 만든 새 높음·중간 문제만 `파일:줄 | 심각도 | 문제 | 재현 | 제안` 한 줄씩. 없으면 "높음·중간 없음". 낮음·취향 금지.

1. `forget`이 `stateRef.current = next`를 바로 갱신(다음 끌어놓기가 삭제 전 상태를 읽지 않게).
2. 화면 배치 저장 실패 알림이 이미 떠 있는 안내를 덮지 않음: `setNotice((now) => now ?? ...)` (`useEffect` of `view.tree`). 알림은 `useState<string|undefined>`.
