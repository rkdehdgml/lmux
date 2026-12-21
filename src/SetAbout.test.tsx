// @vitest-environment jsdom
import { test, expect, afterEach } from "vitest";
import { render, screen, cleanup } from "@testing-library/react";
import SetAbout from "./SetAbout";
import pkg from "../package.json";

afterEach(() => cleanup());

test("renders app version", () => {
  render(<SetAbout />);
  // 버전을 올릴 때마다 고치지 않게 package.json의 값과 견준다.
  expect(screen.getByText(`v${pkg.version}`)).toBeTruthy();
});

test("renders license type", () => {
  render(<SetAbout />);
  expect(screen.getByText("MIT")).toBeTruthy();
});
