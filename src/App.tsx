import { Clapperboard, Film, Repeat2, Settings as Cog, AlertTriangle } from "lucide-react";
import { useStore, type Page } from "./lib/store";
import Generate from "./pages/Generate";
import Results from "./pages/Results";
import Convert from "./pages/Convert";
import Settings from "./pages/Settings";
import { t, getLang } from "./lib/i18n";

const NAV: { id: Page; label: string; icon: typeof Film }[] = [
  { id: "generate", label: "Generate", icon: Clapperboard },
  { id: "results", label: "Results", icon: Film },
  { id: "convert", label: "Convert", icon: Repeat2 },
];

export default function App() {
  const { page, setPage, run, info, toasts } = useStore();
  return (
    <div className="flex h-full">
      <aside className="flex w-[76px] shrink-0 flex-col items-center border-r border-line bg-base py-5">
        <img src="/logo.svg" alt="TikTake" className="mb-8 h-9 w-9" />
        <nav className="flex flex-1 flex-col gap-2">
          {NAV.map(({ id, label, icon: Icon }) => (
            <button key={id} onClick={() => setPage(id)} title={t(label)}
              className={`group relative flex w-14 flex-col items-center gap-1 rounded-xl py-2.5 transition ${page === id ? "bg-raised text-ink" : "text-faint hover:text-soft"}`}>
              {page === id && <span className="absolute left-[-10px] top-1/2 h-6 w-[3px] -translate-y-1/2 rounded-r bg-accent" />}
              <Icon size={19} strokeWidth={1.7} />
              <span className="text-[9.5px] font-semibold uppercase tracking-[0.12em]">{t(label)}</span>
              {id === "generate" && run.running && <span className="absolute right-2 top-2 h-1.5 w-1.5 rounded-full bg-accent animate-pulse-dot" />}
            </button>
          ))}
        </nav>
        <button onClick={() => setPage("settings")} title={t("Settings")}
          className={`relative flex w-14 flex-col items-center gap-1 rounded-xl py-2.5 transition ${page === "settings" ? "bg-raised text-ink" : "text-faint hover:text-soft"}`}>
          <Cog size={19} strokeWidth={1.7} />
          <span className="text-[9.5px] font-semibold uppercase tracking-[0.12em]">{getLang() === "pt-BR" ? "Ajustes" : "Settings"}</span>
          {info && !info.ffmpeg.ok && <span className="absolute right-2 top-2 h-1.5 w-1.5 rounded-full bg-warn" />}
        </button>
      </aside>

      <main className="relative flex-1 overflow-hidden bg-void">
        {info && !info.ffmpeg.ok && (
          <button onClick={() => setPage("settings")} className="absolute left-1/2 top-3 z-30 flex -translate-x-1/2 items-center gap-2 rounded-full border border-warn/40 bg-warn/10 px-4 py-1.5 text-xs text-warn">
            <AlertTriangle size={13} /> {t("FFmpeg not found — required for analysis and export. Open Settings.")}
          </button>
        )}
        <div className={page === "generate" ? "h-full" : "hidden"}><Generate /></div>
        {page === "results" && <Results />}
        {page === "convert" && <Convert />}
        {page === "settings" && <Settings />}
      </main>

      <div className="pointer-events-none fixed bottom-5 right-5 z-50 flex flex-col gap-2">
        {toasts.map((t) => (
          <div key={t.id} className={`pointer-events-auto max-w-sm rounded-xl border px-4 py-3 text-sm shadow-xl animate-rise ${t.tone === "error" ? "border-accent/50 bg-[#1a0b0d] text-[#ffb3b9]" : t.tone === "ok" ? "border-ok/30 bg-panel text-ink" : "border-line-strong bg-panel text-soft"}`}>
            {t.text}
          </div>
        ))}
      </div>
    </div>
  );
}
