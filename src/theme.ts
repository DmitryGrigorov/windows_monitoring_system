// Material You (MD3) dynamic color → MUI theme.
// A seed color is expanded with HCT tonal palettes (material-color-utilities,
// the same engine Android uses) into MD3 color roles, then mapped onto MUI.

import { createTheme, Theme } from "@mui/material/styles";
import {
  argbFromHex,
  Hct,
  hexFromArgb,
  MaterialDynamicColors as C,
  SchemeTonalSpot,
  DynamicScheme,
} from "@material/material-color-utilities";
import type { Config } from "./config";

export interface MdRoles {
  primary: string;
  onPrimary: string;
  primaryContainer: string;
  onPrimaryContainer: string;
  secondary: string;
  secondaryContainer: string;
  onSecondaryContainer: string;
  tertiary: string;
  tertiaryContainer: string;
  error: string;
  errorContainer: string;
  surface: string;
  surfaceDim: string;
  surfaceContainerLowest: string;
  surfaceContainerLow: string;
  surfaceContainer: string;
  surfaceContainerHigh: string;
  surfaceContainerHighest: string;
  onSurface: string;
  onSurfaceVariant: string;
  outline: string;
  outlineVariant: string;
  // Semantic data colors (htop / pressure / thresholds)
  good: string;
  warn: string;
  bad: string;
  user: string;
  kernel: string;
  io: string;
  low: string;
}

declare module "@mui/material/styles" {
  interface Theme {
    md: MdRoles;
  }
  interface ThemeOptions {
    md?: MdRoles;
  }
}

export function tonalPalette(seed: string, dark: boolean): string[] {
  const s = new SchemeTonalSpot(Hct.fromInt(argbFromHex(seed)), dark, 0);
  return [0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 95, 99, 100].map((t) => hexFromArgb(s.primaryPalette.tone(t)));
}

function roles(scheme: DynamicScheme, dark: boolean, steam: boolean): MdRoles {
  const g = (c: { getArgb(s: DynamicScheme): number }) => hexFromArgb(c.getArgb(scheme));
  const r: MdRoles = {
    primary: g(C.primary),
    onPrimary: g(C.onPrimary),
    primaryContainer: g(C.primaryContainer),
    onPrimaryContainer: g(C.onPrimaryContainer),
    secondary: g(C.secondary),
    secondaryContainer: g(C.secondaryContainer),
    onSecondaryContainer: g(C.onSecondaryContainer),
    tertiary: g(C.tertiary),
    tertiaryContainer: g(C.tertiaryContainer),
    error: g(C.error),
    errorContainer: g(C.errorContainer),
    surface: g(C.surface),
    surfaceDim: g(C.surfaceDim),
    surfaceContainerLowest: g(C.surfaceContainerLowest),
    surfaceContainerLow: g(C.surfaceContainerLow),
    surfaceContainer: g(C.surfaceContainer),
    surfaceContainerHigh: g(C.surfaceContainerHigh),
    surfaceContainerHighest: g(C.surfaceContainerHighest),
    onSurface: g(C.onSurface),
    onSurfaceVariant: g(C.onSurfaceVariant),
    outline: g(C.outline),
    outlineVariant: g(C.outlineVariant),
    good: dark ? "#7BDA8F" : "#1E8E3E",
    warn: dark ? "#FFC266" : "#B06000",
    bad: dark ? "#FF8A80" : "#C5221F",
    user: dark ? "#7BDA8F" : "#188038",
    kernel: dark ? "#FF8A80" : "#D93025",
    io: dark ? "#6DD5E8" : "#00838F",
    low: dark ? "#8AB4F8" : "#1A57C9",
  };
  if (steam) {
    // SteamOS / Big Picture palette: near-black blue surfaces, Steam blue accent.
    Object.assign(r, {
      primary: "#1A9FFF",
      onPrimary: "#00121F",
      primaryContainer: "#0B3A5E",
      onPrimaryContainer: "#CDE5FF",
      secondaryContainer: "#2A3442",
      onSecondaryContainer: "#DCE3EE",
      surface: "#0E141B",
      surfaceDim: "#0B1016",
      surfaceContainerLowest: "#090D12",
      surfaceContainerLow: "#131A22",
      surfaceContainer: "#171D25",
      surfaceContainerHigh: "#1F2630",
      surfaceContainerHighest: "#2A313C",
      onSurface: "#E6EBF1",
      onSurfaceVariant: "#9AA6B4",
      outline: "#5B6573",
      outlineVariant: "#2E3742",
      user: "#59BF40",
      good: "#59BF40",
    });
  }
  return r;
}

