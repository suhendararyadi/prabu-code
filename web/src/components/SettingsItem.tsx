import React, { useEffect, useRef } from "react";
import { ChevronDown } from "lucide-react";

interface SettingsItemProps {
  mark?: React.ReactNode;
  title: string;
  detail: string;
  status?: React.ReactNode;
  /** Stays next to the row, so it can be used without opening it. */
  action?: React.ReactNode;
  open: boolean;
  onToggle: () => void;
  children: React.ReactNode;
}

/** One line in a settings list that opens to show the rest. */
export const SettingsItem: React.FC<SettingsItemProps> = ({
  mark,
  title,
  detail,
  status,
  action,
  open,
  onToggle,
  children,
}) => {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (open) ref.current?.scrollIntoView?.({ block: "nearest" });
  }, [open]);

  return (
    <div ref={ref} className={`set-item ${open ? "open" : ""}`}>
      <div className="set-row">
        <button type="button" className="set-row-main" aria-expanded={open} onClick={onToggle}>
          {mark}
          <span className="set-row-text">
            <span className="set-row-title">{title}</span>
            <span className="set-row-detail">{detail}</span>
          </span>
          {status}
          <ChevronDown size={15} className="set-chevron" />
        </button>
        {action}
      </div>
      {open && <div className="set-body">{children}</div>}
    </div>
  );
};
