import { StrictMode, useEffect, useMemo, useState } from "react";
import { createRoot } from "react-dom/client";
import { CssBaseline, GlobalStyles, ThemeProvider } from "@mui/material";
import { invoke } from "@tauri-apps/api/core";
import "@fontsource/roboto/400.css";
import "@fontsource/roboto/500.css";
import "@fontsource/roboto/700.css";
import "@fontsource/roboto-mono/400.css";
import "@fontsource/inter/400.css";
import "@fontsource/inter/600.css";
import "@fontsource/jetbrains-mono/400.css";
import { buildTheme } from "./theme";
import { useConfig, useTaskbarState } from "./store";
import { setLang } from "./i18n";
import Overlay from "./overlay/Overlay";
import Settings from "./settings/Settings";
import Monitor from "./monitor/Monitor";
import TopProcesses from "./processes/TopProcesses";
import Band from "./band/Band";
import Preview from "./preview/Preview";
import Planner from "./planner/Planner";
import Notify from "./planner/Notify";
import { startPlannerService } from "./planner/service";

const view = new URLSearchParams(location.search).get("view") ?? "overlay";
const transparent = view === "overlay" || view === "processes" || view === "band" || view === "preview" || view === "notify";

// The band window lives as long as the app: it runs the planner service
// (Pomodoro engine, calendar sync) for every other window.
if (view === "band") startPlannerService();

function useSystemDark() {
  const q = useMemo(() => window.matchMedia("(prefers-color-scheme: dark)"), []);
  const [dark, setDark] = useState(q.matches);
  useEffect(() => {
    const f = (e: MediaQueryListEvent) => setDark(e.matches);
    q.addEventListener("change", f);
    return () => q.removeEventListener("change", f);
  }, [q]);
  return dark;
}

function App() {
  const [cfg] = useConfig();
  // Set before children render; the key below remounts the view on change.
  setLang(cfg.system.language);
  const systemDark = useSystemDark();
  const tb = useTaskbarState();
  // Taskbar windows follow the taskbar look (light/dark) unless the user picked a theme explicitly.
  const look = tb ? { light: tb.light, accent: tb.accent } : null;
  const theme = useMemo(() => buildTheme(cfg, systemDark, look), [cfg.theme, cfg.layout.font, systemDark, look?.light, look?.accent]); // eslint-disable-line react-hooks/exhaustive-deps

  // Native Windows acrylic behind the overlay (real desktop blur).
  useEffect(() => {
    if (view !== "overlay") return;
    const c = theme.md.surfaceContainer;
    const n = parseInt(c.slice(1), 16);
    invoke("set_overlay_effect", {
      enabled: cfg.theme.acrylic && cfg.theme.bgOpacity > 0,
      color: [(n >> 16) & 255, (n >> 8) & 255, n & 255, Math.round(cfg.theme.bgOpacity * 160)],
    }).catch(() => {});
  }, [cfg.theme.acrylic, cfg.theme.bgOpacity, theme]);

  return (
    <ThemeProvider theme={theme}>
      {!transparent && <CssBaseline />}
      <GlobalStyles
        styles={{
          "html, body, #root": transparent ? { background: "transparent !important" } : { height: "100%" },
          body: { fontVariantNumeric: "tabular-nums", overflow: "hidden", margin: 0, colorScheme: theme.palette.mode, fontFamily: theme.typography.fontFamily },
          "::-webkit-scrollbar": { width: 10, height: 10 },
          "::-webkit-scrollbar-thumb": { background: theme.md.outlineVariant, borderRadius: 8, border: "2px solid transparent", backgroundClip: "padding-box" },
        }}
      />
      {view === "overlay" && <Overlay key={cfg.system.language} />}
      {view === "settings" && <Settings key={cfg.system.language} />}
      {view === "htop" && <Monitor key={cfg.system.language} />}
      {view === "processes" && <TopProcesses key={cfg.system.language} />}
      {view === "band" && <Band key={cfg.system.language} />}
      {view === "preview" && <Preview key={cfg.system.language} />}
      {view === "planner" && <Planner key={cfg.system.language} />}
      {view === "notify" && <Notify key={cfg.system.language} />}
    </ThemeProvider>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
