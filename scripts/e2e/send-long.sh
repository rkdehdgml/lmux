#!/usr/bin/env bash
# lmuxctl send가 긴 지시를 Codex 입력창에 넣은 뒤 Enter를 보내는지 실제 Codex로 확인한다(재현·회귀 확인용).
# 사용: E2E_TARGET=<테스트 빌드 폴더> bash send-long.sh   (테스트 빌드는 resume.sh 머리말 참고)
cd "$(dirname "$0")"
ROOT="$(cd ../.. && pwd)"
export OUT="${OUT:-${TMPDIR:-/tmp}/lmux-e2e}/send-long"
rm -rf "$OUT"; mkdir -p "$OUT/data" "$OUT/work"
# 사용자의 Lmux와 겹치지 않도록, 테스트 전용 앱 ID로 따로 빌드한 폴더가 반드시 필요하다.
[[ -n $E2E_TARGET ]] || { echo "E2E_TARGET이 필요해요(테스트 전용 앱 ID 빌드 폴더, 머리말 참고)" >&2; exit 2; }
BUILD="$E2E_TARGET/release"
EXE="$BUILD/Lmux.exe"
[[ -f $EXE ]] || { echo "실행 파일이 없어요: $EXE" >&2; exit 2; }
[[ $(cygpath -w "$EXE") == *"\AppData\Local\Lmux\\"* ]] && { echo "설치된 Lmux는 쓰지 않아요" >&2; exit 2; }; CTL="$(cygpath -w "$BUILD/lmuxctl.exe")"
CLEAN=$(env | grep -oE '^(CLAUDE[A-Z_]*|AI_AGENT|CODEX_COMPANION[A-Z_]*|LMUX_SESSION_ID|LMUX_CLI)' | sed 's/^/-u /' | tr '\n' ' ')
S=lmux-e2e-sendlong; PORT=9337
ab() { agent-browser --session $S "$@"; }
button() { ab find role button click --name "$1" --exact >/dev/null; }
saved() { node -pe "const s=require(process.argv[1]); $1" "$(cygpath -w "$OUT/data/state.json")"; }
EXE_WIN="$(cygpath -w "$EXE")"; export EXE_WIN
mypid() { powershell -NoProfile -Command '(Get-Process Lmux -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $env:EXE_WIN } | Select-Object -First 1).Id' | tr -d '\r'; }
# 같은 실행 파일이 이미 떠 있으면(사용자의 앱일 수 있음) 시작하지 않는다.
[[ -z $(mypid) ]] || { echo "이미 실행 중인 같은 실행 파일이 있어요. 닫지 않고 중단해요" >&2; exit 2; }
close_app() { local pid; pid=$(mypid); [[ -n $pid ]] || return 0; powershell -NoProfile -Command "\$p = Get-Process -Id $pid; [void]\$p.CloseMainWindow(); if (-not \$p.WaitForExit(15000)) { Stop-Process -Id $pid -Force }"; }
ctl() { env $CLEAN LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" "$CTL" "$@"; }
env $CLEAN LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$PORT" "$EXE" >"$OUT/app.log" 2>&1 &
sleep 6; ab --cdp $PORT snapshot -i >/dev/null
button '프로젝트 추가'; sleep 1
ab fill '#np-path' "$(cygpath -w "$OUT/work")" >/dev/null; sleep 1
button '추가하고 세션 열기'; sleep 1
ab select '#ns-agent' codex >/dev/null 2>&1; button '세션 열기'; sleep 8
SID=$(saved "s.sessions[0].id")
ctl screen "$SID" --lines 30 > "$OUT/s0.txt"
grep -qi "trust" "$OUT/s0.txt" && { ab press Enter >/dev/null; sleep 7; }
for _ in $(seq 20); do ctl sessions | grep "$SID" | grep -q idle && break; sleep 2; done
ctl sessions | grep "$SID"
LONG="형식 시험입니다. 아무 작업도 하지 말고 ok 한 단어만 답하세요. $(cat "${TEXT_FILE:-send-long.txt}")"
printf '%s' "$LONG" > "$OUT/long.txt"
echo "길이: $(wc -m < "$OUT/long.txt")자"
ctl send "$SID" - --wait 5 < "$OUT/long.txt"; echo "종료 코드: $?"
sleep 3; ctl screen "$SID" --lines 40 > "$OUT/after-send.txt"
echo '--- 화면'; grep -v '^\s*$' "$OUT/after-send.txt" | tail -14
close_app
