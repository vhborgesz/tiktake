import { useRef, useState } from "react";
import { Check, Music2, Pause, Play } from "lucide-react";
import { fileSrc, type Highlight } from "../lib/api";
import { platformLabel, ts } from "../lib/format";
import { useStore } from "../lib/store";
import { Badge, ScoreRing } from "./ui";
import { t, tk } from "../lib/i18n";

export function HighlightMini({ h }: { h: Highlight }) {
  return (
    <div className={`${h.width > h.height ? "w-[220px]" : "w-[132px]"} shrink-0 animate-rise`}>
      <div className={`relative ${h.width > h.height ? "aspect-video" : h.width === h.height ? "aspect-square" : "aspect-[9/16]"} overflow-hidden rounded-xl border border-line bg-raised`}>
        {h.thumbPath && <img src={fileSrc(h.thumbPath)} className="h-full w-full object-cover" alt="" />}
        <span className="absolute left-1.5 top-1.5 rounded bg-black/70 px-1.5 font-mono text-[10px] tabular">{String(h.index).padStart(2, "0")}</span>
        <span className="absolute bottom-1.5 right-1.5 rounded bg-black/70 px-1.5 py-0.5 font-display text-[11px] font-bold tabular">{h.viralScore}</span>
      </div>
      <div className="mt-1.5 truncate font-mono text-[10.5px] text-muted tabular">{ts(h.start)}–{ts(h.end)}</div>
    </div>
  );
}

export function HighlightCard({ h, selected, onSelect, onOpen }: { h: Highlight; selected: boolean; onSelect: () => void; onOpen: () => void }) {
  const ref = useRef<HTMLVideoElement>(null);
  const [playing, setPlaying] = useState(false);
  const { info } = useStore();
  const toggle = () => {
    const v = ref.current;
    if (!v) return;
    if (v.paused) { v.play(); setPlaying(true); } else { v.pause(); setPlaying(false); }
  };
  const vertical = h.height > h.width;
  return (
    <div className={`group flex flex-col overflow-hidden rounded-2xl border bg-panel transition animate-rise ${selected ? "border-accent/70 shadow-[0_0_0_1px_rgba(255,45,61,.4)]" : "border-line hover:border-line-strong"}`}>
      <div className={`relative ${vertical ? "aspect-[9/16]" : h.width === h.height ? "aspect-square" : "aspect-video"} bg-black`}>
        <video ref={ref} src={fileSrc(h.filePath)} poster={fileSrc(h.thumbPath)} preload="none" playsInline loop className="h-full w-full object-cover"
          onEnded={() => setPlaying(false)} onPause={() => setPlaying(false)} onPlay={() => setPlaying(true)} />
        <button onClick={toggle} className={`absolute inset-0 flex items-center justify-center transition ${playing ? "opacity-0 hover:opacity-100" : "bg-gradient-to-t from-black/70 via-transparent to-black/30"}`} aria-label={playing ? t("Pause") : t("Play")}>
          <span className="flex h-12 w-12 items-center justify-center rounded-full bg-black/55 backdrop-blur">{playing ? <Pause size={18} fill="white" /> : <Play size={18} fill="white" className="ml-0.5" />}</span>
        </button>
        <button onClick={onSelect} className={`absolute left-2.5 top-2.5 flex h-6 w-6 items-center justify-center rounded-md border transition ${selected ? "border-accent bg-accent" : "border-white/40 bg-black/40 opacity-0 group-hover:opacity-100"}`} aria-label={t("Select")}>
          {selected && <Check size={14} strokeWidth={3} />}
        </button>
        <span className="absolute right-2.5 top-2.5 rounded-md bg-black/65 px-1.5 py-0.5 font-mono text-[10.5px] tabular">{h.duration.toFixed(1)}s</span>
      </div>
      <button onClick={onOpen} className="flex flex-1 flex-col gap-2.5 p-3.5 text-left">
        <div className="flex items-start gap-3">
          <ScoreRing score={h.viralScore} size={44} />
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-1.5 font-mono text-[12px] tabular">
              <span className="text-faint">#{String(h.index).padStart(2, "0")}</span>
              <span>{ts(h.start)}–{ts(h.end)}</span>
            </div>
            <div className="truncate text-[11.5px] text-muted" title={h.sourceTitle}>{h.sourceTitle}</div>
            <div className="text-[10.5px] text-faint">{platformLabel(h.sourcePlatform)} · {h.width}×{h.height}</div>
          </div>
        </div>
        <p className="line-clamp-3 text-[11.5px] leading-relaxed text-soft">{h.justification}</p>
        {h.music[0] && (
          <div className="flex items-center gap-1.5 truncate text-[11px] text-muted">
            <Music2 size={11} className="shrink-0 text-accent" /> <span className="truncate">{h.music[0].title}</span>
            <span className="text-faint">· {tk(h.music[0].category)}{h.music[0].bpm ? ` · ${Math.round(h.music[0].bpm)} BPM` : ""}</span>
          </div>
        )}
        <div className="mt-auto flex flex-wrap gap-1">
          {h.cropMode === "fitBlur" && <Badge tone="warn" title={h.cropNote ?? ""}>{t("Fit framing")}</Badge>}
          {h.tags.slice(0, 3).map((tag) => <Badge key={tag} tone="muted">{tk(tag)}</Badge>)}
        </div>
        <div className="text-[9.5px] text-faint" title={info?.viralDisclaimer}>{t("Viral Score = internal estimate")}</div>
      </button>
    </div>
  );
}
