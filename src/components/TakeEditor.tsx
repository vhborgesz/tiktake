import { useEffect, useMemo, useRef, useState } from "react";
import { Flag, FlagOff, Play, Pause, Save, CopyPlus, Scissors, ChevronLeft, ChevronRight } from "lucide-react";
import { api, fileSrc, waitJob, type Highlight, type Orientation, type SourceCandidate } from "../lib/api";
import { parseTs, tsPrecise } from "../lib/format";
import { useStore } from "../lib/store";
import { Button, Field, inputCls, Progress, Segmented } from "./ui";
import { t } from "../lib/i18n";

type Target =
  | { kind: "edit"; h: Highlight }
  | { kind: "create"; runId: string; source: SourceCandidate };

/** Pick start / end on the source video and render the take (edit an existing take or cut a new one). */
export function TakeEditor({ target, onDone, onCancel }: { target: Target; onDone: (h: Highlight) => void; onCancel: () => void }) {
  const { toast, settings } = useStore();
  const srcPath = target.kind === "edit" ? target.h.sourcePath : target.source.localPath ?? "";
  const video = useRef<HTMLVideoElement>(null);
  const bar = useRef<HTMLDivElement>(null);
  const [duration, setDuration] = useState<number>(target.kind === "create" ? target.source.durationSec ?? 0 : 0);
  const [start, setStart] = useState(target.kind === "edit" ? target.h.start : 0);
  const [end, setEnd] = useState(target.kind === "edit" ? target.h.end : Math.min(20, target.source.durationSec ?? 20));
  const [now, setNow] = useState(start);
  const [playing, setPlaying] = useState(false);
  const [playSel, setPlaySel] = useState(false);
  const [fields, setFields] = useState({ start: tsPrecise(start), end: tsPrecise(end) });
  const [orientation, setOrientation] = useState<Orientation>(settings?.orientation ?? "horizontal");
  const [busy, setBusy] = useState<number | null>(null);
  const [videoError, setVideoError] = useState(false);

  // Real duration from the file (the UI never trusts a guessed duration).
  useEffect(() => {
    if (!srcPath) return;
    api.probeMedia(srcPath).then((i) => setDuration(i.duration)).catch((e) => toast(String(e), "error"));
  }, [srcPath, toast]);
  useEffect(() => setFields({ start: tsPrecise(start), end: tsPrecise(end) }), [start, end]);

  const len = end - start;
  const invalid = len < 1 ? t("A take must be at least 1 second long.") : duration > 0 && end > duration + 0.05 ? t("The end is after the end of the video.") : len > 600 ? t("A take can be at most 10 minutes long.") : null;
  const pct = (v: number) => (duration > 0 ? `${Math.min(100, Math.max(0, (v / duration) * 100))}%` : "0%");

  const seek = (v: number) => {
    const c = Math.max(0, Math.min(duration || v, v));
    if (video.current) video.current.currentTime = c;
    setNow(c);
  };
  const timeAt = (clientX: number) => {
    const r = bar.current!.getBoundingClientRect();
    return Math.max(0, Math.min(1, (clientX - r.left) / r.width)) * duration;
  };
  const drag = (which: "start" | "end" | "seek") => (e: React.PointerEvent) => {
    if (!duration) return;
    e.preventDefault();
    e.stopPropagation();
    const move = (x: number) => {
      const v = Math.round(timeAt(x) * 10) / 10;
      if (which === "start") { setStart(Math.min(v, end - 1)); seek(Math.min(v, end - 1)); }
      else if (which === "end") { setEnd(Math.max(v, start + 1)); seek(Math.max(v, start + 1)); }
      else seek(v);
    };
    move(e.clientX);
    const mm = (ev: PointerEvent) => move(ev.clientX);
    const up = () => { window.removeEventListener("pointermove", mm); window.removeEventListener("pointerup", up); };
    window.addEventListener("pointermove", mm);
    window.addEventListener("pointerup", up);
  };

  const togglePlay = () => {
    const v = video.current;
    if (!v) return;
    if (v.paused) v.play().catch(() => setVideoError(true)); else v.pause();
    setPlaySel(false);
  };
  const playSelection = () => {
    const v = video.current;
    if (!v) return;
    v.currentTime = start;
    setPlaySel(true);
    v.play().catch(() => setVideoError(true));
  };
  const onTime = () => {
    const v = video.current!;
    setNow(v.currentTime);
    if (playSel && v.currentTime >= end) { v.pause(); setPlaySel(false); }
  };
  const commitField = (k: "start" | "end") => {
    const v = parseTs(fields[k]);
    if (v === null) return setFields({ start: tsPrecise(start), end: tsPrecise(end) });
    const r = Math.round(v * 10) / 10;
    k === "start" ? setStart(Math.max(0, r)) : setEnd(duration ? Math.min(duration, r) : r);
  };
  const nudge = (k: "start" | "end", d: number) => (k === "start" ? setStart((s) => Math.max(0, Math.round((s + d) * 10) / 10)) : setEnd((s) => Math.round((s + d) * 10) / 10));

  const suggestions = useMemo(() => (target.kind === "create" ? target.source.suggestedTimestamps : []), [target]);

  const render = async (asNew: boolean) => {
    if (invalid) return toast(invalid, "error");
    try {
      setBusy(0);
      video.current?.pause();
      const id = target.kind === "edit" ? await api.editHighlight(target.h.id, start, end, asNew) : await api.createTake(target.runId, target.source.id, start, end, orientation);
      const r = await waitJob(id, (e) => setBusy(e.progress ?? null));
      toast(target.kind === "edit" && !asNew ? t("Take updated") : t("New take created"), "ok");
      onDone(r.result as Highlight);
    } catch (e) {
      toast(String(e), "error");
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="flex flex-col gap-4 p-5">
      <div className="overflow-hidden rounded-xl bg-black">
        <video ref={video} src={fileSrc(srcPath)} className="mx-auto max-h-[34vh] w-full" onTimeUpdate={onTime} onPlay={() => setPlaying(true)} onPause={() => setPlaying(false)}
          onLoadedMetadata={(e) => { const v = e.currentTarget; if (!duration && v.duration) setDuration(v.duration); v.currentTime = start; }} onError={() => setVideoError(true)} preload="metadata" />
      </div>
      {videoError && <div className="text-[11px] text-warn">{t("The preview could not be played here, but cutting works: set the start and end by typing the times.")}</div>}

      {/* Timeline */}
      <div>
        <div ref={bar} onPointerDown={drag("seek")} className="relative h-10 cursor-pointer select-none rounded-lg border border-line bg-base">
          <div className="absolute inset-y-0 rounded-md bg-accent/20 ring-1 ring-accent/60" style={{ left: pct(start), width: duration ? `calc(${pct(end)} - ${pct(start)})` : 0 }} />
          {suggestions.map((s, i) => <div key={i} className="absolute top-0 h-2 w-px bg-soft/60" style={{ left: pct(s.start) }} title={s.label} />)}
          {target.kind === "edit" && <div className="absolute bottom-0 h-1.5 bg-soft/40" style={{ left: pct(target.h.start), width: `calc(${pct(target.h.end)} - ${pct(target.h.start)})` }} title={t("Original take")} />}
          <div onPointerDown={drag("start")} className="absolute inset-y-0 -ml-1.5 w-3 cursor-ew-resize rounded bg-accent" style={{ left: pct(start) }} title={t("Start")} />
          <div onPointerDown={drag("end")} className="absolute inset-y-0 -ml-1.5 w-3 cursor-ew-resize rounded bg-accent" style={{ left: pct(end) }} title={t("End")} />
          <div className="pointer-events-none absolute inset-y-0 w-px bg-ink" style={{ left: pct(now) }} />
        </div>
        <div className="mt-1 flex justify-between font-mono text-[10.5px] text-faint tabular"><span>0:00.0</span><span>{t("Playhead")} {tsPrecise(now)}</span><span>{duration ? tsPrecise(duration) : "…"}</span></div>
      </div>

      <div className="flex flex-wrap items-end gap-4">
        <Field label={t("Start")}>
          <div className="flex items-center gap-1">
            <button onClick={() => nudge("start", -0.5)} className="rounded border border-line p-1 text-muted hover:text-ink" title="-0.5 s"><ChevronLeft size={12} /></button>
            <input value={fields.start} onChange={(e) => setFields({ ...fields, start: e.target.value })} onBlur={() => commitField("start")} onKeyDown={(e) => e.key === "Enter" && commitField("start")} className={`${inputCls} h-8 w-24 text-center font-mono text-xs`} />
            <button onClick={() => nudge("start", 0.5)} className="rounded border border-line p-1 text-muted hover:text-ink" title="+0.5 s"><ChevronRight size={12} /></button>
          </div>
        </Field>
        <Field label={t("End")}>
          <div className="flex items-center gap-1">
            <button onClick={() => nudge("end", -0.5)} className="rounded border border-line p-1 text-muted hover:text-ink" title="-0.5 s"><ChevronLeft size={12} /></button>
            <input value={fields.end} onChange={(e) => setFields({ ...fields, end: e.target.value })} onBlur={() => commitField("end")} onKeyDown={(e) => e.key === "Enter" && commitField("end")} className={`${inputCls} h-8 w-24 text-center font-mono text-xs`} />
            <button onClick={() => nudge("end", 0.5)} className="rounded border border-line p-1 text-muted hover:text-ink" title="+0.5 s"><ChevronRight size={12} /></button>
          </div>
        </Field>
        <div className="pb-1.5 font-mono text-xs text-soft tabular">{t("Length")}: {len.toFixed(1)} s</div>
        <div className="ml-auto flex flex-wrap gap-1.5 pb-0.5">
          <Button size="sm" icon={playing ? <Pause size={12} /> : <Play size={12} />} onClick={togglePlay}>{playing ? t("Pause") : t("Play")}</Button>
          <Button size="sm" icon={<Flag size={12} />} onClick={() => setStart(Math.round(Math.min(now, end - 1) * 10) / 10)}>{t("Start here")}</Button>
          <Button size="sm" icon={<FlagOff size={12} />} onClick={() => setEnd(Math.round(Math.max(now, start + 1) * 10) / 10)}>{t("End here")}</Button>
          <Button size="sm" icon={<Scissors size={12} />} onClick={playSelection}>{t("Play selection")}</Button>
        </div>
      </div>

      {suggestions.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
          <span className="label !text-[9.5px]">{t("Suggested timestamps")}</span>
          {suggestions.slice(0, 12).map((s, i) => (
            <button key={i} onClick={() => { setStart(s.start); setEnd(s.end && s.end - s.start <= 600 ? s.end : Math.min(s.start + 20, duration || s.start + 20)); seek(s.start); }}
              className="rounded border border-line px-1.5 py-0.5 font-mono text-soft hover:border-accent/50 hover:text-ink" title={s.label}>{tsPrecise(s.start)} <span className="font-sans text-muted">{s.label.slice(0, 18)}</span></button>
          ))}
        </div>
      )}

      {target.kind === "create" && (
        <Field label={t("Format")}>
          <Segmented<Orientation> value={orientation} onChange={setOrientation} options={[{ value: "horizontal", label: "16:9" }, { value: "vertical", label: "9:16" }, { value: "square", label: "1:1" }]} />
        </Field>
      )}

      {invalid && <div className="text-xs text-accent">{invalid}</div>}
      <div className="flex flex-wrap items-center gap-2 border-t border-line pt-4">
        {busy !== null ? (
          <div className="flex flex-1 items-center gap-3 text-xs text-muted"><span>{t("Rendering")}…</span><Progress value={busy} className="max-w-sm" /></div>
        ) : (
          <>
            <span className="text-[11px] text-faint">{t("The take is re-rendered from the source and scored again. Original audio is kept.")}</span>
            <div className="ml-auto flex gap-2">
              <Button size="sm" variant="ghost" onClick={onCancel}>{t("Cancel")}</Button>
              {target.kind === "edit" ? (
                <>
                  <Button size="sm" icon={<CopyPlus size={13} />} disabled={!!invalid} onClick={() => render(true)}>{t("Save as new take")}</Button>
                  <Button size="sm" variant="primary" icon={<Save size={13} />} disabled={!!invalid} onClick={() => render(false)}>{t("Save changes")}</Button>
                </>
              ) : (
                <Button size="sm" variant="primary" icon={<Scissors size={13} />} disabled={!!invalid} onClick={() => render(true)}>{t("Create take")}</Button>
              )}
            </div>
          </>
        )}
      </div>
    </div>
  );
}
