// Light / dark / system theme, kept in localStorage. Same API shape as next-themes'
// useTheme (theme, setTheme, resolvedTheme), without its inline script.

import { createContext, useContext, useEffect, useState, type ReactNode } from "react";

export type Theme = "dark" | "light" | "system";
const KEY = "scaler.theme";

interface Ctx {
  theme: Theme;
  resolvedTheme: "dark" | "light";
  setTheme: (t: string) => void;
}

const ThemeContext = createContext<Ctx>({ theme: "dark", resolvedTheme: "dark", setTheme: () => {} });

const media = () => window.matchMedia("(prefers-color-scheme: dark)");

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [theme, setThemeState] = useState<Theme>(() => (localStorage.getItem(KEY) as Theme) || "dark");
  const [systemDark, setSystemDark] = useState(() => media().matches);

  useEffect(() => {
    const m = media();
    const on = (e: MediaQueryListEvent) => setSystemDark(e.matches);
    m.addEventListener("change", on);
    return () => m.removeEventListener("change", on);
  }, []);

  const resolvedTheme = theme === "system" ? (systemDark ? "dark" : "light") : theme;
  useEffect(() => {
    const root = document.documentElement;
    root.classList.remove("dark", "light");
    root.classList.add(resolvedTheme);
    // Arc UI components read the theme from data-theme.
    root.dataset.theme = resolvedTheme;
    root.style.colorScheme = resolvedTheme;
  }, [resolvedTheme]);

  const setTheme = (t: string) => {
    const next = (["dark", "light", "system"].includes(t) ? t : "dark") as Theme;
    localStorage.setItem(KEY, next);
    setThemeState(next);
  };

  return <ThemeContext.Provider value={{ theme, resolvedTheme, setTheme }}>{children}</ThemeContext.Provider>;
}

export const useTheme = () => useContext(ThemeContext);
