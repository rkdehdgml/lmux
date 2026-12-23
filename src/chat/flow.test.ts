import { expect, test } from "vitest";
import type { Workflow } from "../api";
import type { Bot } from "./api";
import { fillOwners, withOwners } from "./flow";

const bot = (id: string, more: Partial<Bot> = {}): Bot => ({ id, name: id, color: 0, agent: "claude", model: "", skills: [], rules: "", folder: "", permission: "read", ...more });
const wf = { id: "w", name: "배포", nodes: [{ id: "a", title: "구현", agent: "claude", model: "", account: "me@x.y", skills: ["a"], readonly: false }, { id: "b", title: "검토", agent: "codex", model: "", account: "", skills: [], readonly: true }, { id: "u", title: "확인", agent: "user" }] } as unknown as Workflow;

// 백엔드 `flow.rs`의 `a_step_uses_the_settings_of_its_bot`과 같은 예시.
test("단계는 담당 봇의 에이전트·모델·스킬을 쓴다", () => {
  const codex = withOwners(wf, { a: "c" }, [bot("c", { agent: "codex", model: "gpt", skills: ["b"] })]).nodes[0];
  expect(codex).toMatchObject({ agent: "codex", model: "gpt", account: "", readonly: true, skills: ["b"] });
  const claude = withOwners(wf, { a: "k" }, [bot("k", { skills: ["a", "b"] })]).nodes[0];
  expect(claude).toMatchObject({ account: "me@x.y", readonly: false, skills: ["a", "b"] });
  expect(() => withOwners(wf, { a: "없음" }, [])).toThrow("지워졌어요");
});

test("담당이 없거나 방을 나간 단계는 방의 봇이 순서대로 맡는다", () => {
  const members = [bot("x"), bot("y")];
  expect(fillOwners(wf, {}, members)).toEqual({ a: "x", b: "y" });
  expect(fillOwners(wf, { a: "y", b: "나감" }, members)).toEqual({ a: "y", b: "y" });
  expect(fillOwners(wf, { a: "x" }, [])).toEqual({});
});
