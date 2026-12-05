import { describe, expect, test, it, vi } from "vitest";
import { coalesced, latestOnly } from "./serial";

test("보내는 동안 들어온 값은 마지막 것만 순서대로 보낸다", async () => {
  const sent: number[] = [];
  let release = () => {};
  const send = latestOnly((n: number) => {
    sent.push(n);
    return new Promise<void>((resolve) => (release = resolve));
  });
  const done = send(1);
  void send(2);
  void send(3);
  expect(sent).toEqual([1]);
  release();
  await new Promise((resolve) => setTimeout(resolve));
  expect(sent).toEqual([1, 3]);
  release();
  await done;
});

test("보내다 실패해도 기다리던 값은 보낸다", async () => {
  const sent: number[] = [];
  const send = latestOnly(async (n: number) => {
    sent.push(n);
    if (n === 1) throw new Error("fail");
  });
  const first = send(1);
  void send(2).catch(() => {});
  await first.catch(() => {});
  expect(sent).toEqual([1, 2]);
});

test("실패한 뒤에도 다음 값을 보낸다", async () => {
  const sent: number[] = [];
  const send = latestOnly(async (n: number) => {
    sent.push(n);
    if (n === 1) throw new Error("fail");
  });
  await expect(send(1)).rejects.toThrow("fail");
  await send(2);
  expect(sent).toEqual([1, 2]);
});

describe("coalesced", () => {
  it("도는 동안의 호출은 끝난 뒤 한 번만 더 돌리고, 끝난 응답은 항상 반영된다", async () => {
    const done: number[] = [];
    let n = 0;
    const releases: (() => void)[] = [];
    const go = coalesced(
      () =>
        new Promise<void>((resolve) => {
          const mine = ++n;
          releases.push(() => {
            done.push(mine);
            resolve();
          });
        }),
    );
    go();
    go();
    go();
    expect(n).toBe(1);
    releases[0]();
    await new Promise((r) => setTimeout(r, 0));
    expect(n).toBe(2); // 겹친 세 번이 한 번으로 합쳐져 다음에 돈다
    releases[1]();
    await new Promise((r) => setTimeout(r, 0));
    expect(n).toBe(2);
    expect(done).toEqual([1, 2]);
  });

  it("끝나지 않는 실행은 시간이 지나면 포기하고 늦은 결과를 버리게 한다", async () => {
    vi.useFakeTimers();
    const stales: (() => boolean)[] = [];
    const go = coalesced((stale) => {
      stales.push(stale);
      return new Promise(() => {});
    }, 1000);
    go();
    go();
    await vi.advanceTimersByTimeAsync(1000);
    expect(stales.length).toBe(2);
    expect(stales[0]()).toBe(true);
    expect(stales[1]()).toBe(false);
    vi.useRealTimers();
  });

  it("동기 예외가 나도 다음 호출은 돈다", async () => {
    let calls = 0;
    const go = coalesced(() => {
      calls += 1;
      throw new Error("x");
    });
    go();
    await new Promise((r) => setTimeout(r, 0));
    go();
    await new Promise((r) => setTimeout(r, 0));
    expect(calls).toBe(2);
  });

  it("실패해도 다음 호출은 돈다", async () => {
    let calls = 0;
    const go = coalesced(() => (++calls === 1 ? Promise.reject(new Error("x")) : Promise.resolve()));
    go();
    await new Promise((r) => setTimeout(r, 0));
    go();
    await new Promise((r) => setTimeout(r, 0));
    expect(calls).toBe(2);
  });
});
