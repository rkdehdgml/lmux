# 버그 수정 Codex 검토 — PTY 세션에서 claude 명령 못 찾는 문제

## 버그 배경

설치된 Lmux에서 PTY 세션(PowerShell 7)이 `claude` 명령을 실행하면:
```
'claude' 용어는 cmdlet, 함수, 스크립트 파일 또는 실행 프로그램의 이름으로 인식되지 않습니다.
```
오류 발생. claude.exe는 WinGet 패키지 경로에 설치돼 있고 machine-level PATH에는 있지만
PTY 자식 프로세스(pwsh.exe)에 전달되지 않았음.

## 수정 범위

`src-tauri/src/shell.rs`만 수정.

- `extra_agent_dirs()` 함수 추가: WinGet(사용자/시스템 범위), `%USERPROFILE%\.local\bin`, npm global 순으로 claude.exe/cmd 위치 탐색
- `prepare_env()` 수정: 발견된 디렉터리를 PTY 자식의 PATH 앞에 주입

## Codex 검토 결과 (4회 반복)

| 라운드 | 주요 발견 | 조치 |
|--------|-----------|------|
| 1 | 접두어 `Anthropic.ClaudeCode` 뒤 `_` 없음(오탐 위험), 시스템 범위 WinGet 위치 누락 | 수정: `Anthropic.ClaudeCode_`, `%ProgramFiles%\WinGet\Packages` 추가 |
| 2 | `%USERPROFILE%\.local\bin` 누락, 복수 후보 선택 순서 미정 | 수정: `.local\bin` 추가, `sort()+next_back()`으로 일관 선택 |
| 3 | 버전 선택 근거 불명확(주석 없음) | 수정: sort가 버전이 아닌 소스 중복 제거임을 주석으로 명시 |
| 4 | 주석 충돌(낮음) — **통과** | 수정: 상충 주석 제거 |

## 판정

**PASS** (4회 완료). 높음·중간 항목 없음.

## 테스트

`cargo test --lib` → 160 passed; 0 failed (전 라운드 공통)
