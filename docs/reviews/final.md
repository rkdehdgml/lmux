# Codex 종합 검토 결과 — git_commit 선택 커밋 버그픽스

검토 일시: 2026-11-29
검토 대상: `src-tauri/src/changes.rs` — `git_commit` 함수 및 `restore_staged_after_reset` 헬퍼
검토 도구: Codex (ephemeral read-only) + rust-reviewer 에이전트

---

## 수정 완료 항목

### 높음(High) — 수정함

| # | 항목 | 조치 |
|---|------|------|
| H1 | **REVERT_HEAD 미차단** — `git revert` 충돌 해결 중 선택 커밋이 revert를 완료할 수 있었음 | `in_progress_ref` 루프에 `"REVERT_HEAD"` 추가. 테스트 `git_commit_errors_during_revert_in_progress` RED→GREEN |
| H2 | **커밋 실패 시 미선택 staged 파일 복원 누락** — `git add` 실패 또는 pre-commit 훅 거부 시 `to_restore` 파일이 언스테이지된 채로 남음 | `restore_staged_after_reset` 헬퍼 추출. `git add` 실패 경로와 `git commit` 실패 경로 모두 호출. 테스트 `git_commit_restores_staged_when_commit_hook_rejects` RED→GREEN |
| H3 | **`--literal-pathspecs` 미적용** — `a[1].txt` 같은 glob 메타문자 파일명이 pathspec으로 처리되어 `a1.txt`도 의도치 않게 커밋 | `git reset HEAD --`, `git add --`, `git restore --staged --`, `git add --`(신규 복원) 모두에 `--literal-pathspecs` 전역 옵션 추가. 테스트 `git_commit_handles_bracket_in_filename` RED→GREEN |

### 중간(Medium) — 수정함

| # | 항목 | 조치 |
|---|------|------|
| M-rv1 | **`is_empty` 가드 비대칭** — 성공 경로에만 `if !to_restore.is_empty()` 가드가 있어 에러 경로와 비대칭 | 성공 경로의 가드 제거. `restore_staged_after_reset` 내부에서 이미 처리되므로 외부 가드 불필요. 세 경로 모두 무조건 호출로 통일 |

---

## 수정 안 함(이유)

### 높음(High) — 수정 안 함

| # | 항목 | 이유 |
|---|------|------|
| H4 | **추적 파일의 staged 변경이 사라짐** — `git reset HEAD` + `git restore --staged`가 HEAD 버전으로 복원하므로 미선택 파일의 staged 변경(v1→v2)이 v1으로 초기화됨 | `GIT_INDEX_FILE` 임시 인덱스 또는 `git update-index --cacheinfo`로 blob sha를 직접 복원해야 함. 단일 태스크 범위를 초과하는 복잡도. 별도 태스크로 추적 |
| H-rv1 | **`cat-file`에 `--literal-pathspecs` 미적용** (rust-reviewer 지적) | `git cat-file -e HEAD:{f}`의 `HEAD:{f}`는 pathspec이 아닌 `<tree-ish>:<path>` object 명세 형식임. `--literal-pathspecs`는 pathspec 처리에만 적용되므로 이 명령에는 불필요 |
| H-rv2 | **커밋 성공 후 복원 실패가 사일런트하게 무시됨** (rust-reviewer 지적) | 커밋 성공 후 UI가 `git status`를 재조회해 staged 상태를 갱신하므로 복원 실패 시 사용자가 UI를 통해 확인 가능. best-effort 처리 유지 |

### 중간(Medium) — 수정 안 함

| # | 항목 | 이유 |
|---|------|------|
| M1 | **복원 실패가 호출자에게 전달되지 않음** (Codex 지적) | H-rv2와 동일 이유 |
| M2 | **`cat-file -e HEAD:<path>` 분류 불완전** | H4 해결 시 분류 자체가 불필요해짐. H4와 함께 처리 |
| M3 | **동시 작업 경쟁 조건** | Lmux는 단일 사용자 앱으로 복수 에이전트가 동시에 같은 저장소에 커밋하는 케이스가 UI 설계상 발생하지 않음 |
| M-rv2 | **`partition`에서 N번 프로세스 실행 성능** (rust-reviewer 지적) | `git cat-file --batch` 사용으로 개선 가능하지만 복잡도 증가. 현재 실제 사용에서 대규모 staged 파일 커밋은 드물어 성능 문제 미발생 |
| M-rv3 | **`git add` 비원자성** (rust-reviewer 지적) | 선택 파일 중 일부 성공 후 에러 시 부분 staged 가능. M2(staged 변경 보존)와 함께 H4 태스크에서 처리 |

### 낮음(Low) — 수정 안 함

| # | 항목 | 이유 |
|---|------|------|
| L1 | `.output()` 오류를 `false`로 삼킴 | git 실행 불가 시 이후 커밋도 실패하므로 추가 전파 불필요 |
| L2 | 성공 경로 `if !to_restore.is_empty()` 가드 중복 | **수정 완료** (Medium #M-rv1 처리) |
| L3 | `reset_out` 실패 시 복원 불필요 | 현재 동작이 올바름 |
| L-rv1 | `HEAD:{f}` 경로 내 개행 문자 미검증 | NUL-구분 `git diff --cached -z` 출력에서 왔으므로 개행 포함 불가. 추가 검증 불필요 |
| L-rv2 | `Vec<&String>` → `Vec<&str>` 관용적 개선 | 동작에 영향 없음. 현재 코드 유지 |

---

## 최종 테스트 결과

| 항목 | 결과 |
|------|------|
| Rust 단위 테스트 (`cargo test --lib`) | **169/169 통과** |
| 프론트엔드 Vitest (`npm test -- --run`) | **77/77 통과** |
| 신규: `git_commit_errors_during_revert_in_progress` | 통과 |
| 신규: `git_commit_restores_staged_when_commit_hook_rejects` | 통과 |
| 신규: `git_commit_handles_bracket_in_filename` | 통과 |

---

## 변경된 파일

- `src-tauri/src/changes.rs`
  - `restore_staged_after_reset` 헬퍼 함수 추가
  - `git_commit`: `REVERT_HEAD` 차단, `--literal-pathspecs` 전역 옵션, 에러 경로 복원 호출, 성공 경로 is_empty 가드 제거

---

## 미결 과제 (별도 태스크)

1. **staged 변경 완전 보존** — `git update-index --cacheinfo` 또는 `GIT_INDEX_FILE` 임시 인덱스로 미선택 파일의 staged 변경을 그대로 보존
2. **UI 경고** — `ChangesPanel.tsx`에 "미선택 staged 변경은 보존되지 않습니다" 경고 추가
