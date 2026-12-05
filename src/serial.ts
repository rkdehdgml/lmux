/** 한 번에 하나만 보내고, 기다리는 동안 들어온 값은 마지막 것만 남긴다. */
export function latestOnly<T>(send: (value: T) => Promise<unknown>) {
  let next: { value: T } | undefined;
  let running: Promise<void> | undefined;
  const drain = async () => {
    // 마지막 전송이 실패했을 때만 알린다. 실패해도 기다리던 값은 보낸다.
    let failed: { error: unknown } | undefined;
    while (next) {
      const { value } = next;
      next = undefined;
      try {
        await send(value);
        failed = undefined;
      } catch (error) {
        failed = { error };
      }
    }
    running = undefined;
    if (failed) throw failed.error;
  };
  return (value: T): Promise<void> => {
    next = { value };
    return (running ??= drain());
  };
}

/**
 * 한 번에 하나만 돌리고, 도는 동안 들어온 호출은 끝난 뒤 한 번만 더 돌린다.
 * 응답이 뒤섞이지 않고(순서대로 하나씩), 이벤트가 잦아도 요청이 쌓이지 않는다.
 * `limitMs` 안에 끝나지 않으면 포기해 다음 호출이 막히지 않게 한다.
 * 포기한 실행의 늦은 결과는 `run`이 `stale()`을 보고 버린다.
 */
export function coalesced(run: (stale: () => boolean) => Promise<unknown>, limitMs = 30_000): () => void {
  let running = false;
  let again = false;
  const go = (): void => {
    if (running) {
      again = true;
      return;
    }
    running = true;
    let stale = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const limit = new Promise<void>((resolve) => {
      timer = setTimeout(() => {
        stale = true;
        resolve();
      }, limitMs);
    });
    // async로 감싸 `run`의 동기 예외도 실패로 처리한다.
    Promise.race([(async () => run(() => stale))(), limit])
      .catch(() => {})
      .finally(() => {
        clearTimeout(timer);
        running = false;
        if (again) {
          again = false;
          go();
        }
      });
  };
  return go;
}
