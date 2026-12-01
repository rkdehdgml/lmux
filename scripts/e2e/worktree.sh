#!/usr/bin/env bash
# worktree 방식 실행 확인: Git 프로젝트에서 켜면 세션마다 별도 작업 폴더가 생기고, 지울 때 깨끗한 것만 지워지는지 본다.
# 임시 Git 저장소·임시 데이터 폴더·별도 디버그 포트(9336)만 쓴다. 사용자의 Lmux는 건드리지 않는다.
# 테스트용 빌드는 resume.sh의 머리말을 참고(E2E_TARGET).
cd "$(dirname "$0")"
ROOT="$(cd ../.. && pwd)"
export OUT="${OUT:-${TMPDIR:-/tmp}/lmux-e2e}/worktree"
rm -rf "$OUT"; mkdir -p "$OUT/data" "$OUT/repo"
# 사용자의 Lmux와 겹치지 않도록, 테스트 전용 앱 ID로 따로 빌드한 폴더가 반드시 필요하다.
[[ -n $E2E_TARGET ]] || { echo "E2E_TARGET이 필요해요(테스트 전용 앱 ID 빌드 폴더, 머리말 참고)" >&2; exit 2; }
BUILD="$E2E_TARGET/release"
EXE="$BUILD/Lmux.exe"
[[ -f $EXE ]] || { echo "실행 파일이 없어요: $EXE" >&2; exit 2; }
[[ $(cygpath -w "$EXE") == *"\AppData\Local\Lmux\\"* ]] && { echo "설치된 Lmux는 쓰지 않아요" >&2; exit 2; }
CLEAN=$(env | grep -oE '^(CLAUDE[A-Z_]*|AI_AGENT|CODEX_COMPANION[A-Z_]*|LMUX_SESSION_ID|LMUX_CLI)' | sed 's/^/-u /' | tr '
' ' ')
S=lmux-e2e-worktree
PORT=9336
ab() { agent-browser --session $S "$@"; }
js() { ab eval "$1"; }
button() { ab find role button click --name "$1" --exact >/dev/null; }
check() { if eval "$2"; then echo "PASS $1"; else echo "FAIL $1"; FAILED=1; fi; }
saved() { node -pe "const s=require(process.argv[1]); $1" "$(cygpath -w "$OUT/data/state.json")"; }
EXE_WIN="$(cygpath -w "$EXE")"; export EXE_WIN
mypid() { powershell -NoProfile -Command '(Get-Process Lmux -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $env:EXE_WIN } | Select-Object -First 1).Id' | tr -d '\r'; }
# 같은 실행 파일이 이미 떠 있으면(사용자의 앱일 수 있음) 시작하지 않는다.
[[ -z $(mypid) ]] || { echo "이미 실행 중인 같은 실행 파일이 있어요. 닫지 않고 중단해요" >&2; exit 2; }
close_app() {
  local pid; pid=$(mypid); [[ -n $pid ]] || return 0
  powershell -NoProfile -Command "\$p = Get-Process -Id $pid; [void]\$p.CloseMainWindow(); if (-not \$p.WaitForExit(15000)) { Stop-Process -Id $pid -Force }"
  sleep 2
}
type_line() { ab keyboard type "$1" >/dev/null; ab press Enter >/dev/null; sleep 1; }

# 커밋이 하나 있는 임시 저장소
R="$OUT/repo"
git -C "$R" init -q && echo hello > "$R/a.txt" && git -C "$R" add . \
  && git -C "$R" -c user.email=t@e.com -c user.name=t commit -q -m init

echo '== 1) Git 프로젝트를 worktree 방식으로 추가한다'
env $CLEAN LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" \
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$PORT" "$EXE" >"$OUT/app.log" 2>&1 &
sleep 6
ab --cdp $PORT snapshot -i >/dev/null
button '프로젝트 추가'; sleep 1
ab fill '#np-path' "$(cygpath -w "$R")" >/dev/null; sleep 1
check 'Git 폴더에서 worktree 선택이 나타남' '[[ $(js "String(!!document.querySelector(\"#np-worktree\"))" | tr -d "\"") == true ]]'
js 'document.querySelector("#np-worktree").click()' >/dev/null
js 'document.querySelector("#np-agent").value' >/dev/null
ab select '#np-agent' none >/dev/null 2>&1
button '추가하고 세션 열기'; sleep 1
ab select '#ns-agent' none >/dev/null 2>&1
button '세션 열기'; sleep 5
check '프로젝트에 worktree가 켜져 저장됨' '[[ $(saved "s.projects[0].worktree") == true ]]'
W1=$(saved "s.sessions[0].worktreePath||''")
echo "worktree1=$W1"
check '첫 세션의 작업 폴더가 만들어짐' '[[ -n $W1 && -f "$W1/a.txt" ]]'
check '작업 폴더는 프로젝트 옆 <이름>.worktrees 아래' '[[ "$W1" == *".worktrees"* ]]'
check '브랜치 lmux/<세션>이 생김' 'git -C "$R" branch --list "lmux/*" | grep -q lmux'

echo '== 2) 셸이 그 작업 폴더에서 시작한다'
type_line 'Get-Location | Out-File -Encoding ascii where.txt'
for _ in $(seq 10); do [[ -s "$W1/where.txt" ]] && break; sleep 1; done
check '세션 셸의 현재 폴더가 작업 폴더' 'grep -qF "$(basename "$W1")" "$W1/where.txt"'
check '원본 폴더에는 새 파일이 생기지 않음' '[[ ! -e "$R/where.txt" ]]'

echo '== 3) 두 번째 세션은 다른 작업 폴더'
button '새 세션' 2>/dev/null || js "document.querySelector('[aria-label*=\"새 세션\"]').click()" >/dev/null
sleep 1; ab select '#ns-agent' none >/dev/null 2>&1; button '세션 열기'; sleep 5
W2=$(saved "s.sessions[1].worktreePath||''")
check '두 번째 세션 폴더가 첫 번째와 다름' '[[ -n $W2 && $W1 != "$W2" && -d "$W2" ]]'

echo '== 4) 끄면 새 세션은 원본 폴더, 기존 폴더는 그대로'
js "document.querySelector('[aria-label*=\"worktree 방식 끄기\"]').click()" >/dev/null; sleep 1
check '끄기가 저장됨' '[[ $(saved "s.projects[0].worktree") == false ]]'
check '기존 세션의 작업 폴더 기록은 그대로' '[[ $(saved "s.sessions[0].worktreePath||\"\"") == "$W1" ]]'

echo '== 5) 닫고 다시 열어도 설정과 폴더가 남는다'
close_app
env $CLEAN LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" \
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$PORT" "$EXE" >>"$OUT/app.log" 2>&1 &
sleep 6
check '다시 열어도 작업 폴더 기록이 남음' '[[ $(saved "s.sessions[0].worktreePath||\"\"") == "$W1" && -d "$W1" ]]'


echo '== 6) 세션을 지울 때: 깨끗한 작업 폴더만 지운다'
ab --cdp $PORT snapshot -i >/dev/null
N1=$(saved "s.sessions[0].name"); N2=$(saved "s.sessions[1].name")
delete_session() { js "document.querySelector('[aria-label=\"$1 세션 삭제\"]').click()" >/dev/null; sleep 1; button '삭제'; sleep 3; }
delete_session "$N2"
check '깨끗한 세션의 작업 폴더는 지워짐' '[[ ! -d "$W2" ]]'
check '그 브랜치도 지워짐(병합할 내용이 없으므로)' '! git -C "$R" branch --list "lmux/*" | grep -q "$(basename "$W2")"'
delete_session "$N1"
check '작업 중인 파일이 있는 세션의 폴더는 남음' '[[ -f "$W1/where.txt" ]]'
check '그 브랜치도 남음' 'git -C "$R" branch --list "lmux/*" | grep -q "$(basename "$W1")"'
check '두 세션 기록은 모두 지워짐' '[[ $(saved "s.sessions.length") == 0 ]]'

close_app
echo "결과 파일: $OUT"
if [ -z "$FAILED" ]; then echo '=== 모두 통과'; else echo '=== 실패 있음'; exit 1; fi
