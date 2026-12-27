import React, { useEffect } from "react";
import { Check, X } from "lucide-react";

interface BottomSheetProps {
  open: boolean;
  title?: string;
  subtitle?: string;
  onClose: () => void;
  children: React.ReactNode;
  maxWidth?: number;
  className?: string;
}

export const BottomSheet: React.FC<BottomSheetProps> = ({
  open,
  title,
  subtitle,
  onClose,
  children,
  maxWidth,
  className,
}) => {
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

  return (
    <div className="sheet-backdrop" onClick={onClose} role="dialog" aria-modal="true">
      <div
        className={`sheet-panel ${className || ""}`.trim()}
        style={maxWidth ? { maxWidth: `${maxWidth}px` } : undefined}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="sheet-handle-wrap" aria-hidden="true">
          <div className="sheet-handle" />
        </div>
        {(title || subtitle) && (
          <div className="sheet-header">
            <div className="sheet-header-text">
              {title && <div className="sheet-title">{title}</div>}
              {subtitle && <div className="sheet-subtitle">{subtitle}</div>}
            </div>
            <button
              type="button"
              className="icon-btn sheet-close-btn"
              onClick={onClose}
              aria-label="Close"
            >
              <X size={18} />
            </button>
          </div>
        )}
        <div className="sheet-body">{children}</div>
      </div>
    </div>
  );
};

interface SheetOptionRowProps {
  label: string;
  description?: string;
  icon?: React.ReactNode;
  selected?: boolean;
  badge?: string;
  badgeTone?: "ok" | "muted";
  danger?: boolean;
  disabled?: boolean;
  trailing?: React.ReactNode;
  onClick: () => void;
}

export const SheetOptionRow: React.FC<SheetOptionRowProps> = ({
  label,
  description,
  icon,
  selected,
  badge,
  badgeTone = "muted",
  danger,
  disabled,
  trailing,
  onClick,
}) => (
  <button
    type="button"
    className={`sheet-option-row ${selected ? "selected" : ""} ${danger ? "danger" : ""}`.trim()}
    onClick={onClick}
    disabled={disabled}
  >
    {icon && <span className="sheet-option-icon">{icon}</span>}
    <span className="sheet-option-content">
      <span className="sheet-option-label">{label}</span>
      {description && <span className="sheet-option-desc">{description}</span>}
    </span>
    {badge && (
      <span className={`sheet-option-badge ${badgeTone === "ok" ? "ok" : ""}`}>{badge}</span>
    )}
    {trailing}
    {selected && !trailing && (
      <span className="sheet-option-check" aria-hidden="true">
        <Check size={16} />
      </span>
    )}
  </button>
);

export const SheetSectionLabel: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <div className="sheet-section-label">{children}</div>
);
