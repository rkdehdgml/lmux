// @vitest-environment jsdom
import { render, screen, cleanup, waitFor, fireEvent } from "@testing-library/react";
import { vi, test, expect, beforeEach, afterEach } from "vitest";
import SetMobile from "./SetMobile";

vi.mock("./api", () => ({
  api: {
    mobileStatus: vi.fn().mockResolvedValue({
      serverRunning: false, ip: null, port: 7420, tlsOk: false, hostname: null,
    }),
    mobileGetDevices: vi.fn().mockResolvedValue([]),
    mobileAccessLog: vi.fn().mockResolvedValue([]),
    mobileStart: vi.fn(),
    mobileQrInfo: vi.fn().mockResolvedValue({
      url: "http://test", svg: "<svg/>", expiresInSecs: 300,
    }),
  },
}));

beforeEach(() => { vi.clearAllMocks(); });
afterEach(() => cleanup());

test("renders mobile settings heading", async () => {
  render(<SetMobile />);
  expect(await screen.findByText("모바일 · 휴대폰")).toBeTruthy();
});

test("shows server stopped badge when server not running", async () => {
  render(<SetMobile />);
  expect(await screen.findByText(/꺼짐|서버 꺼짐|미실행/)).toBeTruthy();
});

test("shows no devices message when device list empty", async () => {
  render(<SetMobile />);
  expect(await screen.findByText(/등록된 기기가 없어요|기기 없음/)).toBeTruthy();
});

test("reloads QR when countdown expires even if qrInfo was null at expiry", async () => {
  const { api: mockApi } = await import("./api");
  const mobileQrInfoMock = mockApi.mobileQrInfo as ReturnType<typeof vi.fn>;
  // First status call: server running with TLS (required for QR section to show)
  (mockApi.mobileStatus as ReturnType<typeof vi.fn>).mockResolvedValue({
    serverRunning: true, ip: "100.1.2.3", port: 7420, tlsOk: true, hostname: null,
  });
  // First QR call returns immediately with expiresInSecs: 0 to trigger reload path
  mobileQrInfoMock
    .mockResolvedValueOnce({ url: "http://test", svg: "<svg/>", expiresInSecs: 0 })
    .mockResolvedValue({ url: "http://test2", svg: "<svg2/>", expiresInSecs: 300 });

  render(<SetMobile />);

  // Wait for second QR call (reload after 1s delay)
  await waitFor(() => {
    expect(mobileQrInfoMock).toHaveBeenCalledTimes(2);
  }, { timeout: 3000 });
});

test("shows TLS warning when server running but tlsOk is false", async () => {
  const { api: mockApi } = await import("./api");
  (mockApi.mobileStatus as ReturnType<typeof vi.fn>).mockResolvedValue({
    serverRunning: true, ip: "100.1.2.3", port: 7420, tlsOk: false, hostname: null,
  });
  render(<SetMobile />);
  expect(await screen.findByText(/HTTPS가 필요해요/i)).toBeTruthy();
});

test("does not show QR section when server running but tlsOk is false", async () => {
  const { api: mockApi } = await import("./api");
  (mockApi.mobileStatus as ReturnType<typeof vi.fn>).mockResolvedValue({
    serverRunning: true, ip: "100.1.2.3", port: 7420, tlsOk: false, hostname: null,
  });
  render(<SetMobile />);
  // Wait for status to load then confirm QR expiry timer is NOT visible
  await waitFor(() => { expect(screen.queryByText(/초 후 만료/)).toBeFalsy(); });
  expect((mockApi.mobileQrInfo as ReturnType<typeof vi.fn>)).not.toHaveBeenCalled();
});

test("shows error message when server fails to start", async () => {
  const { api: mockApi } = await import("./api");
  // Reset status mock explicitly: prior tests may have set serverRunning:true,
  // which would hide the start button after status loads.
  (mockApi.mobileStatus as ReturnType<typeof vi.fn>).mockResolvedValue({
    serverRunning: false, ip: null, port: 7420, tlsOk: false, hostname: null,
  });
  (mockApi.mobileStart as ReturnType<typeof vi.fn>).mockRejectedValue(new Error("Tailscale not running"));
  render(<SetMobile />);
  const startBtn = await screen.findByRole("button", { name: /서버 켜기/ });
  fireEvent.click(startBtn);
  await waitFor(
    () => expect(screen.getByText("Tailscale not running")).toBeTruthy(),
    { timeout: 2000 },
  );
});

test("does not burst-reload QR when expiresInSecs is 0 (waits 1s before retry)", async () => {
  const { api: mockApi } = await import("./api");
  (mockApi.mobileStatus as ReturnType<typeof vi.fn>).mockResolvedValue({
    serverRunning: true, ip: "100.1.2.3", port: 7420, tlsOk: true, hostname: null,
  });
  // Always returns 0 — burst scenario
  (mockApi.mobileQrInfo as ReturnType<typeof vi.fn>).mockResolvedValue({
    url: "http://test", svg: "<svg/>", expiresInSecs: 0,
  });

  render(<SetMobile />);

  // After 200ms, should have at most 2 calls (initial + one effect re-trigger before 1s delay)
  // Before fix this was 208+ calls; after fix at most 2
  await new Promise((r) => setTimeout(r, 200));
  expect((mockApi.mobileQrInfo as ReturnType<typeof vi.fn>).mock.calls.length).toBeLessThanOrEqual(2);
});
