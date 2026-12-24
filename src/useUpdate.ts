import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { api, type UpdateInfo, type UpdateStatus } from "./api";

const NONE: UpdateInfo = { status: { type: "idle" }, updated: null };

/** 자동 업데이트의 지금 상태. 구독한 뒤에 읽고, 그사이 온 이벤트가 더 새것이므로 읽은 값으로 덮지 않는다. */
export function useUpdate(): UpdateInfo {
  const [info, setInfo] = useState(NONE);
  useEffect(() => {
    let on = true;
    let heard = false;
    const off = listen<UpdateStatus>("update-status", ({ payload }) => {
      heard = true;
      setInfo((now) => ({ ...now, status: payload }));
    });
    off
      .then(api.updateState)
      .then((read) => on && read && setInfo((now) => (heard ? { ...now, updated: read.updated } : read)))
      .catch(() => {}); // 읽지 못하면 확인하기 전 상태로 둔다
    return () => {
      on = false;
      void off.then((f) => f());
    };
  }, []);
  return info;
}
