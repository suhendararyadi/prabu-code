import React, { useEffect, useLayoutEffect, useState } from "react";
import { createPortal } from "react-dom";
import { BottomSheet } from "./BottomSheet";

const GAP = 8;
const NARROW = "(max-width: 639px)";

interface PopoverProps {
  open: boolean;
  title: string;
  anchor: React.RefObject<HTMLElement>;
  width?: number;
  onClose: () => void;
  children: React.ReactNode;
}

/** A menu right above its button, or a bottom sheet on a narrow screen. */
export const Popover: React.FC<PopoverProps> = ({
  open,
  title,
  anchor,
  width = 320,
  onClose,
  children,
}) => {
  const [place, setPlace] = useState<React.CSSProperties | null>(null);
  const [narrow, setNarrow] = useState(() => window.matchMedia(NARROW).matches);

  useLayoutEffect(() => {
    if (!open) return;
    const update = () => {
      setNarrow(window.matchMedia(NARROW).matches);
      const rect = anchor.current?.getBoundingClientRect();
      if (!rect) return;
      setPlace({
        width,
        left: Math.max(GAP, Math.min(rect.left, window.innerWidth - width - GAP)),
        bottom: window.innerHeight - rect.top + GAP,
        maxHeight: Math.max(160, rect.top - GAP * 2),
      });
    };
    update();
    window.addEventListener("resize", update);
    return () => window.removeEventListener("resize", update);
  }, [open, anchor, width]);

  useEffect(() => {
    if (!open || narrow) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, narrow, onClose]);

  if (narrow) {
    return (
      <BottomSheet open={open} title={title} onClose={onClose}>
        {children}
      </BottomSheet>
    );
  }
  if (!open || !place) return null;
  return createPortal(
    <div className="popover-layer" onClick={onClose}>
      <div
        className="popover"
        role="dialog"
        aria-label={title}
        style={place}
        onClick={(e) => e.stopPropagation()}
      >
        {children}
      </div>
    </div>,
    document.body
  );
};
