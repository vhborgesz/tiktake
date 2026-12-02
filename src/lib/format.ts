import { t } from "./i18n";
export const ts = (t: number) => {
  const s = Math.max(0, Math.floor(t));
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = s % 60;
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}` : `${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}`;
};

export const bytes = (n: number | null | undefined) => {
  if (!n && n !== 0) return "—";
  const u = ["B", "KB", "MB", "GB"];
  let i = 0, v = n;
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
  return `${v.toFixed(v < 10 && i > 0 ? 1 : 0)} ${u[i]}`;
};

export const basename = (p: string) => p.split(/[\\/]/).pop() || p;
export const dirname = (p: string) => p.replace(/[\\/][^\\/]*$/, "");
export const join = (a: string, b: string) => (a.includes("\\") ? `${a.replace(/\\$/, "")}\\${b}` : `${a.replace(/\/$/, "")}/${b}`);
export const pct = (v: number) => `${Math.round(v * 100)}%`;

const PLATFORMS: Record<string, string> = {
  youtube: "YouTube", wikimediaCommons: "Wikimedia Commons", internetArchive: "Internet Archive", directUrl: "Direct URL", localFile: "Your file",
};
export const platformLabel = (p: string) => t(PLATFORMS[p] ?? p);

export const scoreTone = (s: number) => (s >= 80 ? "text-accent" : s >= 60 ? "text-ink" : "text-muted");
