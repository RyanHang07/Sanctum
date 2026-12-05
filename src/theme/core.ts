import { contrast, mix, onColor, readable, rgb } from "./color";
import { RETIRED, finishTheme } from "./finish";
import { SANCTUM_DARK, type Palette, type Theme } from "./palette";

// The themes (decided 2026-10-29): Sanctum Dark (the design tokens) and twelve more, each
// built from its own published colors. A theme names its surfaces, text, accent (which
// becomes the sealed color), event and broken colors, and the four lights of each mesh
// (held: sealed and the held page; ember: in an event). The rest (tints, lines, accent text,
// text on the accent) is derived so every theme clears the same contrast bar (themes.test.ts).
// Colors only: fonts, spacing, and the mark never change with the theme.

// This module holds what every window needs at startup: the derivation and Sanctum's own two
// themes. The full catalog (themes.ts, with the OpenCode themes) loads when a picker opens or
// when the saved theme is one of its own.

export interface Base {
  id: string;
  name: string;
  scheme: "dark" | "light";
  app: string;
  sidebar: string;
  panel: string;
  raised: string;
  line: string;
  lineInput: string;
  text: string;
  text2: string;
  muted: string;
  faint: string;
  /** The theme's accent: the sealed color. */
  accent: string;
  event: string;
  broken: string;
  held: [string, string, string, string];
  ember: [string, string, string, string];
}

const WHITE = "#FFFFFF";
const BLACK = "#000000";
const rgba = (c: string, a: number) => `rgba(${rgb(c).join(", ")}, ${a})`;

export function derive(b: Base): Theme {
  const dark = b.scheme === "dark";
  const away = dark ? WHITE : BLACK; // toward more contrast against the surfaces
  // The sealed fill carries text (Enter focus): white or the theme's dark, whichever reads; a
  // mid accent that suits neither is deepened (or lifted) until one does.
  const darkInk = dark ? b.app : b.text;
  let sealed = b.accent;
  let on = onColor(sealed, WHITE, darkInk);
  if (contrast(on, sealed) < 4.5) sealed = readable(sealed, [on], 4.5, on === WHITE ? BLACK : WHITE);
  on = onColor(sealed, WHITE, darkInk);

  const sealedTint = mix(b.app, sealed, dark ? 0.17 : 0.1);
  const sealedText = readable(sealed, [b.app, b.panel, sealedTint], 4.5, away);
  const brokenTint = mix(b.app, b.broken, dark ? 0.14 : 0.09);
  const shade = dark ? "#05060A" : "#12151C";

  const p: Palette = {
    app: b.app,
    sidebar: b.sidebar,
    panel: b.panel,
    "panel-footer": mix(b.panel, b.app, 0.5),
    raised: b.raised,
    line: b.line,
    "line-soft": mix(b.line, b.panel, 0.5),
    "line-input": b.lineInput,
    text: b.text,
    "text-2": b.text2,
    muted: b.muted,
    faint: b.faint,
    payoff: mix(b.text2, b.muted, 0.6),
    sealed,
    "sealed-text": sealedText,
    "sealed-text-hover": mix(sealedText, away, 0.35),
    "sealed-on": on,
    "sealed-tint": sealedTint,
    "sealed-line": mix(b.app, sealed, dark ? 0.45 : 0.35),
    event: readable(b.event, [b.app, b.panel], 3, away),
    "event-tint": mix(b.app, b.event, dark ? 0.13 : 0.1),
    "event-line": mix(b.app, b.event, dark ? 0.4 : 0.35),
    open: b.text,
    "held-1": b.held[0],
    "held-2": b.held[1],
    "held-3": b.held[2],
    "held-4": b.held[3],
    "ember-1": b.ember[0],
    "ember-2": b.ember[1],
    "ember-3": b.ember[2],
    "ember-4": b.ember[3],
    locked: mix(b.faint, b.app, 0.25),
    toast: dark ? mix(b.raised, b.line, 0.3) : b.panel,
    "check-line": mix(b.lineInput, b.muted, 0.3),
    broken: b.broken,
    "broken-tint": brokenTint,
    "broken-text": readable(b.broken, [b.app, b.panel, brokenTint], 4.5, away),
    "broken-line": mix(b.app, b.broken, dark ? 0.4 : 0.35),
    "heat-1": mix(b.panel, sealed, 0.25),
    "heat-2": mix(b.panel, sealed, 0.5),
    "heat-3": mix(b.panel, sealed, 0.8),
    scrim: rgba(shade, dark ? 0.66 : 0.32),
    "shadow-toast": `0 12px 32px ${rgba(shade, dark ? 0.45 : 0.16)}`,
    "shadow-dialog": `0 24px 64px ${rgba(shade, dark ? 0.55 : 0.22)}`,
    "shadow-lift": `0 8px 20px -10px ${rgba(shade, dark ? 0.7 : 0.28)}`,
  };
  return { id: b.id, name: b.name, scheme: b.scheme, palette: p };
}

const SANCTUM_LIGHT: Base = {
  id: "sanctum-light",
  name: "Sanctum Light",
  scheme: "light",
  app: "#F7F8FA",
  sidebar: "#F0F2F5",
  panel: "#FFFFFF",
  raised: "#EEF0F4",
  line: "#E2E5EB",
  lineInput: "#D2D7E0",
  text: "#12151C",
  text2: "#394050",
  muted: "#5D6678",
  faint: "#8A93A6",
  accent: "#2F5BFF",
  event: "#E0502E",
  broken: "#D93036",
  held: ["#1F3FD9", "#2F5BFF", "#6A4CFF", "#12A8C9"],
  ember: ["#C8402A", "#FF8A6B", "#D9466A", "#F2A33A"],
};

/** Sanctum Dark and Sanctum Light, through the theme pass (finish.ts): the themes a new install shows. */
export const CORE_THEMES: Theme[] = [SANCTUM_DARK, derive(SANCTUM_LIGHT)].map(finishTheme);

let all: Theme[] | null = null;
let loading: Promise<Theme[]> | null = null;

/** The full catalog registers itself here when its module runs (themes.ts). */
export function registerThemes(list: Theme[]): void {
  all = list;
}

export const themesLoaded = (): boolean => all !== null;

/** The themes known now: the full catalog once loaded, else Sanctum's own two. */
export const currentThemes = (): Theme[] => all ?? CORE_THEMES;

/** Loads the full catalog (once). */
export function loadThemes(): Promise<Theme[]> {
  if (all) return Promise.resolve(all);
  return (loading ??= import("./themes").then(
    (m) => m.THEMES,
    (e: unknown) => {
      loading = null;
      throw e;
    },
  ));
}

/** A theme by id among the themes known now; a retired theme's id opens the theme that replaced it. */
export const findTheme = (id: string | null | undefined): Theme | undefined => {
  const want = id ? (RETIRED[id] ?? id) : id;
  return currentThemes().find((t) => t.id === want);
};