/** What the Windows taskbar looks like (from the `taskbar` thread). */
export interface TaskbarLook {
  light: boolean;
  accent: string | null;
}

export function isDarkMode(mode: Config["theme"]["mode"], systemDark: boolean, tb?: TaskbarLook | null) {
  if (mode === "taskbar") return tb ? !tb.light : systemDark;
  return mode === "dark" || mode === "steamos" || (mode === "system" && systemDark);
}

export function buildTheme(cfg: Config, systemDark: boolean, tb?: TaskbarLook | null): Theme {
  const dark = isDarkMode(cfg.theme.mode, systemDark, tb);
  const steam = cfg.theme.mode === "steamos";
  const seed = steam ? "#1A9FFF" : cfg.theme.mode === "taskbar" && tb?.accent ? tb.accent : cfg.theme.seed;
  const scheme = new SchemeTonalSpot(Hct.fromInt(argbFromHex(seed)), dark, 0);
  const md = roles(scheme, dark, steam);
  const font = `"${cfg.layout.font}", "Roboto", "Segoe UI Variable", "Segoe UI", system-ui, sans-serif`;

  return createTheme({
    md,
    palette: {
      mode: dark ? "dark" : "light",
      primary: { main: md.primary, contrastText: md.onPrimary },
      secondary: { main: md.secondary },
      error: { main: md.error },
      warning: { main: md.warn },
      success: { main: md.good },
      info: { main: md.io },
      background: { default: md.surface, paper: md.surfaceContainer },
      text: { primary: md.onSurface, secondary: md.onSurfaceVariant },
      divider: md.outlineVariant,
    },
    shape: { borderRadius: 12 },
    typography: {
      fontFamily: font,
      button: { textTransform: "none", fontWeight: 500, letterSpacing: 0.1 },
    },
    components: {
      MuiCssBaseline: {
        styleOverrides: { body: { fontVariantNumeric: "tabular-nums" } },
      },
      MuiPaper: { styleOverrides: { root: { backgroundImage: "none" } } },
      MuiButton: { styleOverrides: { root: { borderRadius: 20, paddingInline: 18 } } },
      MuiToggleButton: {
        styleOverrides: {
          root: {
            borderRadius: 20,
            textTransform: "none",
            "&.Mui-selected": { backgroundColor: md.secondaryContainer, color: md.onSecondaryContainer },
          },
        },
      },
      MuiChip: { styleOverrides: { root: { borderRadius: 8 } } },
      MuiTab: { styleOverrides: { root: { textTransform: "none", fontWeight: 500, minHeight: 48 } } },
      MuiSwitch: {
        styleOverrides: {
          root: { padding: 8 },
          track: { borderRadius: 14 },
          thumb: { boxShadow: "none" },
        },
      },
      MuiTooltip: {
        styleOverrides: {
          tooltip: {
            backgroundColor: md.surfaceContainerHighest,
            color: md.onSurface,
            fontSize: 12,
            borderRadius: 8,
            boxShadow: "0 2px 8px rgba(0,0,0,.3)",
          },
        },
      },
      MuiDialog: { styleOverrides: { paper: { borderRadius: 28, backgroundColor: md.surfaceContainerHigh } } },
      MuiMenu: { styleOverrides: { paper: { borderRadius: 8, backgroundColor: md.surfaceContainer } } },
      MuiTableCell: { styleOverrides: { root: { borderColor: md.outlineVariant } } },
    },
  });
}

/** `#rrggbb` + alpha → rgba() */
export function alpha(hex: string, a: number) {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
}
