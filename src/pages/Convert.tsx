import { useEffect, useMemo, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { openPath, revealItemInDir } from "@tauri-apps/plugin-opener";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { convertFileSrc } from "@tauri-apps/api/core";
import {
  AudioLines, CheckCircle2, CircleAlert, Download, FileVideo, FolderOpen, Globe, HardDrive, Image as ImageIcon, Link2, Loader2, Music, Play, Search, Square, Trash2, Upload, X, XCircle,
} from "lucide-react";
import { api, onConvert, type ConvertJob, type ConvertKind, type MediaInfo, type MediaUrl } from "../lib/api";
import { basename, bytes, ts } from "../lib/format";
import { useStore } from "../lib/store";
import { Button, Empty, Field, inputCls, Progress, Segmented } from "../components/ui";
import { t } from "../lib/i18n";

const VIDEO_EXT = ["mov", "mkv", "webm", "avi", "wmv", "mp4", "m4v", "flv", "mpg", "mpeg", "ts", "ogv", "3gp"];
const AUDIO_EXT = ["mp3", "wav", "m4a", "aac", "flac", "ogg", "oga", "opus", "wma", "aif", "aiff"];
const IMAGE_EXT = ["jpg", "jpeg", "png", "webp", "bmp"];

type Source = "local" | "url";
const RES: { value: string; label: string; w: number; h: number }[] = [
  { value: "1920x1080", label: "1920×1080 · 16:9", w: 1920, h: 1080 },
  { value: "1280x720", label: "1280×720 · 16:9", w: 1280, h: 720 },
  { value: "1080x1080", label: "1080×1080 · 1:1", w: 1080, h: 1080 },
  { value: "1080x1920", label: "1080×1920 · 9:16", w: 1080, h: 1920 },
];

interface Row {
  id: string; input: string; inputUrl: string | null; kind: ConvertKind; fileName: string; info: MediaInfo | null; probeError: string | null; urlInfo?: MediaUrl;
  status: "queued" | "running" | "done" | "failed" | "cancelled"; progress: number; stage?: string | null; output?: string; size?: number; note?: string | null; error?: string | null;
}

const extOf = (p: string) => p.split(/[?#]/)[0].split(".").pop()?.toLowerCase() ?? "";
const outExt = (k: ConvertKind) => (k === "mp3" ? "mp3" : "mp4");

export default function Convert() {
  const { settings, toast } = useStore();
  const [kind, setKind] = useState<ConvertKind>("mp3");
  const [source, setSource] = useState<Source>("local");
  const [rows, setRows] = useState<Row[]>([]);
  const [outDir, setOutDir] = useState("");
  const [height, setHeight] = useState<string>("orig");
  const [customH, setCustomH] = useState(1080);
  const [fps, setFps] = useState<string>("orig");
  const [quality, setQuality] = useState<"high" | "balanced" | "small">("high");
  const [bitrate, setBitrate] = useState(320);
  const [res, setRes] = useState("1920x1080");
  const [image, setImage] = useState<string | null>(null);
  const [waveform, setWaveform] = useState(false);
  const [batch, setBatch] = useState<string | null>(null);
  const [overall, setOverall] = useState(0);
  const [dragging, setDragging] = useState(false);
  const [url, setUrl] = useState("");
  const [checking, setChecking] = useState(false);
  const [checked, setChecked] = useState<MediaUrl | null>(null);
  const [urlError, setUrlError] = useState<string | null>(null);

  useEffect(() => {
    if (settings && !outDir) { setOutDir(settings.outputDir.replace(/[\\/]?$/, "") + (settings.outputDir.includes("\\") ? "\\Converted" : "/Converted")); setBitrate(settings.mp3Bitrate); setQuality((settings.convertQuality as any) || "high"); }
  }, [settings, outDir]);

  useEffect(() => {
    const un = onConvert((e) => {
      if (e.status === "batchDone") { setBatch(null); setOverall(1); return; }
      setOverall(e.overall);
      setRows((rs) => rs.map((r) => r.id !== e.jobId ? r : {
        ...r, status: e.status as Row["status"], progress: e.progress, stage: e.stage ?? r.stage,
        output: e.result?.output ?? r.output, size: e.result?.size ?? r.size, note: e.result?.note ?? r.note, error: e.error,
      }));
    });
    return () => { un.then((f) => f()); };
  }, []);

  useEffect(() => { setChecked(null); setUrlError(null); }, [kind, url]);

  // Which local files each operation accepts.
  const accepts = (k: ConvertKind) => (k === "audioToMp4" ? [...AUDIO_EXT, ...VIDEO_EXT] : VIDEO_EXT.concat(k === "mp3" ? AUDIO_EXT.filter((e) => e !== "mp3") : []));

  const addPaths = async (paths: string[]) => {
    const ok = paths.filter((p) => accepts(kind).includes(extOf(p)));
    if (ok.length < paths.length) toast(t("{n} file(s) ignored (unsupported type)", { n: paths.length - ok.length }));
    const fresh: Row[] = ok.map((p) => ({ id: crypto.randomUUID(), input: p, inputUrl: null, kind, fileName: basename(p).replace(/\.[^.]+$/, ""), info: null, probeError: null, status: "queued", progress: 0 }));
    setRows((r) => [...r, ...fresh]);
    for (const f of fresh) {
      api.probeMedia(f.input)
        .then((info) => setRows((rs) => rs.map((r) => (r.id === f.id ? { ...r, info, probeError: kind === "mp3" && !info.hasAudio ? t("this file has no audio track") : null } : r))))
        .catch((e) => setRows((rs) => rs.map((r) => (r.id === f.id ? { ...r, probeError: String(e) } : r))));
    }
  };

  useEffect(() => {
    const un = getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === "over" || e.payload.type === "enter") setDragging(true);
      else if (e.payload.type === "drop") {
        setDragging(false);
        const imgs = e.payload.paths.filter((p) => IMAGE_EXT.includes(extOf(p)));
        if (kind === "audioToMp4" && imgs.length) setImage(imgs[0]);
        const rest = e.payload.paths.filter((p) => !IMAGE_EXT.includes(extOf(p)));
        if (rest.length) { setSource("local"); addPaths(rest); }
      } else setDragging(false);
    });
    return () => { un.then((f) => f()); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [kind]);

  const pick = async () => {
    const r = await open({
      multiple: true,
      title: kind === "audioToMp4" ? t("Choose audio files") : t("Choose videos"),
      filters: [{ name: kind === "audioToMp4" ? t("Audio") : t("Video"), extensions: accepts(kind) }],
    });
    if (r) addPaths(Array.isArray(r) ? r : [r]);
  };

  const pickImage = async () => {
    const r = await open({ multiple: false, title: t("Choose a cover image"), filters: [{ name: t("Image"), extensions: IMAGE_EXT }] });
    if (r) setImage(r as string);
  };

  const check = async () => {
    const u = url.trim();
    if (!/^https?:\/\/\S+\.\S+/i.test(u)) { setUrlError(t("Invalid link. Paste a full address starting with https://")); return; }
    setChecking(true); setUrlError(null); setChecked(null);
    try { setChecked(await api.checkMediaUrl(u, kind === "mp4")); } catch (e) { setUrlError(String(e)); } finally { setChecking(false); }
  };

  const addUrl = () => {
    if (!checked) return;
    setRows((r) => [...r, {
      id: crypto.randomUUID(), input: "", inputUrl: url.trim(), kind, fileName: checked.title.replace(/\.[^.]+$/, ""), info: null, probeError: null, urlInfo: checked, status: "queued", progress: 0,
    }]);
    setUrl(""); setChecked(null);
  };

  const pending = rows.filter((r) => (r.status === "queued" || r.status === "failed" || r.status === "cancelled") && !(r.probeError && !r.inputUrl));
  const start = async () => {
    if (!outDir) return toast(t("Choose a destination folder."));
    const [w, h] = res.split("x").map(Number);
    const jobs: ConvertJob[] = pending.map((r) => ({
      id: r.id, input: r.input, inputUrl: r.inputUrl, kind: r.kind, outputDir: outDir, fileName: r.fileName || null,
      height: r.kind === "audioToMp4" ? h : r.kind === "mp4" && height !== "orig" ? (height === "custom" ? customH : +height) : null,
      width: r.kind === "audioToMp4" ? w : null,
      image: r.kind === "audioToMp4" ? image : null,
      waveform: r.kind === "audioToMp4" ? waveform : false,
      fps: r.kind === "mp4" && fps !== "orig" ? +fps : null, quality, bitrate,
    }));
    if (!jobs.length) return;
    setRows((rs) => rs.map((r) => (jobs.some((j) => j.id === r.id) ? { ...r, status: "queued", progress: 0, error: null, stage: null } : r)));
    setOverall(0);
    try { setBatch(await api.startConvert(jobs)); } catch (e) { toast(String(e), "error"); }
  };

  const saveAs = async (r: Row) => {
    if (!r.output) return;
    const ext = outExt(r.kind);
    const dest = await save({ title: t("Save as…"), defaultPath: basename(r.output), filters: [{ name: ext.toUpperCase(), extensions: [ext] }] });
    if (!dest) return;
    try { await api.copyFile(r.output, dest as string); toast(t("Saved to {path}", { path: dest as string }), "ok"); } catch (e) { toast(String(e), "error"); }
  };

  const totals = useMemo(() => ({
    done: rows.filter((r) => r.status === "done").length,
    failed: rows.filter((r) => r.status === "failed").length,
    size: rows.reduce((a, r) => a + (r.size ?? 0), 0),
  }), [rows]);

  const modeHelp: Record<ConvertKind, string> = {
    mp3: t("Extracts the audio of a video (or another audio file) to MP3."),
    audioToMp4: t("Turns an MP3 (or any audio) into an MP4 video with your image or a default background — ready to upload where only video is accepted."),
    mp4: t("Re-encodes any video to a widely compatible MP4 (H.264/AAC)."),
  };

  return (
    <div className="flex h-full flex-col">
      <header className="flex flex-wrap items-center gap-4 border-b border-line px-6 py-3.5">
        <div>
          <div className="label">{t("Convert & download")}</div>
          <div className="font-display text-xl font-bold tracking-tight">{t("Media converter")}</div>
        </div>
        <div className="ml-6">
          <Segmented<ConvertKind> value={kind} onChange={setKind} options={[
            { value: "mp3", label: t("Video → MP3") }, { value: "audioToMp4", label: t("MP3 → MP4") }, { value: "mp4", label: t("Video → MP4") },
          ]} />
        </div>
        <div className="ml-auto flex items-center gap-2">
          {batch ? (
            <Button variant="danger" size="sm" icon={<Square size={12} fill="currentColor" />} onClick={() => api.cancelJob(batch)}>{t("Cancel batch")}</Button>
          ) : (
            <Button variant="primary" size="sm" icon={<Play size={12} fill="currentColor" />} disabled={!pending.length} onClick={start}>{t("Convert")} {pending.length || ""}</Button>
          )}
        </div>
      </header>

      <div className="flex min-h-0 flex-1">
        <aside className="w-[300px] shrink-0 overflow-auto border-r border-line p-5">
          <div className="flex flex-col gap-5">
            <div className="text-[12px] leading-relaxed text-soft">{modeHelp[kind]}</div>
            <Field label={t("Destination")}>
              <div className="flex gap-1.5">
                <input value={outDir} onChange={(e) => setOutDir(e.target.value)} className={`${inputCls} min-w-0 flex-1 text-xs`} />
                <Button size="sm" className="h-10" icon={<FolderOpen size={13} />} onClick={async () => { const d = await open({ directory: true }); if (d) setOutDir(d as string); }} />
              </div>
            </Field>
            {kind === "mp4" && (
              <>
                <div className="rounded-lg border border-line bg-base px-3 py-2 text-[11px] text-muted">{t("H.264 video · AAC audio · MP4 (fast start)")}</div>
                <Field label={t("Resolution")}>
                  <select value={height} onChange={(e) => setHeight(e.target.value)} className={inputCls}>
                    <option value="orig">{t("Original")}</option><option value="2160">2160p</option><option value="1440">1440p</option><option value="1080">1080p</option><option value="720">720p</option><option value="480">480p</option><option value="custom">{t("Custom height…")}</option>
                  </select>
                </Field>
                {height === "custom" && <input type="number" min={144} max={4320} value={customH} onChange={(e) => setCustomH(+e.target.value)} className={inputCls} />}
                <Field label={t("Frame rate")}>
                  <select value={fps} onChange={(e) => setFps(e.target.value)} className={inputCls}>
                    <option value="orig">{t("Original")}</option><option value="24">24</option><option value="25">25</option><option value="30">30</option><option value="50">50</option><option value="60">60</option>
                  </select>
                </Field>
              </>
            )}
            {kind === "audioToMp4" && (
              <>
                <Field label={t("Background image")} hint={t("Optional. Without an image TikTake uses its default dark background.")}>
                  {image ? (
                    <div className="flex items-center gap-2 rounded-lg border border-line bg-base p-2">
                      <img src={convertFileSrc(image)} alt="" className="h-12 w-12 rounded object-cover" />
                      <div className="min-w-0 flex-1 truncate text-[11px] text-soft" title={image}>{basename(image)}</div>
                      <button title={t("Remove")} onClick={() => setImage(null)} className="text-faint hover:text-accent"><X size={14} /></button>
                    </div>
                  ) : (
                    <Button size="sm" icon={<ImageIcon size={13} />} onClick={pickImage}>{t("Choose image…")}</Button>
                  )}
                </Field>
                <Field label={t("Resolution")}>
                  <select value={res} onChange={(e) => setRes(e.target.value)} className={inputCls}>
                    {RES.map((r) => <option key={r.value} value={r.value}>{r.label}</option>)}
                  </select>
                </Field>
                <label className="flex cursor-pointer items-start gap-2 text-[12px] text-soft">
                  <input type="checkbox" checked={waveform} onChange={(e) => setWaveform(e.target.checked)} className="mt-0.5 accent-[#ff2d3d]" />
                  <span>{t("Animated waveform")}<span className="block text-[11px] text-faint">{t("Draws the sound wave over the background. Takes longer to render.")}</span></span>
                </label>
              </>
            )}
            {kind !== "mp3" && (
              <Field label={t("Quality")} hint={kind === "mp4" ? t("High = CRF 18 · Balanced = 22 · Small = 27") : t("Audio is always AAC 192 kbps.")}>
                <Segmented value={quality} onChange={setQuality} options={[{ value: "high", label: t("High") }, { value: "balanced", label: t("Balanced") }, { value: "small", label: t("Small") }]} />
              </Field>
            )}
            {kind === "mp3" && (
              <Field label={t("MP3 bitrate")} hint={t("A higher bitrate never improves on the source audio — TikTake warns when the source is lower.")}>
                <Segmented value={String(bitrate)} onChange={(v) => setBitrate(+v)} options={["128", "192", "256", "320"].map((v) => ({ value: v, label: `${v}` }))} />
              </Field>
            )}
            <div className="text-[11px] leading-relaxed text-faint">{t("Settings apply when you press Convert. Existing files are never overwritten.")}</div>
          </div>
        </aside>

        <section className="relative min-w-0 flex-1 overflow-auto p-6">
          {dragging && <div className="pointer-events-none absolute inset-4 z-10 flex items-center justify-center rounded-2xl border-2 border-dashed border-accent/60 bg-accent/5 text-sm text-ink">{t("Drop files to add")}</div>}

          <div className="mb-4 flex items-center gap-3">
            <Segmented<Source> value={source} onChange={setSource} options={[{ value: "local", label: t("From your computer") }, { value: "url", label: t("From a link (URL)") }]} />
            <span className="text-[11px] text-faint">{source === "local" ? <><HardDrive size={11} className="mr-1 inline" />{t("Files are processed on this PC with FFmpeg.")}</> : <><Globe size={11} className="mr-1 inline" />{t("Direct file links, Internet Archive and Wikimedia Commons pages.")}</>}</span>
          </div>

          {source === "url" && (
            <div className="mb-5 rounded-xl border border-line bg-panel p-4">
              <div className="flex gap-2">
                <div className="relative min-w-0 flex-1">
                  <Link2 size={14} className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-faint" />
                  <input value={url} onChange={(e) => setUrl(e.target.value)} onKeyDown={(e) => e.key === "Enter" && check()} placeholder="https://…" className={`${inputCls} w-full pl-9`} />
                </div>
                <Button icon={checking ? <Loader2 size={13} className="animate-spin" /> : <Search size={13} />} disabled={!url.trim() || checking} onClick={check}>{t("Check link")}</Button>
              </div>
              <div className="mt-2 text-[11px] leading-relaxed text-faint">
                {t("TikTake only downloads files that the source itself offers for download. YouTube, TikTok, Instagram and similar platforms do not hand their files to other apps, and TikTake does not bypass that.")}
              </div>
              {urlError && (
                <div className="mt-3 rounded-lg border border-accent/30 bg-accent/5 p-3 text-[12px] text-soft">
                  <div className="flex items-start gap-2"><CircleAlert size={14} className="mt-0.5 shrink-0 text-accent" /><span>{urlError}</span></div>
                  <Button size="sm" variant="ghost" className="mt-2" icon={<Upload size={13} />} onClick={() => { setSource("local"); pick(); }}>{t("Use a file from your computer instead")}</Button>
                </div>
              )}
              {checked && (
                <div className="mt-3 flex items-start gap-3 rounded-lg border border-ok/30 bg-ok/5 p-3">
                  <CheckCircle2 size={16} className="mt-0.5 shrink-0 text-ok" />
                  <div className="min-w-0 flex-1 text-[12px]">
                    <div className="truncate font-semibold text-ink">{checked.title}</div>
                    <div className="text-muted">
                      {{ direct: t("Direct file"), internetArchive: "Internet Archive", wikimediaCommons: "Wikimedia Commons" }[checked.source]}
                      {checked.mime ? ` · ${checked.mime}` : ""}{checked.size ? ` · ${bytes(checked.size)}` : ""}
                    </div>
                    <div className="mt-1 text-faint">{checked.note}</div>
                  </div>
                  <Button size="sm" variant="primary" icon={<Download size={13} />} onClick={addUrl}>{t("Add to queue")}</Button>
                </div>
              )}
            </div>
          )}

          {rows.length > 0 && (
            <div className="mb-4 flex items-center gap-4 text-xs text-muted">
              <span>{t("{n} in queue", { n: rows.length })} · {t("{n} done", { n: totals.done })}{totals.failed ? ` · ${t("{n} failed", { n: totals.failed })}` : ""} · {t("output")} {bytes(totals.size)}</span>
              {(batch || overall > 0) && <Progress value={overall} className="max-w-xs" />}
              {(batch || overall > 0) && <span className="font-mono tabular">{Math.round(overall * 100)}%</span>}
              <button className="ml-auto text-faint hover:text-soft" disabled={!!batch} onClick={() => setRows(rows.filter((r) => r.status !== "done"))}>{t("Clear finished")}</button>
            </div>
          )}
          {rows.length === 0 ? (
            source === "local" && (
              <button onClick={pick} className="w-full">
                <Empty icon={<Upload size={30} />} title={kind === "audioToMp4" ? t("Drop audio files here or click to choose") : t("Drop videos here or click to choose")}>
                  {kind === "audioToMp4" ? t("MP3, WAV, M4A, FLAC, OGG → MP4 with a still image. Processed locally with FFmpeg.") : kind === "mp3" ? t("MOV, MKV, WEBM, AVI, WMV, MP4 → MP3. Processed locally with FFmpeg.") : t("MOV, MKV, WEBM, AVI, WMV → MP4 (H.264/AAC). Processed locally with FFmpeg.")}
                </Empty>
              </button>
            )
          ) : (
            <div className="flex flex-col gap-2">
              {rows.map((r) => (
                <div key={r.id} className="flex items-center gap-4 rounded-xl border border-line bg-panel px-4 py-3">
                  <div className="text-faint">{r.kind === "mp3" ? <AudioLines size={18} /> : r.kind === "audioToMp4" ? <Music size={18} /> : <FileVideo size={18} />}</div>
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <input value={r.fileName} disabled={r.status === "running"} onChange={(e) => setRows(rows.map((x) => (x.id === r.id ? { ...x, fileName: e.target.value } : x)))} className="min-w-0 flex-1 truncate bg-transparent text-[13px] font-semibold outline-none" />
                      <span className="text-xs text-faint">.{outExt(r.kind)}</span>
                      <span className="rounded border border-line px-1.5 py-px text-[10px] uppercase tracking-wider text-faint">{{ mp3: "→ MP3", audioToMp4: "MP3 → MP4", mp4: "→ MP4" }[r.kind]}</span>
                    </div>
                    <div className="truncate text-[11px] text-muted" title={r.inputUrl ?? r.input}>
                      {r.inputUrl
                        ? <><Link2 size={10} className="mr-1 inline" />{r.inputUrl}{r.urlInfo?.size ? ` · ${bytes(r.urlInfo.size)}` : ""}</>
                        : <>{basename(r.input)}{r.info ? ` · ${r.info.hasVideo ? `${r.info.displayWidth}×${r.info.displayHeight} · ` : ""}${ts(r.info.duration)}${r.info.hasVideo ? ` · ${r.info.fps.toFixed(0)} fps` : ""} · ${bytes(r.info.size)}${r.info.hasAudio ? "" : ` · ${t("no audio")}`}` : r.probeError ? "" : ` · ${t("reading…")}`}</>}
                    </div>
                    {r.probeError && !r.inputUrl && <div className="mt-1 text-[11px] text-accent">{r.probeError}</div>}
                    {r.status === "running" && <div className="mt-2 flex items-center gap-2"><Progress value={r.progress} className="flex-1" /><span className="text-[10px] text-faint">{r.stage === "download" || (r.inputUrl && !r.stage) ? t("Downloading") : t("Converting")}</span></div>}
                    {r.status === "done" && r.output && <div className="mt-1 truncate text-[11px] text-ok" title={r.output}>{r.output}</div>}
                    {r.note && <div className="mt-1 text-[11px] text-warn">{r.note}</div>}
                    {r.error && <div className="mt-1 text-[11px] text-accent">{r.error}</div>}
                  </div>
                  <div className="flex w-48 items-center justify-end gap-2 text-xs">
                    {r.status === "queued" && <span className="text-faint">{t("Queued")}</span>}
                    {r.status === "running" && <span className="flex items-center gap-1 font-mono text-accent tabular"><Loader2 size={12} className="animate-spin" />{Math.round(r.progress * 100)}%</span>}
                    {r.status === "done" && <><span className="flex items-center gap-1 text-ok"><CheckCircle2 size={13} />{bytes(r.size)}</span>
                      <button title={t("Save as…")} onClick={() => saveAs(r)} className="text-faint hover:text-ink"><Download size={13} /></button>
                      <button title={t("Open")} onClick={() => r.output && openPath(r.output)} className="text-faint hover:text-ink"><Play size={13} /></button>
                      <button title={t("Show in folder")} onClick={() => r.output && revealItemInDir(r.output)} className="text-faint hover:text-ink"><FolderOpen size={13} /></button></>}
                    {r.status === "failed" && <span className="flex items-center gap-1 text-accent"><XCircle size={13} />{t("Failed")}</span>}
                    {r.status === "cancelled" && <span className="flex items-center gap-1 text-muted"><CircleAlert size={13} />{t("Cancelled")}</span>}
                    {r.status !== "running" && <button title={t("Remove")} onClick={() => setRows(rows.filter((x) => x.id !== r.id))} className="text-faint hover:text-accent"><Trash2 size={13} /></button>}
                  </div>
                </div>
              ))}
              {source === "local" && <Button size="sm" variant="ghost" className="self-start" icon={<Upload size={13} />} onClick={pick}>{t("Add more files")}</Button>}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
