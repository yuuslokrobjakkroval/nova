// The same React app runs inside the Tauri desktop window and in a browser against
// scaler-server (apps/server). Everything that differs branches on this.
export const isDesktop = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
export const isWeb = !isDesktop;
