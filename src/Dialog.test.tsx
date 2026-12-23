// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, expect, test } from "vitest";
import { Dialog } from "./Dialog";

beforeAll(() => {
  HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) { this.setAttribute("open", ""); };
  HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) { this.removeAttribute("open"); };
});
afterEach(cleanup);

test("저장에 실패하면 고치던 칸으로 초점을 돌려준다", async () => {
  const onSubmit = async () => {
    // jsdom은 inert가 초점을 빼앗는 것을 흉내 내지 않는다
    (document.activeElement as HTMLElement).blur();
    throw new Error("없는 폴더예요");
  };
  render(<Dialog title="추가" submit="추가하기" onSubmit={onSubmit} onClose={() => {}}><input aria-label="폴더" data-autofocus /></Dialog>);
  const input = screen.getByLabelText("폴더");
  expect(document.activeElement).toBe(input);
  fireEvent.submit(input.closest("form")!);
  await screen.findByText("없는 폴더예요");
  expect(document.activeElement).toBe(input);
});
