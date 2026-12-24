// @vitest-environment jsdom
import { test, expect, afterEach, beforeEach, vi } from "vitest";
import { act, render, screen, cleanup, fireEvent } from "@testing-library/react";
import { api, DEFAULT_SETTINGS, type UpdateStatus } from "./api";
import About from "./SetAbout";
import pkg from "../package.json";

const events = vi.hoisted(() => new Map<string, (event: { payload: unknown }) => void>());
vi.mock("@tauri-apps/api/event", () => ({
  listen: (name: string, handler: (event: { payload: unknown }) => void) => {
    events.set(name, handler);
    return Promise.resolve(() => events.delete(name));
  },
}));

const onChange = vi.fn();
const SetAbout = () => <About settings={DEFAULT_SETTINGS} onChange={onChange} />;
/** 이 상태에서 화면을 연다. */
async function open(status: UpdateStatus) {
  vi.spyOn(api, "updateState").mockResolvedValue({ status, updated: null });
  render(<SetAbout />);
  await act(async () => {});
}

beforeEach(() => {
  onChange.mockClear();
  vi.spyOn(api, "updateState").mockResolvedValue({ status: { type: "idle" }, updated: null });
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

test("renders app version", () => {
  render(<SetAbout />);
  // 버전을 올릴 때마다 고치지 않게 package.json의 값과 견준다.
  expect(screen.getByText(`v${pkg.version}`)).toBeTruthy();
});

test("renders license type", () => {
  render(<SetAbout />);
  expect(screen.getByText("MIT")).toBeTruthy();
});

/** jsdom에는 clipboard가 없어서 넣어 준다. */
const stubClipboard = (writeText: () => Promise<void>) =>
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });

test("실제 저장소 주소를 보여 주고 복사한다", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  stubClipboard(writeText);
  const { container } = render(<SetAbout />);

  expect(screen.getByText("github.com/rkdehdgml/lmux")).toBeTruthy();
  expect(container.textContent).not.toContain("[아이디]");
  fireEvent.click(screen.getByLabelText("저장소 주소 복사"));

  expect(await screen.findByText("복사됨 ✓")).toBeTruthy();
  expect(writeText).toHaveBeenCalledWith("https://github.com/rkdehdgml/lmux");
});

test("주소를 복사하지 못하면 알려 준다", async () => {
  stubClipboard(vi.fn().mockRejectedValue(new Error("x")));
  render(<SetAbout />);

  fireEvent.click(screen.getByLabelText("저장소 주소 복사"));

  expect((await screen.findByRole("alert")).textContent).toContain("복사하지 못했어요");
});

test("업데이트 확인을 누르면 찾아서 내려받는다", async () => {
  const check = vi.spyOn(api, "updateCheck").mockResolvedValue(undefined);
  await open({ type: "idle" });
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "업데이트 확인" })));
  expect(check).toHaveBeenCalledWith(true);
});

test("자동 업데이트를 껐으면 확인만 하고, 찾으면 내려받을지 묻는다", async () => {
  const check = vi.spyOn(api, "updateCheck").mockResolvedValue(undefined);
  vi.spyOn(api, "updateState").mockResolvedValue({ status: { type: "available", version: "9.9.9" }, updated: null });
  render(<About settings={{ ...DEFAULT_SETTINGS, autoUpdate: false }} onChange={onChange} />);
  await act(async () => {});
  expect(screen.getByRole("status").textContent).toContain("새 버전 v9.9.9");
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "업데이트 확인" })));
  expect(check).toHaveBeenLastCalledWith(false);
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "내려받기" })));
  expect(check).toHaveBeenLastCalledWith(true);
});

