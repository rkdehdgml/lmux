import { test, expect } from "vitest";
import { type MobileDevice, type MobileStatus, type MobilePermission } from "./api";

test("MobilePermission values are view or input", () => {
  const p: MobilePermission = "view";
  expect(["view", "input"]).toContain(p);
});

test("MobileDevice has required fields", () => {
  const d: MobileDevice = {
    id: "x", name: "test", tokenHash: "hash",
    permission: "input", registeredMs: 0, lastSeenMs: 0,
  };
  expect(d.permission).toBe("input");
});

test("MobileStatus serverRunning defaults false shape", () => {
  const s: MobileStatus = {
    serverRunning: false, ip: null, port: 7420, tlsOk: false, hostname: null,
  };
  expect(s.port).toBe(7420);
});
