import React, { useCallback, useEffect, useRef, useState } from "react";

/** Which parts of the window are open, for the width of the screen. */
export function usePanes() {
  const [isCompact, setIsCompact] = useState(() =>
    typeof window !== "undefined" ? window.innerWidth < 960 : false
  );
  const [isNarrowInspector, setIsNarrowInspector] = useState(() =>
    typeof window !== "undefined" ? window.innerWidth < 1200 : false
  );
  const [centerMode, setCenterMode] = useState<"chat" | "terminal" | "preview">("chat");
  const [terminalMounted, setTerminalMounted] = useState(false);
  const [previewMounted, setPreviewMounted] = useState(false);
  const [splitMode, setSplitMode] = useState(false);
  const [splitRightPane, setSplitRightPane] = useState<"terminal" | "preview">("terminal");
  const [showSidebar, setShowSidebar] = useState(() =>
    typeof window !== "undefined" ? window.innerWidth >= 960 : true
  );
  const [showInspector, setShowInspector] = useState(() =>
    typeof window !== "undefined" ? window.innerWidth >= 1280 : false
  );
  const [inspectorMounted, setInspectorMounted] = useState(() =>
    typeof window !== "undefined" ? window.innerWidth >= 1280 : false
  );
  const swipeStartRef = useRef<{ x: number; y: number; ignored: boolean } | null>(null);

  // Track breakpoints cleanly.
  useEffect(() => {
    const onResize = () => {
      const compact = window.innerWidth < 960;
      const narrow = window.innerWidth < 1200;
      setIsCompact(compact);
      setIsNarrowInspector(narrow);
    };
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  // Track visualViewport height so Android soft keyboard resizes the shell cleanly.
  useEffect(() => {
    const vv = window.visualViewport;
    const apply = () => {
      const h = vv ? Math.round(vv.height) : window.innerHeight;
      document.documentElement.style.setProperty("--app-height", `${h}px`);
    };
    apply();
    if (vv) {
      vv.addEventListener("resize", apply);
      vv.addEventListener("scroll", apply);
    }
    window.addEventListener("resize", apply);
    return () => {
      if (vv) {
        vv.removeEventListener("resize", apply);
        vv.removeEventListener("scroll", apply);
      }
      window.removeEventListener("resize", apply);
    };
  }, []);

  // Lazily mount the inspector pane on first open.
  useEffect(() => {
    if (showInspector) setInspectorMounted(true);
  }, [showInspector]);

  // Mobile edge-swipe gestures (skip inside horizontal scrollers & terminal).
  const handleTouchStart = (e: React.TouchEvent<HTMLDivElement>) => {
    if (!isCompact || e.touches.length !== 1) return;
    const t = e.touches[0];
    const target = e.target as HTMLElement | null;
    const ignored = !!target?.closest(
      ".terminal-surface, .md-table-wrap, .md-code-pre, .horizontal-scroll, .modifier-bar, .settings-tabs"
    );
    swipeStartRef.current = { x: t.clientX, y: t.clientY, ignored };
  };

  const handleTouchEnd = (e: React.TouchEvent<HTMLDivElement>) => {
    if (!isCompact || !swipeStartRef.current || e.changedTouches.length !== 1) return;
    const start = swipeStartRef.current;
    swipeStartRef.current = null;
    if (start.ignored) return;
    const t = e.changedTouches[0];
    const dx = t.clientX - start.x;
    const dy = Math.abs(t.clientY - start.y);
    if (dy > 52) return;

    if (!showSidebar && !showInspector && start.x <= 28 && dx >= 56) {
      setShowSidebar(true);
    } else if (showSidebar && dx <= -56) {
      setShowSidebar(false);
    } else if (showInspector && isNarrowInspector && dx >= 56) {
      setShowInspector(false);
    }
  };

  const showTerminal = useCallback(() => {
    setTerminalMounted(true);
    if (splitMode && !isCompact) {
      setSplitRightPane("terminal");
    } else {
      setCenterMode("terminal");
    }
  }, [splitMode, isCompact]);

  const handleOpenPreview = useCallback(() => {
    setPreviewMounted(true);
    if (splitMode && !isCompact) {
      setSplitRightPane("preview");
    } else {
      setCenterMode("preview");
    }
  }, [splitMode, isCompact]);

  const handleToggleSplit = useCallback(() => {
    if (!splitMode) {
      if (centerMode === "preview") {
        setSplitRightPane("preview");
        setPreviewMounted(true);
      } else {
        setSplitRightPane("terminal");
        setTerminalMounted(true);
      }
      setCenterMode("chat");
      setSplitMode(true);
    } else {
      setSplitMode(false);
    }
  }, [splitMode, centerMode]);

  const isSplit = splitMode && !isCompact;
  const terminalVisible = isSplit ? splitRightPane === "terminal" : centerMode === "terminal";
  const previewVisible = isSplit ? splitRightPane === "preview" : centerMode === "preview";

  const closeOnCompact = () => {
    if (isCompact) setShowSidebar(false);
  };

  return {
    isCompact,
    isNarrowInspector,
    centerMode,
    setCenterMode,
    isSplit,
    setSplitMode,
    splitRightPane,
    setSplitRightPane,
    terminalMounted,
    setTerminalMounted,
    terminalVisible,
    previewMounted,
    setPreviewMounted,
    previewVisible,
    showSidebar,
    setShowSidebar,
    closeOnCompact,
    showInspector,
    setShowInspector,
    inspectorMounted,
    setInspectorMounted,
    showTerminal,
    handleOpenPreview,
    handleToggleSplit,
    handleTouchStart,
    handleTouchEnd,
  };
}
