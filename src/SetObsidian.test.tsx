// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import SetObsidian from "./SetObsidian";
import { linkTarget, renderNote } from "./obsidianMd";

const invoke = vi.fn();
const openDialog = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: (...a: unknown[]) => openDialog(...a) }));
afterEach(() => { cleanup(); invoke.mockReset(); openDialog.mockReset(); });

const lesson = { id: "AI작업법/실수기록/a.md", title: "a", scope: "전체", project: "", when: "엑셀을 셀 때", dont: "추측 분류", instead: "보고", status: "확인됨", recur: 1, hash: "h", approved: false };
function setup(info: { root: string | null; installed: boolean }) {
  invoke.mockImplementation((cmd: string, a: Record<string, unknown>) => {
    switch (cmd) {
      case "vault_get": return Promise.resolve(info);
      case "vault_set_root": return Promise.resolve({ root: a.path });
      case "vault_list": return Promise.resolve(a.dir === "" ? [{ name: "시작.md", rel: "시작.md", isDir: false }, { name: "해결", rel: "해결", isDir: true }] : [{ name: "사례.md", rel: "해결/사례.md", isDir: false }]);
      case "vault_read": return Promise.resolve({ rel: a.rel, props: { 상태: "확인됨" }, raw: "---\n상태: 확인됨\n---\n원문 " + a.rel, hash: "h1", body: a.rel === "시작.md" ? "# 시작\n- [[사례|별칭]]" : "# 사례 본문" });
      case "vault_resolve_link": return Promise.resolve(a.link === "사례" ? "해결/사례.md" : null);
      case "lessons_list": return Promise.resolve([lesson]);
      default: return Promise.resolve();
    }
  });
  render(<SetObsidian />);
}

test("미설치여도 경로를 지정할 수 있고 설치 링크가 보인다", async () => {
  setup({ root: null, installed: false });
  const link = await screen.findByText(/다운로드 페이지 열기/);
  expect(link.getAttribute("href")).toBe("https://obsidian.md/download");
  fireEvent.change(screen.getByLabelText("보관함(Vault) 경로"), { target: { value: "D:\\v" } });
  fireEvent.click(screen.getByText("경로 확인"));
  expect(await screen.findByText("✓ 확인됨")).toBeTruthy();
  expect(await screen.findByText("시작.md")).toBeTruthy();
});

test("찾아보기로 폴더를 고르면 칸을 채우고 바로 경로를 확인한다", async () => {
  setup({ root: null, installed: true });
  openDialog.mockResolvedValue("D:\\Obsidian\\업무");
  fireEvent.click(await screen.findByText("찾아보기"));
  expect(await screen.findByText("✓ 확인됨")).toBeTruthy();
  expect(openDialog).toHaveBeenCalledWith(expect.objectContaining({ directory: true, multiple: false }));
  expect(invoke).toHaveBeenCalledWith("vault_set_root", { path: "D:\\Obsidian\\업무" });
  expect((screen.getByLabelText("보관함(Vault) 경로") as HTMLInputElement).value).toBe("D:\\Obsidian\\업무");
  expect(screen.queryByText(/설치되어 있지 않아요/)).toBeNull();
});

test("찾아보기를 취소하거나 창이 실패하면 안내만 하고 경로 확인은 하지 않는다", async () => {
  setup({ root: null, installed: false });
  openDialog.mockResolvedValue(null);
  fireEvent.click(await screen.findByText("찾아보기"));
  expect(await screen.findByText("폴더 선택을 취소했어요")).toBeTruthy();
  openDialog.mockRejectedValue("거절");
  fireEvent.click(screen.getByText("찾아보기"));
  expect(await screen.findByText(/폴더 선택 창을 열지 못했어요/)).toBeTruthy();
  expect(invoke).not.toHaveBeenCalledWith("vault_set_root", expect.anything());
});

test("노트를 열고 위키링크를 따라간다(별칭 제거)", async () => {
  setup({ root: "D:\\v", installed: true });
  fireEvent.click(await screen.findByText("시작.md"));
  fireEvent.click(await screen.findByText("별칭"));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("vault_resolve_link", { fromRel: "시작.md", link: "사례" }));
  expect(await screen.findByText("사례 본문")).toBeTruthy();
});

