// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

let handler: ((ev: { payload: unknown }) => void) | undefined;
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn((_name: string, cb: (ev: { payload: unknown }) => void) => {
    handler = cb;
    return Promise.resolve(() => {});
  }),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
import { invoke } from "@tauri-apps/api/core";
import NextQueue, { MAX_QUEUE } from "./NextQueue";

const mocked = vi.mocked(invoke);

beforeEach(() => {
  mocked.mockImplementation((cmd: string, args?: unknown) => {
    const a = args as { text?: string };
    if (cmd === "queue_list") return Promise.resolve({ items: [{ id: 7, text: "첫째" }], error: null, rev: 1 });
    if (cmd === "queue_add") return Promise.resolve({ items: [{ id: 7, text: "첫째" }, { id: 8, text: a.text }], error: null, rev: 2 });
    if (cmd === "queue_remove") return Promise.resolve({ items: [], error: null, rev: 3 });
    return Promise.reject(new Error(cmd));
  });
});
afterEach(() => { cleanup(); vi.clearAllMocks(); handler = undefined; });

test("목록을 불러와 칩으로 보인다", async () => {
  render(<NextQueue sessionId="s1" />);
  expect(await screen.findByText("첫째")).toBeTruthy();
  expect(mocked).toHaveBeenCalledWith("queue_list", { id: "s1" });
});

test("Enter로 넣고 입력칸을 비운다", async () => {
  render(<NextQueue sessionId="s1" />);
  const input = screen.getByLabelText("다음 지시 입력") as HTMLInputElement;
  fireEvent.change(input, { target: { value: "둘째" } });
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(mocked).toHaveBeenCalledWith("queue_add", { id: "s1", text: "둘째" }));
  expect(await screen.findByText("둘째")).toBeTruthy();
  expect(input.value).toBe("");
});

test("지우기 단추는 그 항목의 id로 지운다", async () => {
  render(<NextQueue sessionId="s1" />);
  fireEvent.click(await screen.findByLabelText("1번째 다음 지시 지우기"));
  await waitFor(() => expect(mocked).toHaveBeenCalledWith("queue_remove", { id: "s1", itemId: 7 }));
  await waitFor(() => expect(screen.queryByText("첫째")).toBeNull());
});

test("이벤트로 바뀐 목록과 실패 사유를 보인다(다른 세션 이벤트는 무시)", async () => {
  render(<NextQueue sessionId="s1" />);
  await screen.findByText("첫째");
  handler?.({ payload: { id: "s2", items: [{ id: 1, text: "남의 것" }], error: null, rev: 5 } });
  handler?.({ payload: { id: "s1", items: [{ id: 7, text: "첫째" }], error: "승인 질문이 떴어요", rev: 6 } });
  expect(await screen.findByRole("alert")).toBeTruthy();
  expect(screen.getByRole("alert").textContent).toContain("승인 질문이 떴어요");
  expect(screen.queryByText("남의 것")).toBeNull();
});

test("가득 차면 입력을 막는다", async () => {
  mocked.mockImplementation(() => Promise.resolve({ items: Array.from({ length: MAX_QUEUE }, (_, i) => ({ id: i, text: `지시${i}` })), rev: 1, error: null }));
  render(<NextQueue sessionId="s1" />);
  await screen.findByText("지시0");
  expect((screen.getByLabelText("다음 지시 입력") as HTMLInputElement).disabled).toBe(true);
});

test("넣기 요청 중에는 다시 넣지 않고, 실패하면 쓴 글을 남긴다", async () => {
  let fail: (e: unknown) => void = () => {};
  mocked.mockImplementation((cmd: string) =>
    cmd === "queue_list" ? Promise.resolve({ items: [], error: null, rev: 0 }) : new Promise((_, reject) => { fail = reject; }));
  render(<NextQueue sessionId="s1" />);
  const input = screen.getByLabelText("다음 지시 입력") as HTMLInputElement;
  fireEvent.change(input, { target: { value: "긴 지시" } });
  fireEvent.keyDown(input, { key: "Enter" });
  fireEvent.keyDown(input, { key: "Enter" });
  expect(mocked.mock.calls.filter(([c]) => c === "queue_add").length).toBe(1);
  fail("16KiB를 넘었어요");
  expect(await screen.findByRole("alert")).toBeTruthy();
  expect(input.value).toBe("긴 지시");
});

test("늦게 온 옛 응답은 새 이벤트를 덮지 않는다", async () => {
  let answer: (v: unknown) => void = () => {};
  mocked.mockImplementation((cmd: string) =>
    cmd === "queue_list" ? new Promise((resolve) => { answer = resolve; }) : Promise.reject(new Error(cmd)));
  render(<NextQueue sessionId="s1" />);
  await waitFor(() => expect(mocked).toHaveBeenCalledWith("queue_list", { id: "s1" }));
  handler?.({ payload: { id: "s1", items: [{ id: 9, text: "새 모습" }], error: null, rev: 10 } });
  answer({ items: [{ id: 7, text: "옛 모습" }], error: null, rev: 4 });
  expect(await screen.findByText("새 모습")).toBeTruthy();
  await new Promise((r) => setTimeout(r, 0));
  expect(screen.queryByText("옛 모습")).toBeNull();
});

test("보류 이유를 한 줄로 보인다", async () => {
  render(<NextQueue sessionId="s1" />);
  await screen.findByText("첫째");
  handler?.({ payload: { id: "s1", items: [{ id: 7, text: "첫째" }], error: null, rev: 5, held: "입력 중이라 보류" } });
  expect(await screen.findByText("입력 중이라 보류")).toBeTruthy();
});
