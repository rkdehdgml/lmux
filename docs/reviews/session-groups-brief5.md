# 세션 묶음 교차검증 5차 (읽기 전용: 파일 수정·git·테스트 실행 금지)

"늦은 저장 응답이 삭제된 세션을 되살림"을 상태 개정 번호로 고쳤다. 아래만 읽고, 해결 여부와 새 높음·중간 문제만 `파일:줄 | 심각도 | 문제 | 재현 | 제안` 한 줄씩. 없으면 "높음·중간 없음". 낮음·취향 금지.

- `src-tauri/src/store.rs`: `State.rev: u64`(`#[serde(default)]`), `Store::change`가 저장 직전에 `rev`를 1 올림(저장 실패면 메모리·번호 그대로). 모든 변경이 `change`를 거치는지 확인할 것.
- `src/api.ts`: `StoredState.rev?`.
- `src/App.tsx` 위쪽: `setState`를 `setRawState`를 감싼 함수로 바꿈. `next.rev < stateRef.current.rev`면 버림, 아니면 `stateRef`와 상태를 함께 갱신. 모든 갱신 지점(`appState` 읽기, 응답 반영, `forget`, 모달 콜백)이 이 함수를 거침.
- 확인할 점: 앱을 다시 열어 `rev`가 파일에서 복원될 때, 백엔드가 `rev`를 올리지 않는 경로(훅·실행 상태 등 `change`를 안 거치는 상태 변경)가 있는지, 그 경우 화면이 새 상태를 못 받는 일이 없는지.
