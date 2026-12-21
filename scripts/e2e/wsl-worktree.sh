#!/usr/bin/env bash
# WSL worktree 확인(D128): worktree 방식 Git 프로젝트에서 WSL 셸 세션을 만들면 WSL git으로 작업 폴더가 생기고,
# Windows git·WSL git 모두 바뀐 파일 없음으로 보고, tmux pane이 그 폴더에서 시작하며, 세션을 지우면 깨끗한 폴더가 지워지는지 본다.
# 새 세션 창의 "묶음" 선택으로 두 번째 세션이 첫 세션과 한 번에 묶이는지도 본다. Git Bash에서 실행.
# 필요: agent-browser, node, 테스트 전용 앱 ID 빌드(E2E_TARGET), WSL Ubuntu(git·tmux·socat).
# 사용자의 Lmux는 건드리지 않는다(임시 저장소·임시 데이터 폴더·별도 포트 9346·이 스크립트가 띄운 PID만 닫음).
cd "$(dirname "$0")"
export OUT="${OUT:-${TMPDIR:-/tmp}/lmux-e2e}/wsl-worktree"
rm -rf "$OUT"; mkdir -p "$OUT/data" "$OUT/repo"
[[ -n $E2E_TARGET ]] || { echo "E2E_TARGET이 필요해요(테스트 전용 앱 ID 빌드 폴더)" >&2; exit 2; }
EXE="$E2E_TARGET/release/Lmux.exe"
[[ -f $EXE ]] || { echo "실행 파일이 없어요: $EXE" >&2; exit 2; }
[[ $(cygpath -w "$EXE") == *"\AppData\Local\Lmux\\"* ]] && { echo "설치된 Lmux는 쓰지 않아요" >&2; exit 2; }
CLEAN=$(env | grep -oE '^(CLAUDE[A-Z_]*|AI_AGENT|CODEX_COMPANION[A-Z_]*|LMUX_SESSION_ID|LMUX_CLI)' | sed 's/^/-u /' | tr '\n' ' ')
DISTRO="${DISTRO:-Ubuntu}"
S=lmux-e2e-wslwt
PORT=9346
ab() { agent-browser --session $S "$@"; }
js() { ab eval "$1"; }
button() { ab find role button click --name "$1" --exact >/dev/null; }
check() { if eval "$2"; then echo "PASS $1"; else echo "FAIL $1"; FAILED=1; fi; }
saved() { node -pe "const s=require(process.argv[1]); $1" "$(cygpath -w "$OUT/data/state.json")"; }
tmx() { wsl.exe -d "$DISTRO" --exec tmux "$@" | tr -d '\r'; }
wslgit() { local d; d=$(cygpath -w "$1"); shift; wsl.exe -d "$DISTRO" --cd "$d" --exec git "$@" | tr -d '\r'; }
EXE_WIN="$(cygpath -w "$EXE")"; export EXE_WIN
mypid() { powershell -NoProfile -Command '(Get-Process Lmux -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $env:EXE_WIN } | Select-Object -First 1).Id' | tr -d '\r'; }
[[ -z $(mypid) ]] || { echo "이미 실행 중인 같은 실행 파일이 있어요. 닫지 않고 중단해요" >&2; exit 2; }
close_app() {
  local pid; pid=$(mypid); [[ -n $pid ]] || return 0
  powershell -NoProfile -Command "\$p = Get-Process -Id $pid; [void]\$p.CloseMainWindow(); if (-not \$p.WaitForExit(15000)) { Stop-Process -Id $pid -Force }"
  sleep 3
}
TMUXNAME=
cleanup() { close_app; [[ -n $TMUXNAME ]] && tmx kill-session -t "=$TMUXNAME" >/dev/null 2>&1; }
trap cleanup EXIT

# Windows git(core.autocrlf=true)으로 만든 저장소: 줄바꿈 변환이 있는 사용자 환경과 같은 조건
R="$OUT/repo"
git -C "$R" init -q && printf 'a\nb\n' > "$R/a.txt" && git -C "$R" add . \
  && git -C "$R" -c user.email=t@e.com -c user.name=t commit -q -m init

env $CLEAN LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" \
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$PORT" "$EXE" >"$OUT/app.log" 2>&1 &
sleep 8
ab --cdp $PORT snapshot -i >/dev/null
ab find role button click --name '취소' --exact >/dev/null 2>&1; sleep 1  # 첫 실행의 스킬 설치 안내(설치하지 않음)
js "window.__TAURI_INTERNALS__.invoke('get_settings').then(s=>window.__TAURI_INTERNALS__.invoke('save_settings',{settings:{...s,minimizeToTray:false,restoreSessions:false}}))" >/dev/null