test("규칙: 확인 누르면 lesson_approve", async () => {
  setup({ root: "D:\\v", installed: true });
  fireEvent.click(await screen.findByText("실수 규칙 관리"));
  fireEvent.click(await screen.findByRole("button", { name: "확인" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("lesson_approve", { id: lesson.id, expectedHash: "h" }));
});

test("규칙 확인이 거절되면 목록을 다시 읽고 안내한다", async () => {
  setup({ root: "D:\\v", installed: true });
  const base = invoke.getMockImplementation()!;
  invoke.mockImplementation((cmd: string, a: Record<string, unknown>) => (cmd === "lesson_approve" ? Promise.reject("내용이 바뀌었어요") : base(cmd, a)));
  fireEvent.click(await screen.findByText("실수 규칙 관리"));
  fireEvent.click(await screen.findByRole("button", { name: "확인" }));
  expect((await screen.findByRole("alert")).textContent).toContain("새로 불러왔어요");
});

test("위키링크 이름 추출", () => {
  expect(linkTarget("노트|별칭")).toBe("노트");
  expect(linkTarget("노트#제목")).toBe("노트");
  expect(renderNote("<script>x</script>", () => {})).toHaveLength(1);
});

test("편집 후 저장하면 원문·해시로 쓰기를 부르고, 충돌 메시지는 그대로 보여 준다", async () => {
  setup({ root: "D:\\v", installed: true });
  fireEvent.click(await screen.findByText("시작.md"));
  fireEvent.click(await screen.findByText("편집"));
  const ta = (await screen.findByLabelText("노트 원문")) as HTMLTextAreaElement;
  expect(ta.value).toContain("---\n상태: 확인됨");
  fireEvent.change(ta, { target: { value: "새 원문" } });
  const prev = invoke.getMockImplementation()!;
  invoke.mockImplementation((c: string, a: Record<string, unknown>) =>
    c === "vault_write_note" ? Promise.reject("다른 곳에서 바뀌었어요. 다시 열어 주세요") : prev(c, a));
  fireEvent.click(screen.getByText("저장"));
  expect(await screen.findByText(/다른 곳에서 바뀌었어요/)).toBeTruthy();
  expect(invoke).toHaveBeenCalledWith("vault_write_note", { root: "D:\\v", rel: "시작.md", text: "새 원문", expectedHash: "h1" });
  expect(screen.getByLabelText("노트 원문")).toBeTruthy(); // 편집 상태 유지
  invoke.mockImplementation((c: string, a: Record<string, unknown>) => (c === "vault_write_note" ? Promise.resolve("h2") : prev(c, a)));
  fireEvent.click(screen.getByText("저장"));
  await waitFor(() => expect(screen.queryByLabelText("노트 원문")).toBeNull());
});

test("변경이 있으면 다른 노트로 가기 전에 인라인 확인을 거친다", async () => {
  setup({ root: "D:\\v", installed: true });
  const confirm = vi.spyOn(window, "confirm");
  fireEvent.click(await screen.findByText("시작.md"));
  fireEvent.click(await screen.findByText("편집"));
  fireEvent.change(screen.getByLabelText("노트 원문"), { target: { value: "바꿈" } });
  fireEvent.click(await screen.findByText(/📁 해결/));
  fireEvent.click(await screen.findByText("사례.md"));
  expect(await screen.findByText(/저장하지 않은 변경이 있어요/)).toBeTruthy();
  fireEvent.click(screen.getByText("계속 편집"));
  expect((screen.getByLabelText("노트 원문") as HTMLTextAreaElement).value).toBe("바꿈");
  fireEvent.click(screen.getByText("취소"));
  fireEvent.click(screen.getByText("버리고 이동"));
  await waitFor(() => expect(screen.queryByLabelText("노트 원문")).toBeNull());
  expect(confirm).not.toHaveBeenCalled();
});

test("변경 없이 취소하면 확인 없이 닫힌다", async () => {
  setup({ root: "D:\\v", installed: true });
  fireEvent.click(await screen.findByText("시작.md"));
  fireEvent.click(await screen.findByText("편집"));
  fireEvent.click(screen.getByText("취소"));
  expect(screen.queryByText(/저장하지 않은 변경/)).toBeNull();
  expect(screen.queryByLabelText("노트 원문")).toBeNull();
});

test("저장 중에는 입력이 잠기고(읽기 전용) 저장 버튼 중복 클릭이 막힌다", async () => {
  setup({ root: "D:\\v", installed: true });
  fireEvent.click(await screen.findByText("시작.md"));
  fireEvent.click(await screen.findByText("편집"));
  fireEvent.change(await screen.findByLabelText("노트 원문"), { target: { value: "바꿈" } });
  const prev = invoke.getMockImplementation()!;
  let done!: (h: string) => void;
  invoke.mockImplementation((c: string, a: Record<string, unknown>) => (c === "vault_write_note" ? new Promise((r) => { done = r; }) : prev(c, a)));
  fireEvent.click(screen.getByText("저장"));
  await waitFor(() => expect((screen.getByLabelText("노트 원문") as HTMLTextAreaElement).readOnly).toBe(true));
  expect((screen.getByText("저장") as HTMLButtonElement).disabled).toBe(true);
  fireEvent.click(screen.getByText("저장"));
  done("h2");
  await waitFor(() => expect(screen.queryByLabelText("노트 원문")).toBeNull());
  expect(invoke.mock.calls.filter((c) => c[0] === "vault_write_note")).toHaveLength(1);
});

test("늦게 온 노트 열기 응답은 편집 중인 내용을 덮어쓰지 않는다", async () => {
  setup({ root: "D:\\v", installed: true });
  fireEvent.click(await screen.findByText("시작.md"));
  await screen.findByText("편집");
  const prev = invoke.getMockImplementation()!;
  let late!: (n: unknown) => void;
  invoke.mockImplementation((c: string, a: Record<string, unknown>) => (c === "vault_read" ? new Promise((r) => { late = r; }) : prev(c, a)));
  fireEvent.click(screen.getByText(/📁 해결/));
  fireEvent.click(await screen.findByText("사례.md")); // 응답이 늦는 읽기 시작
  fireEvent.click(screen.getByText("편집")); // 그 사이 편집 시작
  fireEvent.change(await screen.findByLabelText("노트 원문"), { target: { value: "내 편집" } });
  late({ rel: "해결/사례.md", props: {}, raw: "늦은 원문", hash: "z", body: "늦은 본문" });
  await new Promise((r) => setTimeout(r, 20));
  expect((screen.getByLabelText("노트 원문") as HTMLTextAreaElement).value).toBe("내 편집");
});

test("편집 중 보관함 경로를 바꾸면 확인을 거치고, 쓰기에는 편집을 시작한 보관함이 실린다", async () => {
  setup({ root: "D:\\v", installed: true });
  fireEvent.click(await screen.findByText("시작.md"));
  fireEvent.click(await screen.findByText("편집"));
  fireEvent.change(await screen.findByLabelText("노트 원문"), { target: { value: "바꿈" } });
  fireEvent.change(screen.getByLabelText("보관함(Vault) 경로"), { target: { value: "D:\\other" } });
  fireEvent.click(screen.getByText("경로 확인"));
  expect(await screen.findByText(/버리고 보관함을 바꿀까요/)).toBeTruthy();
  expect(invoke).not.toHaveBeenCalledWith("vault_set_root", expect.anything());
  fireEvent.click(screen.getByText("버리고 변경"));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("vault_set_root", { path: "D:\\other" }));
  await waitFor(() => expect(screen.queryByLabelText("노트 원문")).toBeNull());
});

test("규칙은 확인 필요와 전달 중으로 나눠 보인다", async () => {
  setup({ root: "D:\\v", installed: true });
  fireEvent.click(await screen.findByText("실수 규칙 관리"));
  const need = await screen.findByLabelText("확인이 필요해요");
  expect(need.textContent).toContain(lesson.dont);
  expect(screen.queryByLabelText("에이전트에게 전달 중")).toBeNull();
});
