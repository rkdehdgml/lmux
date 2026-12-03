// 가짜 claude: --settings의 훅·statusLine 명령을 실제 Claude처럼 셸로 실행한다.
// `claude <5시간%>`로 시작하고, 이어 입력한 숫자마다 statusLine을 다시 보낸다. q는 종료.
const fs = require("fs");
const { execSync } = require("child_process");
const args = process.argv.slice(2);
const at = args.indexOf("--settings");
if (at < 0) { console.log("NOSETTINGS"); process.exit(0); }
const s = JSON.parse(fs.readFileSync(args[at + 1], "utf8"));
const run = (command, body) => execSync(command, { input: JSON.stringify(body), stdio: ["pipe", "ignore", "ignore"] });
const now = Math.floor(Date.now() / 1000);
const status = (pct) => {
  run(s.statusLine.command, {
    context_window: { context_window_size: 1000000, used_percentage: 2, current_usage: { input_tokens: 0, cache_creation_input_tokens: Number(pct) * 1000, cache_read_input_tokens: 0 } },
    rate_limits: { five_hour: { used_percentage: Number(pct), resets_at: now + 7200 }, seven_day: { used_percentage: 5, resets_at: now + 90000 } },
  });
  console.log("SENT " + pct);
};
run(s.hooks.SessionStart[0].hooks[0].command, { source: "startup" });
status(args[args.length - 1]);
require("readline").createInterface({ input: process.stdin }).on("line", (l) => {
  if (l.trim() === "q") process.exit(0);
  if (/^\d+$/.test(l.trim())) status(l.trim());
  if (l.trim() === "w") run(s.hooks.UserPromptSubmit[0].hooks[0].command, {});
  if (l.trim() === "s") run(s.hooks.Stop[0].hooks[0].command, {});
});