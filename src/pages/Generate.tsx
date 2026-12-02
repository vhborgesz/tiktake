import { useEffect, useMemo, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { ArrowRight, FolderPlus, Link2, Search, SlidersHorizontal, Square, Trash2, Film, Sparkles, MonitorPlay, Paperclip, Info } from "lucide-react";
import { api, isHttpUrl, youtubeId, type AudioMode, type DirectUrlInput, type GenerateOptions, type Orientation, type Processability, type VisualStyle, type YoutubeSourceInput } from "../lib/api";
import { basename } from "../lib/format";
import { useStore } from "../lib/store";
import { StageList } from "../components/Pipeline";
import { SourceCard } from "../components/SourceCard";
import { HighlightMini } from "../components/HighlightCard";
import { Badge, Button, Empty, Field, inputCls, Segmented } from "../components/ui";
import { categoryLabel, t } from "../lib/i18n";

const EXAMPLES = ["Playboi Carti", "Yeat", "Ken Carson", "Destroy Lonely", "Travis Scott"];
const VIDEO_EXT = ["mp4", "mov", "mkv", "webm", "avi", "wmv", "m4v", "mpg", "mpeg", "ts", "ogv"];

export default function Generate() {
  const { settings, info, keys, run, startRun, toast, setPage, setResultsRunId } = useStore();
  const [artist, setArtist] = useState("");
  const [showOpts, setShowOpts] = useState(false);
  const [opts, setOpts] = useState<Omit<GenerateOptions, "artist" | "localFiles" | "directUrls" | "youtubeSources" | "onlyProvided"> | null>(null);
  const [files, setFiles] = useState<string[]>([]);
  const [urls, setUrls] = useState<DirectUrlInput[]>([]);
  const [urlDraft, setUrlDraft] = useState("");
  const [ytLinks, setYtLinks] = useState<YoutubeSourceInput[]>([]);
  const [filter, setFilter] = useState<"all" | Processability>("all");

  useEffect(() => {
    if (settings && !opts) {
      setOpts({
        count: settings.count, minDuration: settings.minDuration, maxDuration: settings.maxDuration, maxOutputHeight: settings.maxOutputHeight,
        orientation: settings.orientation, categories: [], style: settings.style, audioMode: settings.audioMode, maxSources: settings.maxSources,
        useAi: settings.aiEnabled && !!keys.anthropic, outputDir: null,
      });
    }
  }, [settings, opts, keys.anthropic]);

  const started = run.runId !== null;

  const go = async (name?: string) => {
    const a = (name ?? artist).trim();
    const own = files.length + urls.length + ytLinks.length;
    if (!a && own === 0) return toast(t("Type an artist name, or add your own files or links in the options."));
    if (!opts) return;
    if (name) setArtist(name);
    try {
      const id = await api.startGenerate({ ...opts, artist: a, localFiles: files, directUrls: urls, youtubeSources: ytLinks, onlyProvided: false });
      startRun(id, a);
      setShowOpts(false);
    } catch (e) {
      toast(String(e), "error");
    }
  };

  const addFiles = async () => {
    const r = await open({ multiple: true, title: t("Add your footage"), filters: [{ name: t("Video"), extensions: VIDEO_EXT }] });
    if (r) setFiles((f) => Array.from(new Set([...f, ...(Array.isArray(r) ? r : [r])])));
  };

  const addLink = () => {
    const u = urlDraft.trim();
    if (!u) return;
    if (youtubeId(u)) {
      if (!ytLinks.some((l) => youtubeId(l.url) === youtubeId(u))) setYtLinks([...ytLinks, { url: u, file: null }]);
    } else if (/youtube\.com|youtu\.be/i.test(u)) {
      return toast(t("This YouTube link does not point to a video (expected youtube.com/watch?v=…, youtu.be/… or /shorts/…)."), "error");
    } else if (isHttpUrl(u)) {
      if (!urls.some((x) => x.url === u)) setUrls([...urls, { url: u }]);
    } else {
      return toast(t("Invalid link. Paste a full address starting with https://"), "error");
    }
    setUrlDraft("");
  };

  const attachTo = async (url: string) => {
    const r = await open({ multiple: false, title: t("Your copy of this video"), filters: [{ name: t("Video"), extensions: VIDEO_EXT }] });
    if (r) setYtLinks((l) => l.map((x) => (x.url === url ? { ...x, file: r as string } : x)));
  };

  const counts = useMemo(() => {
    const c: Record<string, number> = { all: run.sources.length };
    for (const s of run.sources) c[s.processability] = (c[s.processability] ?? 0) + 1;
    return c;
  }, [run.sources]);
  const shown = run.sources.filter((s) => filter === "all" || s.processability === filter);

  const searchBar = (compact: boolean) => (
    <form onSubmit={(e) => { e.preventDefault(); go(); }} className={`flex w-full items-center gap-2 ${compact ? "" : "max-w-2xl"}`}>
      <div className={`flex flex-1 items-center gap-3 rounded-xl border border-line-strong bg-panel px-4 transition focus-within:border-faint focus-within:shadow-[0_0_0_3px_rgba(255,45,61,.12)] ${compact ? "h-11" : "h-14"}`}>
        <Search size={compact ? 16 : 18} className="text-faint" />
        <input value={artist} onChange={(e) => setArtist(e.target.value)} placeholder={t("Search artist...")} autoFocus={!compact} spellCheck={false}
          className={`no-ring flex-1 bg-transparent outline-none placeholder:text-faint ${compact ? "text-sm" : "text-lg"}`} />
        <button type="button" onClick={() => setShowOpts((v) => !v)} title={t("Options")} className={`rounded-md p-1.5 transition ${showOpts ? "bg-raised text-ink" : "text-faint hover:text-soft"}`}>
          <SlidersHorizontal size={16} />
        </button>
      </div>
      {run.running ? (
        <Button variant="danger" size={compact ? "md" : "lg"} className={compact ? "h-11" : ""} icon={<Square size={14} fill="currentColor" />} type="button" onClick={() => run.runId && api.cancelJob(run.runId)}>{t("CANCEL")}</Button>
      ) : (
        <Button variant="primary" size={compact ? "md" : "lg"} className={compact ? "h-11 tracking-[0.14em]" : ""} type="submit" disabled={info ? !info.ffmpeg.ok : false}>{t("GENERATE")}</Button>
      )}
    </form>
  );

  const optionsPanel = opts && showOpts && (
    <div className="w-full max-w-3xl rounded-2xl border border-line bg-panel p-5 animate-rise">
      <div className="grid grid-cols-2 gap-5 md:grid-cols-4">
        <Field label={t("Highlights")}>
          <input type="number" min={1} max={20} value={opts.count} onChange={(e) => setOpts({ ...opts, count: +e.target.value || 1 })} className={inputCls} />
        </Field>
        <Field label={t("Min seconds")}>
          <input type="number" min={3} max={120} value={opts.minDuration} onChange={(e) => setOpts({ ...opts, minDuration: +e.target.value || 15 })} className={inputCls} />
        </Field>
        <Field label={t("Max seconds")}>
          <input type="number" min={3} max={180} value={opts.maxDuration} onChange={(e) => setOpts({ ...opts, maxDuration: +e.target.value || 30 })} className={inputCls} />
        </Field>
        <Field label={t("Max resolution")}>
          <select value={opts.maxOutputHeight} onChange={(e) => setOpts({ ...opts, maxOutputHeight: +e.target.value })} className={inputCls}>
            <option value={1920}>1080p</option>
            <option value={1280}>720p</option>
            <option value={854}>480p</option>
          </select>
        </Field>
      </div>
      <div className="mt-5 flex flex-wrap gap-x-8 gap-y-4">
        <Field label={t("Format")}>
          <Segmented<Orientation> value={opts.orientation} onChange={(v) => setOpts({ ...opts, orientation: v })} options={[{ value: "vertical", label: "9:16" }, { value: "square", label: "1:1" }, { value: "horizontal", label: "16:9" }]} />
        </Field>
        <Field label={t("Style")}>
          <Segmented<VisualStyle> value={opts.style} onChange={(v) => setOpts({ ...opts, style: v })} options={[{ value: "auto", label: t("Auto") }, { value: "energetic", label: t("Energetic") }, { value: "cinematic", label: t("Cinematic") }, { value: "dark", label: t("Dark") }, { value: "closeups", label: t("Close-ups") }]} />
        </Field>
        <Field label={t("Audio")}>
          <Segmented<AudioMode> value={opts.audioMode} onChange={(v) => setOpts({ ...opts, audioMode: v })} options={[{ value: "original", label: t("Original") }, { value: "mute", label: t("No audio") }, { value: "mixRecommended", label: t("Auto music") }]} />
        </Field>
      </div>
      <div className="mt-5">
        <span className="label">{t("Material")}</span>
        <div className="mt-2 flex flex-wrap gap-1.5">
          {info?.discoveryCategories.map((c) => {
            const on = opts.categories.includes(c.key);
            return (
              <button key={c.key} onClick={() => setOpts({ ...opts, categories: on ? opts.categories.filter((x) => x !== c.key) : [...opts.categories, c.key] })}
                className={`rounded-full border px-3 py-1 text-xs transition ${on ? "border-accent/60 bg-accent/10 text-ink" : "border-line-strong text-muted hover:text-soft"}`}>{categoryLabel(c.key, c.label)}</button>
            );
          })}
          <span className="self-center pl-1 text-[11px] text-faint">{opts.categories.length === 0 ? t("All categories") : ""}</span>
        </div>
      </div>
      <div className="mt-5 grid gap-4 md:grid-cols-2">
        <div>
          <span className="label">{t("Your footage")}</span>
          <div className="mt-2 flex flex-col gap-1.5">
            {files.map((f) => (
              <div key={f} className="flex items-center justify-between gap-2 rounded-lg border border-line bg-base px-2.5 py-1.5 text-xs">
                <span className="flex min-w-0 items-center gap-2 text-soft"><Film size={12} className="shrink-0 text-faint" /><span className="truncate" title={f}>{basename(f)}</span></span>
                <button onClick={() => setFiles(files.filter((x) => x !== f))} className="text-faint hover:text-accent"><Trash2 size={12} /></button>
              </div>
            ))}
            <Button size="sm" variant="outline" icon={<FolderPlus size={13} />} onClick={addFiles}>{t("Add video files")}</Button>
          </div>
        </div>
        <div>
          <span className="label">{t("Links")}</span>
          <div className="mt-2 flex flex-col gap-1.5">
            {ytLinks.map((l) => (
              <div key={l.url} className="rounded-lg border border-line bg-base px-2.5 py-1.5 text-xs">
                <div className="flex items-center justify-between gap-2">
                  <span className="flex min-w-0 items-center gap-2 text-soft"><MonitorPlay size={12} className="shrink-0 text-accent" /><span className="truncate" title={l.url}>{l.url}</span></span>
                  <button onClick={() => setYtLinks(ytLinks.filter((x) => x.url !== l.url))} className="text-faint hover:text-accent"><Trash2 size={12} /></button>
                </div>
                <div className="mt-1 flex items-center justify-between gap-2 text-[11px]">
                  <span className="truncate text-muted" title={l.file ?? undefined}>{l.file ? t("File: {name}", { name: basename(l.file) }) : t("Preview + timestamps. Attach your copy to process it.")}</span>
                  <button onClick={() => (l.file ? setYtLinks(ytLinks.map((x) => (x.url === l.url ? { ...x, file: null } : x))) : attachTo(l.url))} className="flex shrink-0 items-center gap-1 text-soft hover:text-ink">
                    <Paperclip size={11} /> {l.file ? t("Remove file") : t("Attach file")}
                  </button>
                </div>
              </div>
            ))}
            {urls.map((u) => (
              <div key={u.url} className="flex items-center justify-between gap-2 rounded-lg border border-line bg-base px-2.5 py-1.5 text-xs">
                <span className="flex min-w-0 items-center gap-2 text-soft"><Link2 size={12} className="shrink-0 text-faint" /><span className="truncate" title={u.url}>{u.url}</span></span>
                <button onClick={() => setUrls(urls.filter((x) => x.url !== u.url))} className="text-faint hover:text-accent"><Trash2 size={12} /></button>
              </div>
            ))}
            <form className="flex gap-1.5" onSubmit={(e) => { e.preventDefault(); addLink(); }}>
              <input value={urlDraft} onChange={(e) => setUrlDraft(e.target.value)} placeholder={t("YouTube link or https://…/video.mp4")} className={`${inputCls} h-8 flex-1 text-xs`} />
              <Button size="sm" icon={<Link2 size={12} />} disabled={!urlDraft.trim()} type="submit">{t("Add")}</Button>
            </form>
            <p className="text-[11px] leading-snug text-faint">{t("Direct file links are downloaded and processed. YouTube does not hand its files to other apps: the link gives preview, title and timestamps, and the take is generated from the copy you attach.")}</p>
          </div>
        </div>
      </div>
      <div className="mt-4 flex items-start gap-2 rounded-lg border border-line bg-base px-3 py-2 text-[11px] leading-snug text-muted">
        <Info size={13} className="mt-px shrink-0 text-faint" />
        {t("You are responsible for having the right to use the material you process (your own content, licensed or permitted use). TikTake shows the license information it finds, but it does not block editing when that information is missing.")}
      </div>
      <div className="mt-5 flex items-center justify-between border-t border-line pt-4 text-[11px] text-muted">
        <label className="flex items-center gap-2">
          <input type="checkbox" checked={opts.useAi} disabled={!settings?.aiEnabled || !keys.anthropic} onChange={(e) => setOpts({ ...opts, useAi: e.target.checked })} />
          <Sparkles size={12} /> {t("Multimodal AI re-ranking")} {settings?.aiEnabled && keys.anthropic ? t("(paid · max {n} requests)", { n: settings.aiMaxRequests }) : t("(enable in Settings — paid API)")}
        </label>
        <span>{t("Max sources per run:")} <input type="number" min={1} max={20} value={opts.maxSources} onChange={(e) => setOpts({ ...opts, maxSources: +e.target.value || 1 })} className="ml-1 w-12 rounded border border-line-strong bg-base px-1 text-center text-soft" /></span>
      </div>
    </div>
  );

  if (!started) {
    return (
      <div className="grain relative flex h-full flex-col items-center justify-center overflow-auto px-8">
        <div className="pointer-events-none absolute inset-0 bg-[radial-gradient(ellipse_at_50%_35%,rgba(255,45,61,.09),transparent_55%)]" />
        <div className="relative flex w-full flex-col items-center gap-8 py-12">
          <div className="flex flex-col items-center gap-4 text-center">
            <span className="label !tracking-[0.3em]">{t("TikTake · AI take generator")}</span>
            <h1 className="font-display text-5xl font-extrabold tracking-[-0.035em] md:text-6xl">{t("What artist are we")}<br />{t("editing today?")}</h1>
            <p className="text-sm text-muted">{t("Find the artist. Let AI find the moments.")}</p>
          </div>
          {searchBar(false)}
          {!showOpts && (
            <div className="-mt-4 flex items-center gap-2 text-[11px] text-faint">
              <span>{t("No artist? Process your own material:")}</span>
              <button onClick={() => { setShowOpts(true); addFiles(); }} className="flex items-center gap-1 rounded-md border border-line px-2 py-1 text-soft hover:border-line-strong hover:text-ink"><FolderPlus size={11} /> {t("Video files")}</button>
              <button onClick={() => setShowOpts(true)} className="flex items-center gap-1 rounded-md border border-line px-2 py-1 text-soft hover:border-line-strong hover:text-ink"><MonitorPlay size={11} /> {t("YouTube link")}</button>
            </div>
          )}
          <div className="flex flex-wrap justify-center gap-2">
            {EXAMPLES.map((e) => (
              <button key={e} onClick={() => setArtist(e)} className="rounded-full border border-line px-3.5 py-1.5 text-xs text-muted transition hover:border-line-strong hover:text-ink">{e}</button>
            ))}
          </div>
          {optionsPanel}
          <div className="flex items-center gap-6 text-[11px] text-faint">
            {opts && (
              <span className="flex items-center gap-2">
                <Segmented<Orientation> value={opts.orientation} onChange={(v) => setOpts({ ...opts, orientation: v })} options={[{ value: "horizontal", label: "16:9" }, { value: "vertical", label: "9:16" }, { value: "square", label: "1:1" }]} />
              </span>
            )}
            <span>{opts ? `${t("{n} highlights", { n: opts.count })} · ${opts.minDuration}–${opts.maxDuration}s · MP4 H.264` : ""}</span>
            <span>{files.length + ytLinks.length + urls.length ? t("{n} file(s)/link(s) of your own", { n: files.length + ytLinks.length + urls.length }) : ""}</span>
            {keys.youtube ? <span>{t("YouTube discovery on")}</span> : (
              <button onClick={() => setPage("settings")} className="text-warn/80 underline-offset-2 hover:text-warn hover:underline">{t("YouTube discovery off — add your API key in Settings")}</button>
            )}
          </div>
        </div>
      </div>
    );
  }

  const s = run.summary;
  return (
    <div className="flex h-full flex-col">
      <header className="flex items-center gap-4 border-b border-line px-6 py-3">
        <div className="min-w-0">
          <div className="label">{run.running ? t("Generating") : s?.status === "cancelled" ? t("Cancelled") : s?.status === "failed" ? t("Failed") : t("Finished")}</div>
          <div className="truncate font-display text-xl font-bold tracking-tight">{run.artist || t("Your footage")}</div>
        </div>
        <div className="ml-auto w-full max-w-xl">{searchBar(true)}</div>
      </header>
      {showOpts && <div className="flex justify-center border-b border-line bg-base p-4">{optionsPanel}</div>}
      <div className="flex min-h-0 flex-1">
        <aside className="w-[300px] shrink-0 overflow-auto border-r border-line px-5 py-5">
          <StageList stages={run.stages} running={run.running} />
          {run.logs.length > 0 && (
            <details className="mt-4">
              <summary className="label cursor-pointer">{t("Log")} ({run.logs.length})</summary>
              <div className="mt-2 flex max-h-72 flex-col gap-1 overflow-auto font-mono text-[10.5px] leading-snug">
                {run.logs.map((l, i) => <div key={i} className={l.level === "error" ? "text-accent" : l.level === "warn" ? "text-warn" : "text-muted"}>{l.message}</div>)}
              </div>
            </details>
          )}
        </aside>
        <section className="min-w-0 flex-1 overflow-auto px-6 py-5">
          {s && (s.notes.length > 0 || s.errors.length > 0) && (
            <div className="mb-5 flex flex-col gap-2">
              {s.notes.map((n, i) => <div key={i} className="rounded-lg border border-line bg-panel px-3.5 py-2.5 text-xs text-soft">{n}</div>)}
              {s.errors.map((n, i) => <div key={i} className="rounded-lg border border-accent/30 bg-accent/5 px-3.5 py-2.5 text-xs text-[#ffb3b9]">{n}</div>)}
            </div>
          )}
          {run.highlights.length > 0 && (
            <div className="mb-7">
              <div className="mb-3 flex items-center justify-between">
                <span className="label">{t("Highlights")} · {run.highlights.length}{s ? ` ${t("of {n} requested", { n: s.requested })}` : ""}</span>
                {!run.running && <Button size="sm" variant="primary" icon={<ArrowRight size={13} />} onClick={() => { setResultsRunId(run.runId); setPage("results"); }}>{t("Open in Results")}</Button>}
              </div>
              <div className="flex gap-3 overflow-x-auto pb-2">
                {run.highlights.map((h) => <HighlightMini key={h.id} h={h} />)}
              </div>
            </div>
          )}
          <div className="mb-3 flex items-center justify-between gap-4">
            <span className="label">{t("Sources")}</span>
            <div className="flex gap-1">
              {(["all", "processable", "previewOnly", ...(counts.unverified ? ["unverified" as const] : []), "unavailable"] as const).map((f) => (
                <button key={f} onClick={() => setFilter(f)} className={`rounded-md px-2.5 py-1 text-[11px] font-semibold transition ${filter === f ? "bg-raised text-ink" : "text-muted hover:text-soft"}`}>
                  {t({ all: "All", processable: "Processable", previewOnly: "Preview only", unverified: "Unverified", unavailable: "Unavailable" }[f])} <span className="text-faint tabular">{counts[f] ?? 0}</span>
                </button>
              ))}
            </div>
          </div>
          {run.sources.length === 0 ? (
            <Empty icon={<Search size={28} />} title={run.running ? t("Searching sources…") : t("No sources")}>
              {run.running ? t("Discovery results appear here after validation.") : t("Nothing was found. Add your own video files or links in the options.")}
            </Empty>
          ) : (
            <div className="grid grid-cols-1 gap-2.5 xl:grid-cols-2">
              {shown.map((src) => <SourceCard key={src.id} s={src} runId={run.runId} />)}
            </div>
          )}
          <div className="mt-6 flex items-center gap-2 text-[11px] text-faint">
            <Badge tone="muted">{t("Note")}</Badge> {t("License information is shown when the source provides it; missing information does not block processing. You are responsible for how you use the material. YouTube results are preview-only unless you attach your own copy.")}
          </div>
        </section>
      </div>
    </div>
  );
}
