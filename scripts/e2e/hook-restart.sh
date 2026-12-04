#!/usr/bin/env bash
# 훅 주소가 앱을 다시 켜도 같은지 확인: 세션이 시작할 때 받은 훅 주소(포트·토큰)로 상태 신호를 보내고, 앱을 닫았다 다시 열어도
# 같은 주소로 보낸 신호가 닿아 사이드바 점이 바뀌는지 본다(재시작 전에 시작된 claude가 옛 주소를 쥔 채 살아 있는 경우의 대리 시험).
# Git Bash에서 실행. 필요: agent-browser, node, 테스트 전용 앱 ID 빌드(E2E_TARGET, resume.sh 머리말 참고). 사용자의 Lmux는 건드리지 않는다.
cd "$(dirname "$0")"
export OUT="${OUT:-${TMPDIR:-/tmp}/lmux-e2e}/hook-restart"
rm -rf "$OUT"; mkdir -p "$OUT/data" "$OUT/pa"
[[ -n $E2E_TARGET ]] || { echo "E2E_TARGET이 필요해요(테스트 전용 앱 ID 빌드 폴더)" >&2; exit 2; }
EXE="$E2E_TARGET/release/Lmux.exe"
[[ -f $EXE ]] || { echo "실행 파일이 없어요: $EXE" >&2; exit 2; }
[[ $(cygpath -w "$EXE") == *"\AppData\Local\Lmux\\"* ]] && { echo "설치된 Lmux는 쓰지 않아요" >&2; exit 2; }
CLEAN=$(env | grep -oE '^(CLAUDE[A-Z_]*|AI_AGENT|CODEX_COMPANION[A-Z_]*|LMUX_SESSION_ID|LMUX_CLI)' | sed 's/^/-u /' | tr '
' ' ')
S=lmux-e2e-hookrs
PORT=9338
ab() { agent-browser --session $S "$@"; }
js() { ab eval "$1"; }
button() { ab find role button click --name "$1" --exact >/dev/null; }
check() { if eval "$2"; then echo "PASS $1"; else echo "FAIL $1"; FAILED=1; fi; }
saved() { node -pe "const s=require(process.argv[1]); $1" "$(cygpath -w "$OUT/data/state.json")"; }
EXE_WIN="$(cygpath -w "$EXE")"; export EXE_WIN
mypid() { powershell -NoProfile -Command '(Get-Process Lmux -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $env:EXE_WIN } | Select-Object -First 1).Id' | tr -d '\r'; }
[[ -z $(mypid) ]] || { echo "이미 실행 중인 같은 실행 파일이 있어요. 닫지 않고 중단해요" >&2; exit 2; }
launch() {
  env $CLEAN LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" \
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$PORT" "$EXE" >>"$OUT/app.log" 2>&1 &
  sleep 8
  ab --cdp $PORT snapshot -i >/dev/null
}
close_app() {
  local pid; pid=$(mypid); [[ -n $pid ]] || return 0
  powershell -NoProfile -Command "\$p = Get-Process -Id $pid; [void]\$p.CloseMainWindow(); if (-not \$p.WaitForExit(15000)) { Stop-Process -Id $pid -Force }"
  sleep 3
}
trap close_app EXIT
# 훅 주소로 신호를 보내고 HTTP 상태 코드를 돌려준다(Windows curl.exe: 훅 설정의 명령과 같다).
post() { curl.exe -s -o /dev/null -m 5 -w '%{http_code}' -X POST --data-binary '{}' "$URL/$1"; }
dotclass() { js "(document.querySelector('.sess-wrap .dot')||{}).className||'none'" | tr -d '"'; }

echo '== 1) 세션을 만들고 시작할 때 받은 훅 주소를 읽는다'
launch
button '프로젝트 추가'; sleep 1
ab fill '#np-path' "$(cygpath -w "$OUT/pa")" >/dev/null; sleep 1
button '추가하고 세션 열기'; sleep 1
ab fill '#ns-name' hk >/dev/null
ab select '#ns-agent' none >/dev/null
button '세션 열기'; sleep 6
SID=$(saved "s.sessions[0].id")
FILE="$OUT/data/hooks/$SID.json"
URL=$(node -pe "const c=require(process.argv[1]).statusLine.command; c.match(/http:\/\/127\.0\.0\.1:\d+\/event\/[^/]+\/[0-9a-f]+/)[0]" "$(cygpath -w "$FILE")")
PORT1=${URL#http://127.0.0.1:}; PORT1=${PORT1%%/*}
echo "session=$SID url=${URL%/*/*}/…(토큰 가림) port=$PORT1"
check '훅 설정 파일에 주소가 있음' '[[ -n $URL ]]'
check '시작 직후 신호가 받아들여짐(200)' '[[ $(post UserPromptSubmit) == 200 ]]'
sleep 1
check '사이드바 점이 작업 중으로 바뀜' '[[ $(dotclass) == *working* ]]'
check '틀린 토큰은 거절(404)' '[[ $(curl.exe -s -o /dev/null -m 5 -w "%{http_code}" -X POST --data-binary "{}" "${URL%/*}/deadbeef/Stop") == 404 ]]'

echo '== 2) 앱을 닫고 다시 연다'
close_app
check '테스트 인스턴스가 닫힘' '[[ -z $(mypid) ]]'
launch
sleep 6
FILE2="$OUT/data/hooks/$SID.json"
URL2=$(node -pe "const c=require(process.argv[1]).statusLine.command; c.match(/http:\/\/127\.0\.0\.1:\d+\/event\/[^/]+\/[0-9a-f]+/)[0]" "$(cygpath -w "$FILE2")" 2>/dev/null)
P2=${URL2#http://127.0.0.1:}; echo "재시작 뒤 port=${P2%%/*}"
check '재시작 뒤 훅 주소(포트·토큰)가 같음' '[[ -n $URL2 && $URL2 == "$URL" ]]'
echo '== 3) 옛 주소로 보낸 신호가 새 앱에 닿는다'
check '옛 주소 신호가 받아들여짐(200)' '[[ $(post Stop) == 200 ]]'
sleep 1
check '사이드바 점이 작업 중이 아님(완료로 바뀜)' '[[ $(dotclass) != *working* && $(dotclass) != none ]]'
check '다시 작업 중 신호도 닿음' '[[ $(post UserPromptSubmit) == 200 ]]'
sleep 1
check '사이드바 점이 다시 작업 중' '[[ $(dotclass) == *working* ]]'

close_app
echo "결과 파일: $OUT"
if [ -z "$FAILED" ]; then echo '=== 모두 통과'; else echo '=== 실패 있음'; exit 1; fi
