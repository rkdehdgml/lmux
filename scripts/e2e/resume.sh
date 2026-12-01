#!/usr/bin/env bash
# 대화 이어받기 실행 확인: 실제 Claude로 한 번 말하고, 앱을 닫았다 다시 열어 같은 대화가 이어지는지 본다. Git Bash에서 실행.
# 필요: agent-browser, node, `npx tauri build --no-bundle`(또는 build), 로그인된 claude.
# 임시 데이터 폴더·임시 프로젝트·별도 디버그 포트(9335)만 쓴다. 다른 Lmux(사용자가 쓰는 것)는 건드리지 않는다:
# 창은 이 스크립트가 띄운 실행 파일의 PID로만 닫는다.
cd "$(dirname "$0")"
ROOT="$(cd ../.. && pwd)"
export OUT="${OUT:-${TMPDIR:-/tmp}/lmux-e2e}/resume"
rm -rf "$OUT"; mkdir -p "$OUT/data" "$OUT/work"
# 사용자의 Lmux와 겹치지 않게 앱 ID를 바꿔 따로 빌드한 실행 파일(single-instance 때문):
#   CARGO_TARGET_DIR=<임시> npx tauri build --no-bundle --config '{"identifier":"io.github.lmux.e2etest"}'
# 사용자의 Lmux와 겹치지 않도록, 테스트 전용 앱 ID로 따로 빌드한 폴더가 반드시 필요하다.
[[ -n $E2E_TARGET ]] || { echo "E2E_TARGET이 필요해요(테스트 전용 앱 ID 빌드 폴더, 머리말 참고)" >&2; exit 2; }
BUILD="$E2E_TARGET/release"
EXE="$BUILD/Lmux.exe"
[[ -f $EXE ]] || { echo "실행 파일이 없어요: $EXE" >&2; exit 2; }
[[ $(cygpath -w "$EXE") == *"\AppData\Local\Lmux\\"* ]] && { echo "설치된 Lmux는 쓰지 않아요" >&2; exit 2; }
CTL="$(cygpath -w "$BUILD/lmuxctl.exe")"
# 이 확인을 돌리는 Claude의 환경(자식 세션 표시 등)을 물려받으면 안쪽 Claude가 대화를 저장하지 않는다.
CLEAN=$(env | grep -oE '^(CLAUDE[A-Z_]*|AI_AGENT|CODEX_COMPANION[A-Z_]*|LMUX_SESSION_ID|LMUX_CLI)' | sed 's/^/-u /' | tr '
' ' ')
AGENT="${AGENT:-claude}"   # claude 또는 codex
S=lmux-e2e-resume
PORT=9335
WORD="파랑$RANDOM"
ab() { agent-browser --session $S "$@"; }
js() { ab eval "$1"; }
button() { ab find role button click --name "$1" --exact >/dev/null; }
check() { if eval "$2"; then echo "PASS $1"; else echo "FAIL $1"; FAILED=1; fi; }
saved() { node -pe "const s=require(process.argv[1]); $1" "$(cygpath -w "$OUT/data/state.json")"; }
# 사용자의 Lmux가 아니라 이 확인이 띄운 실행 파일의 PID.
mypid() { EXE_WIN="$(cygpath -w "$EXE")" powershell -NoProfile -Command "(Get-Process Lmux -ErrorAction SilentlyContinue | Where-Object { \$_.Path -eq \$env:EXE_WIN } | Select-Object -First 1).Id" | tr -d '
# 같은 실행 파일이 이미 떠 있으면(사용자의 앱일 수 있음) 시작하지 않는다.
[[ -z $(mypid) ]] || { echo "이미 실행 중인 같은 실행 파일이 있어요. 닫지 않고 중단해요" >&2; exit 2; }
'; }
ctl() { env $CLEAN LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" "$CTL" "$@"; }
launch() {
  env $CLEAN LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" \
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$PORT" "$EXE" >"$OUT/app.log" 2>&1 &
  sleep 6
  ab --cdp $PORT snapshot -i >/dev/null
}
close_app() {
  local pid; pid=$(mypid)
  [[ -n $pid ]] || { echo "no test instance"; return 1; }
  # 창만 정중히 닫는다. 안 닫히면 이 PID만 끝낸다.
  powershell -NoProfile -Command "\$p=Get-Process -Id $pid; [void]\$p.CloseMainWindow(); if(-not \$p.WaitForExit(15000)){Stop-Process -Id $pid -Force}"
  sleep 3
}
screen() { ctl screen "$1" --lines 60 2>&1; }
# 터미널 안에 친다. 초점이 터미널일 때만.
type_line() { ab keyboard type "$1" >/dev/null; ab press Enter >/dev/null; sleep 1; }

echo '== 1) 새 프로젝트에 Claude 세션을 만들고 한 번 말한다'
launch
button '프로젝트 추가'; sleep 1
ab fill '#np-path' "$(cygpath -w "$OUT/work")" >/dev/null; sleep 1
button '추가하고 세션 열기'; sleep 1
ab select '#ns-agent' "$AGENT" >/dev/null 2>&1
button '세션 열기'; sleep 8
SID=$(saved "s.sessions[0].id")
echo "session=$SID"
screen "$SID" | tail -15 > "$OUT/first-screen.txt"
# 처음 여는 폴더의 신뢰 확인이 뜨면 기본 선택(예)으로 진행한다.
# 기본 선택이 "No, exit"이므로 아래로 옮겨 "Yes"를 고른다.
if [[ $AGENT == claude ]] && grep -qi "trust" "$OUT/first-screen.txt"; then ab press ArrowDown >/dev/null; ab press Enter >/dev/null; sleep 7; fi
# Codex의 신뢰 확인은 첫 항목("Yes, continue")이 기본 선택이다.
if [[ $AGENT == codex ]] && grep -qi "trust" "$OUT/first-screen.txt"; then ab press Enter >/dev/null; sleep 7; fi
type_line "기억할 단어는 $WORD 이다. ok 한 단어로만 답해."
# Claude는 응답이 끝나야(Stop 훅), Codex는 기록 파일이 생겨야(5초 간격 탐색) 대화 ID가 저장된다.
for _ in $(seq 60); do [[ -n $(saved "s.sessions[0].agentSession||''") ]] && break; sleep 2; done
AGENT_ID=$(saved "s.sessions[0].agentSession||''")
echo "agentSession=$AGENT_ID"
check '대화 ID가 세션 기록에 저장됨' '[[ -n $AGENT_ID ]]'

echo '== 2) 앱을 닫고 다시 연다(세션 복원)'
close_app
check '테스트 인스턴스가 닫힘' '[[ -z $(mypid) ]]'
check '닫은 뒤에도 대화 ID가 남음' '[[ $(saved "s.sessions[0].agentSession||\"\"") == "$AGENT_ID" ]]'
launch
sleep 10
screen "$SID" > "$OUT/after-restart.txt"
check '다시 열면 이전 대화가 화면에 복원됨' 'grep -q "$WORD" "$OUT/after-restart.txt"'

echo '== 3) 이전 대화를 기억하는지 묻는다'
# 이어받은 직후에는 훅 상태를 몰라 lmuxctl send가 거절하므로 화면에 직접 친다.
sleep 3
type_line "내가 기억하라던 단어 뒤에 -확인 을 붙여서 한 줄로만 답해."
for _ in $(seq 20); do screen "$SID" | grep -q "$WORD-확인" && break; sleep 2; done
screen "$SID" > "$OUT/after-ask.txt"
check '이어받은 대화가 단어를 기억함' 'grep -q "$WORD-확인" "$OUT/after-ask.txt"'

close_app
echo "결과 파일: $OUT"
if [ -z "$FAILED" ]; then echo '=== 모두 통과'; else echo '=== 실패 있음'; exit 1; fi
