import { afterEach, expect, test, vi } from "vitest";
import type { Workflow } from "./api";
import { cut, launchWorkflow, workflowRules } from "./workflowLaunch";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
afterEach(() => invoke.mockReset());

const n = (id: string, agent: "claude" | "codex" | "user", x = {}) => ({
  id, title: id, agent, model: "", account: "", skills: [], readonly: false, prompt: "", x: 0, y: 0, ...x,
});
const wf = (nodes: ReturnType<typeof n>[]): Workflow => ({ id: "w1", name: "버그 수정", env: "WSL", maxRounds: 3, nodes, edges: [] });
const st = { projects: [], sessions: [], layout: null, savedLayouts: [], groups: [] };

function setup(failRun = false) {
  let k = 0;
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "session_create") return Promise.resolve({ id: `s${++k}`, state: st });
    if (cmd === "app_state") return Promise.resolve({ state: st, warning: null });
    if (cmd === "groups_set") return Promise.resolve(st);
    if (cmd === "run_start") return failRun ? Promise.reject("거절") : Promise.resolve({});
    return Promise.resolve(st);
  });
}
const calls = (c: string) => invoke.mock.calls.filter((x) => x[0] === c).map((x) => x[1] as Record<string, unknown>);

test("조합 1개는 단독 세션: 묶음 없이 s:키", async () => {
  setup();
  const r = await launchWorkflow({ workflow: wf([n("a", "claude"), n("u", "user")]), projectId: "p", name: "작업", shell: "wsl:U", lessonsOn: true });
  expect(r.groupId).toBeUndefined();
  expect(calls("groups_set")).toHaveLength(0);
  expect(calls("run_start")[0]).toMatchObject({ key: "s:s1", workflowId: "w1", sessions: ["s1"], lessonsOn: true });
});

test("조합 2개는 세션 2개와 묶음, Codex 읽기 전용·모델 전달", async () => {
  setup();
  const r = await launchWorkflow({
    workflow: wf([n("a", "claude"), n("b", "codex", { readonly: true, model: "m1" })]), projectId: "p", name: "작업", shell: "wsl:U", lessonsOn: false,
  });
  const cs = calls("session_create");
  expect(cs).toHaveLength(2);
  expect(cs[1]).toMatchObject({ agent: "codex", model: "m1", readonly: true });
  expect(cs[0].readonly).toBeUndefined();
  expect(cs.map((c) => c.prompt)).toEqual(["", ""]); // 첫 사용자 메시지 없음
  expect(String(cs[0].rules)).toContain("[1]");
  expect(String(cs[1].rules)).toContain("[2]");
  expect(calls("groups_set")[0].groups).toHaveLength(1);
  expect(calls("run_start")[0].key).toBe(`g:${r.groupId}`);
});

test("같은 에이전트 3단계도 세션 3개: 이름 [1]..[3]은 단계 제목", async () => {
  setup();
  const w = wf([n("a", "claude", { title: "기획" }), n("b", "claude", { title: "구현" }), n("c", "claude", { title: "검증" })]);
  await launchWorkflow({ workflow: w, projectId: "p", name: "작업", shell: "s", lessonsOn: false });
  expect(calls("session_create").map((c) => c.name)).toEqual(["[1] 기획 · Claude", "[2] 구현 · Claude", "[3] 검증 · Claude"]);
  expect(calls("groups_set")[0].groups).toHaveLength(1);
});

test("5~8개도 모두 묶음에 넣고 9개 이상은 세션을 만들기 전에 막는다", async () => {
  setup();
  const mk = (k: number) => wf(Array.from({ length: k }, (_, i) => n(`n${i}`, "claude")));
  await launchWorkflow({ workflow: mk(5), projectId: "p", name: "x", shell: "s", lessonsOn: false });
  expect(calls("session_create")).toHaveLength(5);
  expect((calls("groups_set")[0].groups as { members: string[] }[])[0].members).toEqual(["s1", "s2", "s3", "s4", "s5"]);
  expect(calls("run_start")[0].sessions).toHaveLength(5);
  invoke.mockClear();
  setup();
  await expect(launchWorkflow({ workflow: mk(9), projectId: "p", name: "x", shell: "s", lessonsOn: false })).rejects.toThrow("8개까지만");
  expect(calls("session_create")).toHaveLength(0);
});

test("run_start가 실패하면 만든 세션을 지운다", async () => {
  setup(true);
  await expect(
    launchWorkflow({ workflow: wf([n("a", "claude"), n("b", "codex")]), projectId: "p", name: "x", shell: "s", lessonsOn: false }),
  ).rejects.toBe("거절");
  expect(calls("session_delete").map((c) => c.id)).toEqual(["s1", "s2"]);
});

test("되돌리다 세션을 못 지우면 사용자에게 알린다", async () => {
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "session_create") return Promise.resolve({ id: "s1", state: st });
    if (cmd === "run_start") return Promise.reject("거절");
    if (cmd === "session_delete") return Promise.reject("삭제 실패");
    return Promise.resolve(st);
  });
  await expect(
    launchWorkflow({ workflow: wf([n("a", "claude")]), projectId: "p", name: "x", shell: "s", lessonsOn: false }),
  ).rejects.toThrow(/지우지 못했어요/);
});

