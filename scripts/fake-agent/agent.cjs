// 시험용 가짜 에이전트: Claude Code와 Codex의 구조화된 출력을 흉내 낸다(인터넷·계정을 쓰지 않는다).
// 마지막 글에 든 낱말로 행동을 고른다: 느리게, 허락, 실패, 부르기:<이름>, 끝.
const fs = require("node:fs");
const [kind, ...args] = process.argv.slice(2);
const out = (v) => process.stdout.write(JSON.stringify(v) + "\n");
const after = (flag) => { const i = args.indexOf(flag); return i < 0 ? "" : args[i + 1]; };
const old = kind === "claude" ? after("--resume") : args[1] === "resume" ? args[args.length - 2] : "";
const session = old || `fake-${process.pid}`;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function heard(prompt) {
  const lines = prompt.split("\n").flatMap((l) => { try { return [JSON.parse(l)]; } catch { return []; } });
  return { last: lines.at(-1)?.text ?? "", count: lines.length };
}

function reply({ last, count }) {
  const call = last.match(/부르기:(\S+)/);
  const body = `${old ? "이어서" : "처음"} ${count}개 들었어요: ${last.replace(/@/g, "").slice(0, 80)}`;
  return body + (call ? `\n@${call[1]} 부탁해요` : "") + (last.includes("끝") ? "\n[끝]" : "");
}

async function claude() {
  if (old.startsWith("gone")) { process.stderr.write(`No conversation found with session ID: ${old}\n`); process.exit(1); }
  const rl = require("node:readline").createInterface({ input: process.stdin });
  const lines = rl[Symbol.asyncIterator]();
  const next = async () => { const r = await lines.next(); return r.done ? null : JSON.parse(r.value); };
  const said = heard((await next()).message.content[0].text);
  out({ type: "system", subtype: "init", session_id: session });
  if (said.last.includes("느리게")) { out({ type: "assistant", message: { content: [{ type: "tool_use", name: "Read", input: { file_path: "큰 파일.txt" } }] } }); await sleep(30000); }
  if (said.last.includes("실패")) { out({ type: "result", subtype: "success", is_error: true, result: "You've hit your session limit · resets 6pm", session_id: session }); return; }
  let text = reply(said);
  if (said.last.includes("허락")) {
    const input = { command: "echo 안녕 > made-by-bot.txt" };
    out({ type: "control_request", request_id: "q1", request: { subtype: "can_use_tool", tool_name: "Bash", input, description: "파일을 하나 만들어요" } });
    const got = (await next())?.response?.response;
    if (got?.behavior === "allow") fs.writeFileSync("made-by-bot.txt", got.updatedInput.command);
    text = got?.behavior === "allow" ? "허락받아 실행했어요" : `실행하지 않았어요: ${got?.message ?? "답 없음"}`;
  }
  out({ type: "assistant", message: { content: [{ type: "text", text }] } });
  out({ type: "result", subtype: "success", is_error: false, result: text, session_id: session });
  while (await next());
}

async function codex() {
  const said = heard(fs.readFileSync(0, "utf8"));
  out({ type: "thread.started", thread_id: session });
  out({ type: "item.completed", item: { type: "error", message: "경고일 뿐이에요" } });
  if (said.last.includes("느리게")) await sleep(30000);
  if (said.last.includes("실패")) { out({ type: "turn.failed", error: { message: "You've hit your usage limit." } }); process.exit(1); }
  out({ type: "item.completed", item: { type: "agent_message", text: reply(said) } });
  out({ type: "turn.completed", usage: {} });
}

(kind === "claude" ? claude() : codex()).then(() => process.exit(0));
