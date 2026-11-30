#!/usr/bin/env bash
# docs/tooling.md의 스킬·플러그인·도구가 설치돼 있는지 점검한다. Git Bash에서 실행.
#   bash scripts/check-tooling.sh                    점검만(아무것도 바꾸지 않음)
#   bash scripts/check-tooling.sh --install          빠진 "필수" 플러그인·스킬을 설치
#   bash scripts/check-tooling.sh --install-optional "있으면 좋은 것"까지 설치
# 설치는 사용자가 확인한 뒤에만 실행한다(사용자 전역 규칙). 설치한 플러그인은 Claude Code를 다시 시작해야 적용된다.
# 프로그램(Codex CLI, agent-browser, Orca)은 자동 설치하지 않고 명령만 알려 준다.
set -u
MODE=check
[[ ${1:-} == --install ]] && MODE=required
[[ ${1:-} == --install-optional ]] && MODE=optional
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CLAUDE_HOME="${CLAUDE_HOME:-$HOME/.claude}"
MISSING=0

if ! command -v claude >/dev/null 2>&1; then
  echo "✗ claude(Claude Code CLI)가 없어요. 먼저 설치하세요: https://docs.claude.com/claude-code"
  exit 2
fi
PLUGINS="$(claude plugin list 2>/dev/null)"
MARKETS="$(claude plugin marketplace list 2>/dev/null)"

ok()   { echo "  ✔ $1"; }
miss() { echo "  ✗ $1  → $2"; MISSING=$((MISSING + 1)); }

# 마켓플레이스 이름 → 추가 명령의 저장소
market_repo() {
  case "$1" in
    claude-plugins-official) echo "anthropics/claude-plugins-official" ;;
    ponytail) echo "DietrichGebert/ponytail" ;;
    openai-codex) echo "openai/codex-plugin-cc" ;;
  esac
}

plugin() { # 이름@마켓 필수|선택 용도
  local id="$1" tier="$2" why="$3" market="${1#*@}"
  if grep -q "❯ $id\$" <<<"$PLUGINS"; then ok "$id ($why)"; return; fi
  miss "$id ($why)" "claude plugin install $id"
  if [[ $MODE == required && $tier == 필수 ]] || [[ $MODE == optional ]]; then
    if ! grep -q "❯ $market\$" <<<"$MARKETS"; then
      local repo; repo="$(market_repo "$market")"
      [[ -n $repo ]] && claude plugin marketplace add "$repo"
    fi
    claude plugin install "$id" && echo "    → 설치함. Claude Code를 다시 시작하세요"
  fi
}

echo "== 플러그인"
plugin superpowers@claude-plugins-official 필수 "작업 방식 스킬 모음"
plugin mattpocock-skills@claude-plugins-official 선택 "grilling·설계 점검"
plugin ponytail@ponytail 선택 "작은 변경·짧은 보고"
plugin rust-analyzer-lsp@claude-plugins-official 선택 "Rust 코드 탐색"
plugin codex@openai-codex 선택 "Codex 연동(필수 아님)"

echo "== 스킬"
SKILL_SRC="$ROOT/tooling/skills/codex-crosscheck"
if [[ -f "$CLAUDE_HOME/skills/codex-crosscheck/SKILL.md" ]]; then
  ok "codex-crosscheck (Codex 교차검증)"
else
  miss "codex-crosscheck" "cp -r tooling/skills/codex-crosscheck \"$CLAUDE_HOME/skills/\""
  if [[ $MODE != check ]]; then
    if [[ -f "$SKILL_SRC/SKILL.md" ]]; then
      mkdir -p "$CLAUDE_HOME/skills" && cp -r "$SKILL_SRC" "$CLAUDE_HOME/skills/" && echo "    → 복사함"
    else
      echo "    ! 저장소에 $SKILL_SRC 가 없어 복사하지 못했어요"
    fi
  fi
fi

echo "== 프로그램 (자동 설치 안 함)"
tool() { # 명령 설명 설치안내
  if command -v "$1" >/dev/null 2>&1; then ok "$1 ($2)"; else miss "$1 ($2)" "$3"; fi
}
tool node "빌드·테스트" "https://nodejs.org (24 권장)"
tool cargo "Rust 빌드" "https://rustup.rs (MSVC 툴체인 + VS Build Tools)"
tool python "scripts/file-hashes.py" "https://www.python.org"
tool agent-browser "실제 앱 확인 스크립트(scripts/e2e)" "npm install -g agent-browser  (이후 agent-browser skills get core)"
tool codex "Codex CLI 교차검증" "npm install -g @openai/codex  (이후 codex login)"
tool orca "Orca 앱(열어 둔 Codex 세션 조작)" "Orca 앱을 설치하고 이 폴더를 열기"

CV="$(claude --version 2>/dev/null | grep -oE '[0-9]+\.[0-9]+' | head -1)"
if [[ -n $CV ]] && awk "BEGIN{exit !($CV >= 2.1)}"; then ok "Claude Code $CV (--settings 지원은 2.1 이상)"; else miss "Claude Code 버전($CV)" "claude update"; fi

echo
if [[ $MISSING -eq 0 ]]; then echo "모두 설치돼 있어요."; else
  echo "빠진 항목 $MISSING개."
  [[ $MODE == check ]] && echo "필수 항목을 설치하려면: bash scripts/check-tooling.sh --install   (선택까지: --install-optional)"
fi
exit 0