test("M1: 허용 문자 경로만 지시문에 들어간다", async () => {
  const { GUIDE_OK } = await import("./workflow");
  for (const ok of ["D:\\내 문서\\a (1).md", "D:/x/y.md", "/mnt/d/x/y.md", "/a~/a..b.md"]) expect(GUIDE_OK(ok), ok).toBe(true);
  for (const bad of ["a.md", "~/a.md", "D:a.md", "/a:b.md", "/:a.md", "D:\\a:b.md", "/a\u3164.md", "/a\u115F.md", "/a\u1160.md", "/a\uFFA0.md", 'a"b.md', "a`b.md", "$x.md", "a[1].md", "a;b.md", "a&b.md", "a|b.md", "a<b.md", "a%b.md", "a'b.md", "a\nb.md", "../a.md", "D:\\x\\..\\a.md", "\\\\srv\\a.md", "//srv/a.md", "/\\srv\\s\\a.md", "\\/srv/a.md", "/x\\a.md"]) expect(GUIDE_OK(bad), bad).toBe(false);
});

test("M4: 저장된 지침서가 현재 규칙 위반이면 세션 만들기 전에 중단", async () => {
  setup();
  const w = wf([n("a", "claude", { guide: "a.md" })]);
  await expect(launchWorkflow({ workflow: w, projectId: "p", name: "x", shell: "s", lessonsOn: false })).rejects.toThrow("지침서");
  expect(calls("session_create")).toHaveLength(0);
});


test("규칙: 짧고 사용자 요청 전 무작업·context·step·handoff·$LMUX_CLI 안내를 담는다", () => {
  const w = wf([n("a", "claude", { prompt: "비밀 지시문" }), n("b", "codex")]);
  const r = workflowRules(w, true, 1);
  expect(r.split("\n").length).toBeLessThanOrEqual(10);
  expect(r.length).toBeLessThan(900);
  expect(r).toContain('[Lmux 워크플로 · 환경 WSL] 당신은 세션 [2]이에요');
  expect(r).toContain("아무 작업도 하지 마세요");
  expect(r).toContain('`"$LMUX_CLI" context`');
  expect(r).toContain('`"$LMUX_CLI" step <번호>`');
  expect(r).toContain('`"$LMUX_CLI" step <번호> done`');
  expect(r).toContain('`"$LMUX_CLI" handoff <id> -`');
  expect(r).toContain("context`가 알려 준 세션 id");
  expect(r).not.toContain("[같은 묶음");
  expect(r).toContain("PATH에 없어요");
  expect(r).toContain('`"$LMUX_CLI" lessons`');
  expect(r).not.toContain("비밀 지시문"); // 단계 지시문은 context로만
  expect(workflowRules(w, false, 0)).not.toContain("lessons");
});

test("규칙: 세션이 하나면 번호·handoff 안내가 없고, Windows는 PowerShell 호출 형태", () => {
  const r = workflowRules({ ...wf([n("a", "claude")]), env: "Windows", name: '이름 "따옴표"\n줄' }, false);
  expect(r).toContain("& $env:LMUX_CLI context");
  expect(r).not.toContain("세션 [");
  expect(r).not.toContain("handoff");
  expect(r).not.toContain("이름");
  expect(r).not.toContain("따옴표");
  // 셸에 맞는 호출문
  expect(workflowRules({ ...wf([n("a", "claude")]), env: "Windows" }, false, 0, "gitbash")).toContain('`"$LMUX_CLI" context`');
  expect(workflowRules({ ...wf([n("a", "claude")]), env: "Windows" }, false, 0, "cmd")).toContain("`<LMUX_CLI 경로> context`");
  const cmdRules = workflowRules({ ...wf([n("a", "claude")]), env: "Windows" }, false, 0, "cmd");
  expect(cmdRules).not.toMatch(/[%％]/);
  expect(cmdRules).toContain("환경 변수 LMUX_CLI에 담긴 경로");
  expect(workflowRules({ ...wf([n("a", "claude")]), env: "Windows" }, false, 0, "powershell")).toContain("`& $env:LMUX_CLI context`");
});

test("launchWorkflow: 단독 세션도 빈 세션으로 열고 규칙만 보낸다", async () => {
  setup();
  await launchWorkflow({ workflow: wf([n("a", "claude")]), projectId: "p", name: "x", shell: "s", lessonsOn: true });
  const c = calls("session_create")[0];
  expect(c.prompt).toBe("");
  expect(String(c.rules)).toContain("lessons");
});

test("지침서가 길어도 시작은 막히지 않는다(지침서 경로는 context로 읽는다)", async () => {
  setup();
  const big = wf(Array.from({ length: 8 }, (_, i) => n(`n${i}`, "claude", { guide: "D:\\" + "g".repeat(200) + ".md", prompt: "가".repeat(1000) })));
  await launchWorkflow({ workflow: big, projectId: "p", name: "x", shell: "s", lessonsOn: false });
  expect(String(calls("session_create")[0].rules).length).toBeLessThan(900);
});

test("cut: 이모지를 쪼개지 않고 문자 단위로 자른다", () => {
  expect(cut("가😀나다", 2)).toBe("가😀");
  expect(cut("abc", 5)).toBe("abc");
});
