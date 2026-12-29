import { useCallback, useEffect, useState } from "react";
import { ResolvedTheme, syncHostTheme, ThemePreference } from "../api/client";

function readInitialThemePref(): ThemePreference {
  try {
    const raw = localStorage.getItem("prabu_theme");
    if (raw === "light" || raw === "dark" || raw === "system") return raw;
  } catch {
    // ignore storage errors
  }
  return "dark";
}

function getSystemTheme(): ResolvedTheme {
  if (typeof window !== "undefined" && window.matchMedia?.("(prefers-color-scheme: light)").matches) {
    return "light";
  }
  return "dark";
}

export function useTheme(isCompact: boolean) {
  const [themePref, setThemePref] = useState<ThemePreference>(readInitialThemePref);
  const [systemTheme, setSystemTheme] = useState<ResolvedTheme>(getSystemTheme);
  const resolvedTheme: ResolvedTheme = themePref === "system" ? systemTheme : themePref;

  // Track OS theme when set to "system"
  useEffect(() => {
    const mq = window.matchMedia?.("(prefers-color-scheme: light)");
    if (!mq) return;
    const onChange = (e: MediaQueryListEvent) => setSystemTheme(e.matches ? "light" : "dark");
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);

  // Persist preference, apply data-theme, update theme-color meta, and sync Android chrome
  useEffect(() => {
    try {
      localStorage.setItem("prabu_theme", themePref);
    } catch {
      // ignore storage errors
    }
    document.documentElement.dataset.theme = resolvedTheme;
    const meta = document.querySelector('meta[name="theme-color"]');
    if (meta) {
      meta.setAttribute("content", resolvedTheme === "light" ? "#FFFFFF" : "#111112");
    }
    // The colour of the system bars also depends on whether the layout is compact.
    syncHostTheme(resolvedTheme);
  }, [themePref, resolvedTheme, isCompact]);

  const handleToggleTheme = useCallback(() => {
    setThemePref(resolvedTheme === "dark" ? "light" : "dark");
  }, [resolvedTheme]);

  return { themePref, setThemePref, resolvedTheme, handleToggleTheme };
}