test("확인하지 못하면 이유를 보이고, 다시 누르면 지운다", async () => {
  vi.spyOn(api, "updateCheck").mockRejectedValueOnce("인터넷 연결을 확인해 주세요.").mockResolvedValue(undefined);
  await open({ type: "idle" });
  const button = screen.getByRole("button", { name: "업데이트 확인" });
  await act(async () => void fireEvent.click(button));
  expect(screen.getByRole("alert").textContent).toBe("인터넷 연결을 확인해 주세요.");
  await act(async () => void fireEvent.click(button));
  expect(screen.queryByRole("alert")).toBeNull();
});

test("상태가 바뀌는 대로 글이 바뀌고, 도는 동안에는 다시 누를 수 없다", async () => {
  await open({ type: "idle" });
  const button = () => screen.getByRole<HTMLButtonElement>("button", { name: "업데이트 확인" });
  const send = (payload: UpdateStatus) => act(async () => events.get("update-status")!({ payload }));
  await send({ type: "checking" });
  expect(screen.getByRole("status").textContent).toContain("확인하고 있어요");
  expect(button().disabled).toBe(true);
  await send({ type: "downloading", version: "9.9.9", percent: 45 });
  expect(screen.getByRole("status").textContent).toBe("v9.9.9를 내려받고 있어요 · 45%");
  await send({ type: "latest", checkedAt: Date.now() });
  expect(screen.getByRole("status").textContent).toBe("✓ 최신 버전이에요 · 방금 확인");
  expect(button().disabled).toBe(false);
});

test("지금 설치는 세션이 멈춘다고 알리고 한 번 더 눌러야 시작한다", async () => {
  const install = vi.spyOn(api, "updateInstall").mockResolvedValue(undefined);
  await open({ type: "ready", version: "9.9.9", waiting: false, failed: false });
  expect(screen.getByRole("status").textContent).toContain("다음에 켤 때 설치돼요");
  fireEvent.click(screen.getByRole("button", { name: "지금 설치" }));
  expect(install).not.toHaveBeenCalled();
  expect(screen.getByRole("group", { name: "지금 설치할까요?" }).textContent).toContain("모두 멈춰요");
  fireEvent.click(screen.getByRole("button", { name: "취소" }));
  expect(screen.queryByRole("group", { name: "지금 설치할까요?" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "지금 설치" }));
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "껐다 켜서 설치" })));
  expect(install).toHaveBeenCalledOnce();
});

test("에이전트를 기다리는 동안에는 설치를 취소할 수 있다", async () => {
  const cancel = vi.spyOn(api, "updateCancel").mockResolvedValue(undefined);
  await open({ type: "ready", version: "9.9.9", waiting: true, failed: false });
  expect(screen.getByRole("status").textContent).toContain("일하는 에이전트가 끝나면");
  expect(screen.queryByRole("button", { name: "지금 설치" })).toBeNull();
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "설치 취소" })));
  expect(cancel).toHaveBeenCalledOnce();
});

test("설치가 실패했으면 다음에 켤 때 된다고 하지 않고 다시 설치하게 한다", async () => {
  await open({ type: "ready", version: "9.9.9", waiting: false, failed: true });
  expect(screen.getByRole("status").textContent).toBe("v9.9.9를 설치하지 못했어요. 다시 설치해 주세요.");
  expect(screen.getByRole("button", { name: "다시 설치" })).toBeTruthy();
});

test("설치 파일로 설치하지 않은 앱에서는 확인할 수 없다", async () => {
  await open({ type: "unsupported" });
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "업데이트 확인" }).disabled).toBe(true);
  expect(screen.getByRole("status").textContent).toContain("설치 파일로 설치한");
});

test("자동 업데이트와 미루기를 켜고 끈다", async () => {
  await open({ type: "idle" });
  const auto = screen.getByRole("switch", { name: "자동 업데이트" });
  expect(auto.getAttribute("aria-checked")).toBe("true");
  fireEvent.click(auto);
  expect(onChange).toHaveBeenLastCalledWith({ autoUpdate: false });
  fireEvent.click(screen.getByRole("switch", { name: "작업 중 설치 미루기" }));
  expect(onChange).toHaveBeenLastCalledWith({ deferUpdate: false });
});
