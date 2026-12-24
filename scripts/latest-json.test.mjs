import { expect, test } from "vitest";
import conf from "../src-tauri/tauri.conf.json";
import { latestJson } from "./latest-json.mjs";

const base = { repo: "rkdehdgml/lmux", version: "0.3.3", signature: "c2ln\n", file: "Lmux_0.3.3_x64-setup.exe", date: "2026-12-24T00:00:00Z" };

test("앱이 읽는 모양으로 버전·서명·그 버전의 주소를 적는다", () => {
  expect(latestJson(base)).toEqual({
    version: "0.3.3",
    pub_date: "2026-12-24T00:00:00Z",
    platforms: {
      "windows-x86_64": {
        signature: "c2ln",
        url: "https://github.com/rkdehdgml/lmux/releases/download/v0.3.3/Lmux_0.3.3_x64-setup.exe",
      },
    },
  });
});

test("앱이 보는 저장소에 올린다", () => {
  expect(conf.plugins.updater.endpoints[0].startsWith(`https://github.com/${base.repo}/releases/latest/`)).toBe(true);
});

test("서명이 비었거나 다른 버전의 설치 파일이면 만들지 않는다", () => {
  expect(() => latestJson({ ...base, signature: " \n" })).toThrow("서명");
  expect(() => latestJson({ ...base, file: "Lmux_0.3.2_x64-setup.exe" })).toThrow("0.3.3");
});
