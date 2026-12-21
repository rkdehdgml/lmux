# 독립 조사 (읽기 전용, 파일 수정 금지) — 워크플로를 에이전트에 전달하는 방법
한국어, 근거 URL 포함, 확인 못 한 것은 '미확인'. 웹 검색이 가능하면 하고, 안 되면 로컬 `codex --help`·`claude --help` 출력과 알고 있는 것을 구분해 적어라.
배경: Lmux(`/mnt/d/dev/lmux`)는 워크플로(단계별 담당 Claude/Codex·모델·스킬·지침서·handoff)를 지금 **첫 프롬프트(시작 인자)**로 길게 넣는다(`src/workflowLaunch.ts` `firstPromptInfo`). 문제: 토큰 낭비, 사용자 메시지라서 에이전트가 바로 작업으로 착각(예: lmuxctl 찾으려 `find /`). 사용자 프로젝트 파일은 절대 수정하면 안 된다. Claude 훅은 이미 `--settings`로 주입한다(`src-tauri/src/agent.rs` 참고).
질문: (1) Claude Code·Codex CLI 각각, 프로젝트 파일을 건드리지 않고 시스템 프롬프트/훅/규칙/슬래시 명령/MCP로 워크플로를 주입하는 방법(현재 버전 기준 플래그·설정 이름), (2) 다른 멀티 에이전트 도구(Conductor, Crystal, Claude Squad, Vibe Kanban, Cline/Roo Orchestrator, Windsurf Workflows, Kiro, claude-flow, BMAD, Task Master 등)가 쓰는 방식, (3) Lmux에 맞는 추천 1~2안과 위험.
답: 짧은 표 + 추천 + 마지막 줄 "조사 한계".
