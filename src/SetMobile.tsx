import { useEffect, useRef, useState } from "react";
import { api, type MobileDevice, type MobilePermission, type MobileStatus, type QrInfo, type AccessEntry } from "./api";

function formatTs(ms: number): string {
  const d = new Date(ms);
  return `${d.toLocaleDateString("ko-KR")} ${d.toLocaleTimeString("ko-KR", { hour: "2-digit", minute: "2-digit" })}`;
}

export default function SetMobile() {
  const [status, setStatus] = useState<MobileStatus | null>(null);
  const [devices, setDevices] = useState<MobileDevice[]>([]);
  const [log, setLog] = useState<AccessEntry[]>([]);
  const [qrInfo, setQrInfo] = useState<QrInfo | null>(null);
  const [countdown, setCountdown] = useState(0);
  const [qrReloadTick, setQrReloadTick] = useState(0);
  const [startError, setStartError] = useState<string | null>(null);
  const countdownRef = useRef<ReturnType<typeof setInterval> | undefined>(undefined);

  const loadStatus = () =>
    api.mobileStatus().then(setStatus).catch(() => {});
  const loadDevices = () =>
    api.mobileGetDevices().then((d) => setDevices(d ?? [])).catch(() => {});
  const loadLog = () =>
    api.mobileAccessLog().then((entries) => setLog((entries ?? []).slice(0, 20))).catch(() => {});
  const loadQr = () =>
    api.mobileQrInfo().then((qi) => {
      setQrInfo(qi);
      setCountdown(qi.expiresInSecs);
      if (qi.expiresInSecs <= 0) setTimeout(() => setQrReloadTick((t) => t + 1), 1000);
    }).catch(() => {});

  useEffect(() => {
    loadStatus();
    loadDevices();
    loadLog();
  }, []);

  useEffect(() => {
    if (!status?.serverRunning || !status?.tlsOk) { setQrInfo(null); return; }
    loadQr();
  }, [status?.serverRunning, status?.tlsOk]);

  useEffect(() => {
    clearInterval(countdownRef.current);
    if (countdown <= 0 && status?.serverRunning && status?.tlsOk) { loadQr(); return; }
    if (countdown > 0) {
      countdownRef.current = setInterval(() => {
        setCountdown((c) => {
          if (c <= 1) { clearInterval(countdownRef.current); return 0; }
          return c - 1;
        });
      }, 1000);
    }
    return () => clearInterval(countdownRef.current);
  }, [countdown, status?.serverRunning, status?.tlsOk, qrReloadTick]);

  const handleStartServer = async () => {
    setStartError(null);
    try {
      await api.mobileStart();
    } catch (e) {
      setStartError(e instanceof Error ? e.message : String(e));
      return;
    }
    await loadStatus();
    loadDevices();
    loadLog();
  };

  const handleSetPermission = async (deviceId: string, permission: MobilePermission) => {
    await api.mobileSetPermission(deviceId, permission).catch(() => {});
    loadDevices();
  };

  const handleRevoke = async (deviceId: string) => {
    await api.mobileRevokeDevice(deviceId).catch(() => {});
    loadDevices();
  };

  const serverRunning = status?.serverRunning ?? false;
  const tlsOk = status?.tlsOk ?? false;

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 22 }}>
      <div>
        <h2 style={{ margin: "0 0 4px", fontSize: 22, fontWeight: 700 }}>모바일 · 휴대폰</h2>
        <p style={{ margin: 0, fontSize: 13, color: "var(--muted)" }}>
          Tailscale 사설망을 통해 휴대폰에서 Lmux 세션을 보고 입력할 수 있어요.
        </p>
      </div>

      {/* 연결 상태 */}
      <section>
        <h3 style={{ margin: "0 0 8px", fontSize: 14, fontWeight: 600, color: "var(--text)" }}>연결 상태</h3>
        <div className="settings-card">
          <div className="settings-item">
            <span style={{ flex: 1 }}>
              모바일 서버
              <br />
              <span style={{ fontSize: 12, color: "var(--dim)" }}>
                {status?.ip ? `${status.ip}:${status.port}` : `포트 ${status?.port ?? 7420}`}
              </span>
            </span>
            <span
              style={{
                display: "inline-flex", alignItems: "center", padding: "2px 8px",
                borderRadius: 5, fontSize: 11, fontWeight: 600,
                background: serverRunning ? "color-mix(in srgb, var(--done) 10%, var(--surface))" : "var(--surface-2)",
                color: serverRunning ? "var(--done)" : "var(--muted)",
              }}
            >
              {serverRunning ? "켜짐" : "꺼짐"}
            </span>
          </div>
          {!serverRunning && (
            <div className="settings-item">
              <span style={{ flex: 1, color: "var(--muted)", fontSize: 13 }}>
                서버를 켜면 Tailscale 사설망에서만 접속할 수 있어요.
              </span>
              <button className="btn primary" onClick={handleStartServer}>서버 켜기</button>
            </div>
          )}
          {!serverRunning && startError && (
            <div className="settings-item" style={{ color: "var(--error)", fontSize: 13 }}>
              {startError}
            </div>
          )}
        </div>
      </section>

      {/* TLS 경고 */}
      {serverRunning && !tlsOk && (
        <section>
          <h3 style={{ margin: "0 0 8px", fontSize: 14, fontWeight: 600, color: "var(--text)" }}>새 기기 페어링</h3>
          <div className="settings-card">
            <div className="settings-item" style={{ color: "var(--error)", fontSize: 13, flexDirection: "column", alignItems: "flex-start", gap: 4 }}>
              <span>HTTPS가 필요해요.</span>
              <span style={{ color: "var(--muted)" }}>
                <code>tailscale cert</code>로 TLS 인증서를 발급한 뒤 서버를 재시작하세요.
              </span>
            </div>
          </div>
        </section>
      )}

      {/* QR 코드 */}
      {serverRunning && tlsOk && (
        <section>
          <h3 style={{ margin: "0 0 8px", fontSize: 14, fontWeight: 600, color: "var(--text)" }}>새 기기 페어링</h3>
          <div className="settings-card">
            {qrInfo ? (
              <div className="settings-item" style={{ alignItems: "flex-start", gap: 20 }}>
                <div
                  style={{ width: 144, height: 144, background: "#fff", borderRadius: 10, padding: 10, boxSizing: "border-box", flexShrink: 0 }}
                  dangerouslySetInnerHTML={{ __html: qrInfo.svg }}
                />
                <div style={{ flex: 1, minWidth: 0, display: "flex", flexDirection: "column", gap: 8 }}>
                  <div style={{ fontSize: 13 }}>
                    휴대폰 카메라로 QR 코드를 스캔하거나 아래 주소에 접속하세요.
                  </div>
                  <code style={{ fontSize: 12, color: "var(--dim)", wordBreak: "break-all" }}>{qrInfo.url}</code>
                  <div style={{ fontSize: 12, color: countdown <= 30 ? "var(--waiting)" : "var(--dim)" }}>
                    {countdown}초 후 만료
                  </div>
                </div>
              </div>
            ) : (
              <div className="settings-item">
                <span style={{ color: "var(--muted)", fontSize: 13 }}>QR 코드 준비 중…</span>
              </div>
            )}
          </div>
        </section>
      )}

      {/* 등록된 기기 */}
      <section>
        <h3 style={{ margin: "0 0 8px", fontSize: 14, fontWeight: 600, color: "var(--text)" }}>등록된 기기</h3>
        <div className="settings-card">
          {devices.length === 0 ? (
            <div className="settings-item" style={{ color: "var(--muted)", fontSize: 13 }}>
              등록된 기기가 없어요
            </div>
          ) : (
            devices.map((device) => (
              <div key={device.id} className="settings-item" style={{ flexWrap: "wrap", gap: 10 }}>
                <span style={{ flex: 1, minWidth: 150 }}>
                  {device.name}
                  <br />
                  <span style={{ fontSize: 12, color: "var(--dim)" }}>
                    등록 {formatTs(device.registeredMs)}
                  </span>
                </span>
                <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                  <div style={{ display: "flex", gap: 2, background: "var(--bg)", borderRadius: 8, padding: 3 }}>
                    <button
                      className="btn"
                      style={{
                        padding: "4px 10px", fontSize: 12,
                        background: device.permission === "view" ? "var(--control)" : "transparent",
                        color: device.permission === "view" ? "var(--text)" : "var(--muted)",
                      }}
                      onClick={() => handleSetPermission(device.id, "view")}
                    >보기</button>
                    <button
                      className="btn"
                      style={{
                        padding: "4px 10px", fontSize: 12,
                        background: device.permission === "input" ? "var(--control)" : "transparent",
                        color: device.permission === "input" ? "var(--text)" : "var(--muted)",
                      }}
                      onClick={() => handleSetPermission(device.id, "input")}
                    >입력</button>
                  </div>
                  <button
                    className="btn"
                    style={{ background: "color-mix(in srgb, var(--error) 16%, var(--surface))", color: "var(--error)", padding: "4px 10px", fontSize: 12 }}
                    onClick={() => handleRevoke(device.id)}
                  >해제</button>
                </div>
              </div>
            ))
          )}
        </div>
      </section>

      {/* 접속 기록 */}
      {log.length > 0 && (
        <section>
          <h3 style={{ margin: "0 0 8px", fontSize: 14, fontWeight: 600, color: "var(--text)" }}>접속 기록</h3>
          <div className="settings-card">
            {log.map((entry, i) => (
              <div key={i} className="settings-item" style={{ fontSize: 12, gap: 8, flexWrap: "wrap" }}>
                <span style={{ color: "var(--dim)", flex: "none" }}>{formatTs(entry.timestampMs)}</span>
                <span style={{ flex: 1, minWidth: 100 }}>{entry.deviceName}</span>
                <span style={{ color: "var(--muted)" }}>{entry.action}</span>
                <span className="mono" style={{ color: "var(--dim)", maxWidth: 200, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                  {entry.target}
                </span>
              </div>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
