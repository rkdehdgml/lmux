# Lmux 문서 목차

처음이면 `handoff.md` → `decisions.md` 순서로 읽는다. 규칙은 저장소 루트의 `CLAUDE.md`.

| 문서 | 내용 |
|---|---|
| [spec.md](spec.md) | 원본 지시문. 다른 문서와 다르면 이것이 우선 |
| [handoff.md](handoff.md) | 인수인계. **지금 상태 하나만** 둔다 |
| [decisions.md](decisions.md) | 결정 D1~와 이유 |
| [progress.md](progress.md) | 단계·작업별 기록(한 일, 바뀐 파일, 검증, 남은 문제) |
| [tooling.md](tooling.md) | 작업에 쓰는 스킬·플러그인·프로그램 |
| [archive/handoff-history.md](archive/handoff-history.md) | 지난 인수인계 원문(2026-11-30~12-06) |
| `reviews/` | 단계·작업별 Codex 교차검증 결과(`*.md`). `*-brief.md`는 위임문, `*.json`·`*.png`는 원자료 |
| `mockups/` | 화면 시안(`*.dc.html`). 디자인은 이것을 따른다 |
| `superpowers/` | 설계(`specs/`)·구현 계획(`plans/`)·메모(`notes/`) |

Obsidian으로 볼 때는 `docs/` 폴더만 vault로 연다. 설정 폴더 `.obsidian/`은 git에 넣지 않는다.
