// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { api, type UpdateInfo, type UpdateStatus } from "./api";
import { StartUpdate } from "./StartUpdate";

beforeAll(() => {
  HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) { this.setAttribute("open", ""); };
  HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) { this.removeAttribute("open"); };
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const ready = (more: Partial<Extract<UpdateStatus, { type: "ready" }>> = {}): UpdateStatus => ({ type: "ready", version: "9.9.9", waiting: false, failed: false, ...more });
const onNotice = vi.fn();
/** 상태를 차례로 보낸다. 앱을 켠 뒤 이벤트가 오는 것과 같다. */
function run(...statuses: UpdateStatus[]) {
  const view = (status: UpdateStatus, more: Partial<UpdateInfo> & { hold?: boolean } = {}) =>
    <StartUpdate update={{ status, updated: more.updated ?? null }} hold={more.hold ?? false} onNotice={onNotice} />;
  const { rerender } = render(view(statuses[0]));
  statuses.slice(1).forEach((s) => rerender(view(s)));
  return (status: UpdateStatus, more?: Partial<UpdateInfo> & { hold?: boolean }) => rerender(view(status, more));
}
const dialog = () => screen.queryByRole("dialog");

test("켠 뒤 첫 확인에서 새 버전을 내려받으면 창을 띄운다", () => {
  run({ type: "idle" }, { type: "checking" }, { type: "downloading", version: "9.9.9", percent: 40 });
  expect(dialog()).toBeNull();
  cleanup();
  run({ type: "idle" }, { type: "checking" }, { type: "downloading", version: "9.9.9", percent: 40 }, ready());
  expect(screen.getByRole("dialog", { name: "새 버전 v9.9.9가 나왔어요" }).textContent).toContain("실행 중인 세션과 명령은 모두 멈춰요");
});

test("화면이 늦게 떠서 이미 내려받은 뒤여도 창을 띄운다", () => {
  run(ready());
  expect(dialog()).not.toBeNull();
});

test("켤 때 새 버전이 없었으면 일하는 도중에 나온 것은 창으로 묻지 않는다", () => {
  run({ type: "checking" }, { type: "latest", checkedAt: 1 }, { type: "checking" }, ready());
  expect(dialog()).toBeNull();
});

test("켤 때 확인하지 못했으면 나중에 찾은 것은 창으로 묻지 않는다", () => {
  run({ type: "idle" }, { type: "checking" }, { type: "idle" }, { type: "checking" }, ready());
  expect(dialog()).toBeNull();
});

test("설치가 실패한 것은 첫 확인이 끝난 뒤에 다시 묻는다", () => {
  const send = run(ready({ failed: true }));
  expect(dialog()).toBeNull();
  send({ type: "checking" });
  send(ready({ failed: true }));
  expect(dialog()).not.toBeNull();
});

test("나중에를 누르면 닫고 다시 묻지 않는다", () => {
  const install = vi.spyOn(api, "updateInstall").mockResolvedValue(undefined);
  const send = run(ready());
  fireEvent.click(screen.getByRole("button", { name: "나중에" }));
  expect(dialog()).toBeNull();
  send({ type: "checking" });
  send(ready());
  expect(dialog()).toBeNull();
  expect(install).not.toHaveBeenCalled();
});

test("지금 업데이트를 누르면 설치하고, 에이전트를 기다려야 하면 알린다", async () => {
  const install = vi.spyOn(api, "updateInstall").mockResolvedValue(undefined);
  vi.spyOn(api, "updateState").mockResolvedValue({ status: ready({ waiting: true }), updated: null });
  run(ready());
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "지금 업데이트" })));
  expect(install).toHaveBeenCalledOnce();
  expect(onNotice).toHaveBeenCalledWith("일하는 에이전트가 끝나면 v9.9.9를 설치해요.");
  expect(dialog()).toBeNull();
});

test("설치를 시작하지 못하면 창에 이유를 보인다", async () => {
  vi.spyOn(api, "updateInstall").mockRejectedValue("설치할 업데이트가 없어요.");
  run(ready());
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "지금 업데이트" })));
  expect(screen.getByRole("alert").textContent).toBe("설치할 업데이트가 없어요.");
});

test("다른 창이 열려 있으면 닫힌 뒤에 띄운다", () => {
  const send = run({ type: "idle" });
  send({ type: "checking" }, { hold: true });
  send(ready(), { hold: true });
  expect(dialog()).toBeNull();
  send(ready());
  expect(dialog()).not.toBeNull();
});

test("켜면서 업데이트했으면 끝났다고 알리고 단추는 확인 하나다", () => {
  const send = run({ type: "idle" });
  send({ type: "idle" }, { updated: "9.9.9" });
  expect(screen.getByRole("dialog", { name: "v9.9.9 버전으로 업데이트했어요" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "취소" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "확인" }));
  expect(dialog()).toBeNull();
});
