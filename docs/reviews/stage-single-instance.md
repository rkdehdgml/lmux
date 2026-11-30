# Codex 교차검증 — 단일 인스턴스 & 훅 파일 보호

**날짜:** 2026-11-29  
**검토 대상:** `src-tauri/Cargo.toml`, `src-tauri/src/lib.rs`, `src-tauri/src/workspace.rs`, `src-tauri/src/store.rs`  
**결과:** ✅ 통과 (높음·중간 항목 없음)

## 문제

사용자가 Lmux를 열 때 "다른 Lmux 창에서 사용 중이에요. 그 창에서 세션을 열어 주세요" 에러 발생.  
트레이에 남은 이전 인스턴스(또는 개발 서버)가 `state.lock`을 보유 중일 때 새 인스턴스의 모든 세션 시작이 차단되는 현상.

## 수정 1: tauri-plugin-single-instance 추가

`Cargo.toml`에 `tauri-plugin-single-instance = "2"` 추가.  
`lib.rs::run()`에 플러그인 등록 — 두 번째 인스턴스 시작 시 첫 번째 창을 show/unminimize/set_focus.

| 항목 | 결과 |
|------|------|
| cargo check v2.5.5 | ✅ 통과 |
| 두 번째 인스턴스 차단 | ✅ Windows 뮤텍스로 프로세스 레벨에서 차단 |

## 수정 2: Store::owns_lock() 메서드 추가

`used_elsewhere()`는 Windows SHARING_VIOLATION만 감지.  
권한 오류 등 다른 이유로 잠금 실패 시 `owns_lock() == false`이지만 `used_elsewhere() == false`.  
`owns_lock() = self._lock.is_some()`으로 실제 잠금 소유 여부를 정확히 판단.

## 수정 3: 훅 파일 보호 (높음 3건 → 0건)

| 경로 | 이전 | 이후 | 심각도 |
|------|------|------|--------|
| `Workspace::open()` 시작 시 정리 | 무조건 `remove_all` | `owns_lock()` guard | 높음 → 수정 |
| `session_start()` 훅 파일 쓰기 | `!used_elsewhere()` | `owns_lock()` | 높음 → 수정 |
| `RunEvent::Exit` 종료 시 정리 | 무조건 `remove_all` | `owns_lock()` guard | 높음 → 수정 |

## 테스트

- cargo test workspace: 11/11 통과 (기존 10 + 신규 1)
- 신규: `second_instance_does_not_purge_first_instance_hooks`
  - 첫 번째 인스턴스 열기 → 훅 파일 생성 → 두 번째 인스턴스 열기 → 파일 여전히 존재 확인
  - `owns_lock()` / `used_elsewhere()` 값 검증

## 기존 제약 (수정 안 함)

LMUX_DATA_DIR로 데이터 디렉터리를 분리해도 single-instance 플러그인이 앱 식별자를 기준으로 동작하므로, 설치 앱이 실행 중이면 E2E 개발 빌드도 차단될 수 있음. 개발/검증 빌드에 별도 앱 식별자가 필요한 경우 `tauri.conf.json`에서 분리 필요.
