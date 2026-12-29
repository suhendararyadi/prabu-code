import React, { useState } from "react";
import { X } from "lucide-react";
import { OtaCheckResult } from "../api/client";

const RECOVERY_SEEN_KEY = "prabu_recovery_seen";

/** Shown until it is confirmed, also after the app was closed. */
export const RecoveryBanner: React.FC<{ notice?: string | null }> = ({ notice }) => {
  const [seen, setSeen] = useState(() => localStorage.getItem(RECOVERY_SEEN_KEY));
  if (!notice || notice === seen) return null;
  return (
    <div className="ota-banner" role="alert">
      <span className="ota-banner-text">{notice}</span>
      <button
        type="button"
        className="btn-sm btn-secondary"
        onClick={() => {
          localStorage.setItem(RECOVERY_SEEN_KEY, notice);
          setSeen(notice);
        }}
      >
        OK
      </button>
    </div>
  );
};

interface UpdateBannerProps {
  check: OtaCheckResult;
  applying: boolean;
  onApplyWeb: () => void;
  onShowSettings: () => void;
  onDismiss: () => void;
}

export const UpdateBanner: React.FC<UpdateBannerProps> = ({
  check,
  applying,
  onApplyWeb,
  onShowSettings,
  onDismiss,
}) => {
  const isWeb = check.web_update_available;
  if (!isWeb && !check.app_update_available) return null;
  return (
    <div className="ota-banner" role="status">
      <span className="ota-banner-text truncate">
        {isWeb && check.manifest.web
          ? `Web UI v${check.manifest.web.version} available`
          : `Prabu Code v${check.manifest.app?.version} available`}
      </span>
      <div className="ota-banner-actions">
        <button
          type="button"
          className="btn-sm btn-primary"
          disabled={applying}
          onClick={isWeb ? onApplyWeb : onShowSettings}
        >
          {applying ? "Updating…" : isWeb ? "Update" : "View"}
        </button>
        <button type="button" className="icon-btn" onClick={onDismiss} aria-label="Dismiss update banner">
          <X size={15} />
        </button>
      </div>
    </div>
  );
};
