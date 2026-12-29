import { useCallback, useEffect, useRef, useState } from "react";
import { api, OtaCheckResult, OtaProgressEvent, OtaStatus, reloadHostWebApp } from "../api/client";

const OTA_RECHECK_MS = 10 * 60 * 1000;

export function useUpdates(notify: (message: string) => void) {
  const [otaStatus, setOtaStatus] = useState<OtaStatus | null>(null);
  const [otaCheck, setOtaCheck] = useState<OtaCheckResult | null>(null);
  const [otaProgress, setOtaProgress] = useState<OtaProgressEvent | null>(null);
  const [dismissedUpdate, setDismissedUpdate] = useState<string | null>(null);
  const [otaApplyingWeb, setOtaApplyingWeb] = useState(false);
  const lastOtaCheckRef = useRef(0);

  // Dismissing the banner hides this update, not the ones after it.
  const offeredUpdate = otaCheck
    ? `${otaCheck.manifest.app?.version} ${otaCheck.manifest.web?.version}`
    : null;

  const autoCheckOta = useCallback(async () => {
    lastOtaCheckRef.current = Date.now();
    try {
      const st = await api.otaStatus();
      setOtaStatus(st);
      if (st.last_check) {
        setOtaCheck(st.last_check);
      }
      if (st.auto_check && st.feed_url.trim()) {
        const res = await api.otaCheck();
        setOtaCheck(res);
        const refreshed = await api.otaStatus();
        setOtaStatus(refreshed);
      }
    } catch {
      // stay silent when offline or the feed is unreachable
    }
  }, []);

  // The app can stay open for days, so look for updates again while it is in use.
  useEffect(() => {
    const recheck = () => {
      if (
        document.visibilityState === "visible" &&
        lastOtaCheckRef.current > 0 &&
        Date.now() - lastOtaCheckRef.current > OTA_RECHECK_MS
      ) {
        autoCheckOta();
      }
    };
    document.addEventListener("visibilitychange", recheck);
    const timer = window.setInterval(recheck, 60 * 1000);
    return () => {
      document.removeEventListener("visibilitychange", recheck);
      window.clearInterval(timer);
    };
  }, [autoCheckOta]);

  const handleQuickApplyWebOta = useCallback(async () => {
    setOtaApplyingWeb(true);
    try {
      const res = await api.otaApplyWeb();
      notify(`Web UI updated to v${res.web_version}. Reloading…`);
      window.setTimeout(() => reloadHostWebApp(), 350);
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : "Failed applying Web UI update");
      setOtaApplyingWeb(false);
    }
  }, [notify]);

  return {
    otaStatus,
    setOtaStatus,
    otaCheck,
    setOtaCheck,
    otaProgress,
    setOtaProgress,
    otaApplyingWeb,
    updateOffered: dismissedUpdate !== offeredUpdate,
    dismissUpdate: () => setDismissedUpdate(offeredUpdate),
    showUpdateAgain: () => setDismissedUpdate(null),
    autoCheckOta,
    handleQuickApplyWebOta,
  };
}