echo '== 1) worktree 방식 Git 프로젝트에 WSL 세션을 만든다'
button '프로젝트 추가'; sleep 1
ab fill '#np-path' "$(cygpath -w "$R")" >/dev/null; sleep 1
js 'document.querySelector("#np-worktree").click()' >/dev/null
button '추가하고 세션 열기'; sleep 1
ab fill '#ns-name' wt1 >/dev/null
js "[...document.querySelectorAll('.segment')].find(l => l.textContent.trim().toLowerCase().startsWith('wsl')).querySelector('input').click()" >/dev/null
ab select '#ns-agent' none >/dev/null
button '세션 열기'; sleep 12
NOTE=$(js "[...document.querySelectorAll('.banner,.notice,[role=alert]')].map(e=>e.innerText).join(' | ')" | tr -d '"')
[[ -n $NOTE ]] && echo "안내: $NOTE"
W1=$(saved "(s.sessions.find(x=>x.name==='wt1')||{}).worktreePath||''")
echo "worktree=$W1"
check '세션과 작업 폴더가 만들어짐' '[[ -n $W1 && -f "$W1/a.txt" ]]'
W1U=$(cygpath -u "$W1")
check '.git 파일이 상대 경로' 'grep -q "^gitdir: \.\./\.\./repo/\.git/worktrees/" "$W1U/.git"'
check '파일 줄바꿈이 LF(WSL git으로 꺼냄)' '! grep -q $'"'"'\r'"'"' "$W1U/a.txt"'
check 'WSL git: 바뀐 파일 없음' '[[ -z $(wslgit "$W1U" status --porcelain) ]]'
check 'Windows git: 바뀐 파일 없음' '[[ -z $(git -C "$W1U" status --porcelain) ]]'
check 'Windows git prune에서 보호(잠김)' 'git -C "$R" worktree prune && git -C "$R" worktree list --porcelain | grep -q locked'
PANE=$(saved "(s.sessions.find(x=>x.name==='wt1')||{}).tmuxPaneId||''"); TMUXNAME=$(saved "(s.sessions.find(x=>x.name==='wt1')||{}).tmuxSessionName||''")
check 'tmux pane이 작업 폴더에서 시작' '[[ -n $PANE && $(tmx display -p -t "$PANE" "#{pane_current_path}") == *"/repo.worktrees/"* ]]'

echo '== 2) 새 세션 창에서 묶음을 골라 한 번에 묶는다'
js "document.querySelector('[aria-label=\"repo 새 세션\"]').click()" >/dev/null; sleep 1
ab fill '#ns-name' wt2 >/dev/null
js "[...document.querySelectorAll('.segment')].find(l => l.textContent.trim().toLowerCase().startsWith('git')).querySelector('input').click()" >/dev/null
ab select '#ns-agent' none >/dev/null
OPT=$(js "[...document.querySelectorAll('#ns-bundle option')].map(o=>o.value+'='+o.textContent).join('|')" | tr -d '"')
echo "묶음 선택지: $OPT"
check '묶음 선택지에 wt1과 새 묶음' '[[ $OPT == *"\"wt1\"와 새 묶음 만들기"* || $OPT == *"wt1"*"새 묶음"* ]]'
V=$(js "[...document.querySelectorAll('#ns-bundle option')].find(o=>o.textContent.includes('wt1')).value" | tr -d '"')
ab select '#ns-bundle' "$V" >/dev/null
button '세션 열기'; sleep 8
check '두 세션이 한 묶음으로 저장됨' '[[ $(saved "const a=s.sessions.find(x=>x.name===\"wt1\").id,b=s.sessions.find(x=>x.name===\"wt2\").id;String((s.groups||[]).some(g=>g.members.length===2&&g.members.includes(a)&&g.members.includes(b)))") == true ]]'
check '묶음이 분할 화면으로 열림' '[[ $(js "document.querySelectorAll(\".sess-group.shown\").length" | tr -d "\"") == 1 ]]'

echo '== 3) 세션을 지우면 깨끗한 WSL 작업 폴더와 브랜치가 지워진다'
js "document.querySelector('[aria-label=\"wt1 세션 삭제\"]').click()" >/dev/null; sleep 1
button '삭제'; sleep 8
check 'WSL 작업 폴더가 지워짐' '[[ ! -d "$W1U" ]]'
check '세션 브랜치도 지워짐(병합된 빈 브랜치)' '[[ -z $(git -C "$R" branch --list "lmux/*" | grep -v "$(saved "(s.sessions.find(x=>x.name===\"wt2\")||{}).id||\"none\"")") ]]'

close_app
[[ -z $FAILED ]] && echo '=== 모두 통과' || { echo '=== 실패 있음'; exit 1; }
