// cmd.exe로 명령을 그대로 실행한다(Git Bash가 따옴표를 바꾸는 것을 피함). 사용: node run-cmd.js "<명령>" < 표준입력
const { spawn } = require("child_process");
const p = spawn("cmd.exe", ["/d", "/s", "/c", process.argv[2]], { windowsVerbatimArguments: true, stdio: ["inherit", "ignore", "ignore"] });
p.on("exit", (c) => process.exit(c ?? 1));
