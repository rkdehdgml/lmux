// @vitest-environment jsdom
import { test, expect, afterEach, vi } from "vitest";
import { render, screen, cleanup, fireEvent } from "@testing-library/react";
import SetAbout from "./SetAbout";
import pkg from "../package.json";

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
