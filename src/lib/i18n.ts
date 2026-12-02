// Minimal i18n: English strings are the keys; PT holds Brazilian Portuguese.
// `scripts/check-i18n.mjs` fails the build if a t(...) key has no translation.
import { PT } from "./i18n.pt";

export type Lang = "en" | "pt-BR";
export type LangSetting = "auto" | Lang;

let current: Lang = "en";

export function resolveLang(setting: string | undefined | null): Lang {
  if (setting === "en" || setting === "pt-BR") return setting;
  const nav = typeof navigator !== "undefined" ? navigator.language || "" : "";
  return nav.toLowerCase().startsWith("pt") ? "pt-BR" : "en";
}

export function setLang(l: Lang) {
  current = l;
  document.documentElement.lang = l;
}

export const getLang = () => current;

/** Translate an English UI string; `{name}` placeholders are filled from `vars`. */
export function t(en: string, vars?: Record<string, string | number>): string {
  let s = current === "pt-BR" ? PT[en] ?? en : en;
  if (vars) for (const [k, v] of Object.entries(vars)) s = s.split(`{${k}}`).join(String(v));
  return s;
}

/** Labels that come from the backend as stable keys (tags, moods, score components, categories). */
const KEYED: Record<string, string> = {
  // highlight tags
  "close-up": "close-up", "artist visible": "artista visível", "high energy": "alta energia", calm: "calmo", dark: "escuro",
  colorful: "colorido", "one take": "take único", "fast cuts": "cortes rápidos", "loud moment": "momento forte",
  // music categories
  "Melodic Rap": "Rap melódico", Aggressive: "Agressiva", Atmospheric: "Atmosférica", Nostalgic: "Nostálgica", Electronic: "Eletrônica",
  // music moods
  // source categories without a discovery-category label
  "user footage": "seu footage", "User-provided": "arquivo próprio", "music video": "clipe",
  "big drops": "drops fortes", bright: "brilhante", busy: "agitado", chill: "tranquilo", hard: "pesado", "heavy bass": "grave pesado", warm: "quente",
};
export const tk = (key: string) => (current === "pt-BR" ? KEYED[key] ?? key : key);

const SCORE_LABELS: Record<string, string> = {
  hook: "Impact in the first 3 seconds", quality: "Visual quality", artist: "Person on screen + source match", motion: "Movement",
  rhythm: "Visual rhythm", retention: "Retention (no dead moments)", vertical: "Format fit", music: "Music compatibility",
};
export const scoreLabel = (key: string, fallback: string) => (SCORE_LABELS[key] ? t(SCORE_LABELS[key]) : fallback);

const CATEGORY_LABELS: Record<string, string> = {
  live: "Live performances", concert: "Concert footage", backstage: "Backstage", interview: "Interviews", appearance: "Public appearances",
  festival: "Festival performances", studio: "Studio sessions", documentary: "Documentary footage", photoshoot: "Photoshoots", events: "Music events",
};
export const categoryLabel = (key: string, fallback: string) => (CATEGORY_LABELS[key] ? t(CATEGORY_LABELS[key]) : fallback);

export const fmtDate = (iso: string) => new Date(iso).toLocaleString(current === "pt-BR" ? "pt-BR" : "en-US");
