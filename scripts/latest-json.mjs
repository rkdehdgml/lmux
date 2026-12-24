// 자동 업데이트가 읽는 배포 정보(latest.json)를 만든다. 배포 작업(.github/workflows/ci.yml)이 쓴다.
// 사용: node scripts/latest-json.mjs <owner/repo> <설치 파일이 있는 폴더>
import { readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export function latestJson({ repo, version, signature, file, date }) {
  const signed = signature.trim();
  if (!signed) throw new Error("설치 파일의 서명이 비어 있어요");
  if (!file.includes(`_${version}_`)) throw new Error(`${file}은 ${version} 버전의 설치 파일이 아니에요`);
  return {
    version,
    pub_date: date,
    platforms: {
      "windows-x86_64": { signature: signed, url: `https://github.com/${repo}/releases/download/v${version}/${file}` },
    },
  };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [repo, dir] = process.argv.slice(2);
  const { version } = JSON.parse(readFileSync("package.json", "utf8"));
  const file = `Lmux_${version}_x64-setup.exe`;
  const signature = readFileSync(join(dir, `${file}.sig`), "utf8");
  const release = latestJson({ repo, version, signature, file, date: new Date().toISOString() });
  writeFileSync(join(dir, "latest.json"), `${JSON.stringify(release, null, 2)}\n`);
}
