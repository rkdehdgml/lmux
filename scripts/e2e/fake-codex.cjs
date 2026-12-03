// 확인용 가짜 Codex. 실제 Codex 0.172.0 화면의 표식(배너, 입력줄, "esc to interrupt", 승인 질문)을 그대로 그린다.
// 받은 지시는 현재 폴더의 received.txt에 한 줄씩 남긴다. 지시에 NEEDAPPROVAL이 있으면 승인 질문 화면이 된다.
const fs = require("fs");

const BANNER = ">_ OpenAI Codex (v0.172.0)\r\n   ~\\work\r\n\r\n";
const PROMPT = "› Ask Codex to do anything\r\n\r\n? for shortcuts";
let mode = "idle";
let buffer = "";

// 화면을 지우고 처음부터 다시 그린다(실제 Codex도 같은 자리에 다시 그린다).
const draw = (body) => process.stdout.write("\x1b[2J\x1b[H" + BANNER + body);
const idle = () => {
  mode = "idle";
  draw(PROMPT);
};
const working = () => {
  mode = "working";
  draw("• Working (1s • esc to interrupt)\r\n\r\n" + PROMPT);
  setTimeout(idle, 4000);
};
const approval = () => {
  mode = "approval";
  // 사용자가 답하지 않으면 일정 시간 뒤 거부한 것으로 치고 입력줄로 돌아간다(확인 스크립트가 이어 가도록).
  setTimeout(() => mode === "approval" && idle(), 12000);
  draw(
    "Would you like to run the following command?\r\n\r\n› 1. Yes, proceed (y)\r\n  3. No, and tell Codex what to do differently (esc)\r\n\r\nPress enter to confirm or esc to cancel",
  );
};

process.stdin.setRawMode(true);
process.stdin.resume();
process.stdout.write("\x1b[?2004h"); // 붙여넣기 괄호 모드를 켠다
idle();

process.stdin.on("data", (chunk) => {
  const text = chunk.toString("utf8");
  if (mode === "approval") {
    if (/[\r y\x1b]/.test(text)) idle();
    return;
  }
  if (mode === "working") return;
  buffer += text;
  if (!buffer.includes("\r")) {
    // 실제 Codex처럼 붙여넣은 글이 입력줄에 보이고 하단 안내가 모델·폴더 줄로 바뀐다.
    const draft = buffer.replace(/\x1b\[20[01]~/g, "").split("\n")[0];
    draw("› " + draft + "\r\n\r\n  GPT-6.2-Sol medium · ~\\work");
    return;
  }
  if (buffer.includes("\r")) {
    const received = buffer.replace(/\x1b\[20[01]~/g, "").replace(/\r/g, "");
    fs.appendFileSync("received.txt", received + "\n");
    // 어느 세션이 받았는지 가릴 수 있게 세션별 파일에도 남긴다.
    if (process.env.LMUX_SESSION_ID) fs.appendFileSync(`received-${process.env.LMUX_SESSION_ID}.txt`, received + "\n");
    buffer = "";
    // 에이전트가 끝나고 바깥 셸만 남는 경우를 흉내 낸다.
    if (received.includes("EXITNOW")) process.exit(0);
    if (received.includes("NEEDAPPROVAL")) approval();
    else working();
  }
});
