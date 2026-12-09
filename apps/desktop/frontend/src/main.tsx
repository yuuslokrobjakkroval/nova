import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { ThemeProvider } from "@/lib/theme";

import "./index.css";
import App from "./App";
import { Toaster } from "@/components/ui/sonner";
import { TooltipProvider } from "@/components/ui/tooltip";
import { isDesktop } from "@/lib/platform";
import { LaunchBar } from "@/overlays/bar";
import { Hud } from "@/overlays/hud";
import { RegionPicker } from "@/overlays/region";

// The launch bar, the recording bar and the area picker are extra windows of the same app.
const view = (window as unknown as { __SCALER_VIEW__?: string }).__SCALER_VIEW__;
if (view) {
  document.documentElement.classList.add("overlay");
  document.title = view === "hud" ? "NovaScreen recording" : view === "bar" ? "NovaScreen" : "Select an area";
}

// Desktop app: no browser context menu, except on text people may want to copy.
if (isDesktop) {
  document.addEventListener("contextmenu", (e) => {
    const t = e.target as HTMLElement;
    if (!t.closest("input, textarea, .selectable, pre")) e.preventDefault();
  });
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ThemeProvider>
      <TooltipProvider delayDuration={300}>
        {view === "hud" ? <Hud /> : view === "region" ? <RegionPicker /> : view === "bar" ? <LaunchBar /> : <App />}
        {!view && <Toaster position="bottom-right" richColors closeButton />}
      </TooltipProvider>
    </ThemeProvider>
  </StrictMode>,
);

// Dev builds: let UI tests drive the store over the DevTools protocol.
if (import.meta.env.DEV) {
  void import("@/lib/store").then((m) => Object.assign(window, { __store: m.useStore }));
  void import("@/lib/editor").then((m) => Object.assign(window, { __editor: m }));
}
