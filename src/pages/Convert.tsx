import { useEffect, useMemo, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { openPath, revealItemInDir } from "@tauri-apps/plugin-opener";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { AudioLines, CheckCircle2, CircleAlert, FileVideo, FolderOpen, Loader2, Play, Square, Trash2, Upload, XCircle } from "lucide-react";
import { api, onConvert, type ConvertJob, type ConvertKind, type MediaInfo } from "../lib/api";
import { basename, bytes, ts } from "../lib/format";
import { useStore } from "../lib/store";
import { Button, Empty, Field, inputCls, Progress, Segmented } from "../components/ui";
import { t } from "../lib/i18n";

const INPUT_EXT = ["mov", "mkv", "webm", "avi", "wmv", "mp4", "m4v", "flv", "mpg", "mpeg", "ts", "ogv"];

interface Row {
  id: string; input: string; kind: ConvertKind; fileName: string; info: MediaInfo | null; probeError: string | null;
  status: "queued" | "running" | "done" | "failed" | "cancelled"; progress: number; output?: string; size?: number; note?: string | null; error?: string | null;
}

export default function Convert() {
  const { settings, toast } = useStore();
  const [kind, setKind] = useState<ConvertKind>("mp4");
  const [rows, setRows] = useState<Row[]>([]);
  const [outDir, setOutDir] = useState("");
  const [height, setHeight] = useState<string>("orig");
  const [customH, setCustomH] = useState(1080);
  const [fps, setFps] = useState<string>("orig");
  const [quality, setQuality] = useState<"high" | "balanced" | "small">("high");
  const [bitrate, setBitrate] = useState(320);
  const [batch, setBatch] = useState<string | null>(null);
  const [overall, setOverall] = useState(0);
  const [dragging, setDragging] = useState(false);

  useEffect(() => {
    if (settings && !outDir) { setOutDir(settings.outputDir.replace(/[\\/]?$/, "") + (settings.outputDir.includes("\\") ? "\\Converted" : "/Converted")); setBitrate(settings.mp3Bitrate); setQuality((settings.convertQuality as any) || "high"); }
  }, [settings, outDir]);

  useEffect(() => {
    const un = onConvert((e) => {
      if (e.status === "batchDone") { setBatch(null); setOverall(1); return; }
      setOverall(e.overall);
      setRows((rs) => rs.map((r) => r.id !== e.jobId ? r : {
        ...r, status: e.status as Row["status"], progress: e.progress,
        output: e.result?.output ?? r.output, size: e.result?.size ?? r.size, note: e.result?.note ?? r.note, error: e.error,
      }));
    });
    return () => { un.then((f) => f()); };
  }, []);

  const addPaths = async (paths: string[]) => {
    const vids = paths.filter((p) => INPUT_EXT.includes(p.split(".").pop()?.toLowerCase() ?? ""));
    if (vids.length < paths.length) toast(t("{n} file(s) ignored (unsupported type)", { n: paths.length - vids.length }));
    const fresh: Row[] = vids.map((p) => ({ id: crypto.randomUUID(), input: p, kind, fileName: basename(p).replace(/\.[^.]+$/, ""), info: null, probeError: null, status: "queued", progress: 0 }));
    setRows((r) => [...r, ...fresh]);
    for (const f of fresh) {
      api.probeMedia(f.input)
        .then((info) => setRows((rs) => rs.map((r) => (r.id === f.id ? { ...r, info } : r))))
        .catch((e) => setRows((rs) => rs.map((r) => (r.id === f.id ? { ...r, probeError: String(e) } : r))));
    }
  };

  useEffect(() => {
    const un = getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === "over" || e.payload.type === "enter") setDragging(true);
      else if (e.payload.type === "drop") { setDragging(false); addPaths(e.payload.paths); }
      else setDragging(false);
    });
    return () => { un.then((f) => f()); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [kind]);

  const pick = async () => {
    const r = await open({ multiple: true, title: t("Choose videos"), filters: [{ name: t("Video"), extensions: INPUT_EXT }] });
    if (r) addPaths(Array.isArray(r) ? r : [r]);
  };

  const pending = rows.filter((r) => r.status === "queued" || r.status === "failed" || r.status === "cancelled");
  const start = async () => {
    if (!outDir) return toast(t("Choose a destination folder."));
    const jobs: ConvertJob[] = pending.map((r) => ({
      id: r.id, input: r.input, kind: r.kind, outputDir: outDir, fileName: r.fileName || null,
      height: r.kind === "mp4" && height !== "orig" ? (height === "custom" ? customH : +height) : null,
      fps: r.kind === "mp4" && fps !== "orig" ? +fps : null, quality, bitrate,
    }));
    if (!jobs.length) return;
    setRows((rs) => rs.map((r) => (jobs.some((j) => j.id === r.id) ? { ...r, status: "queued", progress: 0, error: null } : r)));
    setOverall(0);
    try { setBatch(await api.startConvert(jobs)); } catch (e) { toast(String(e), "error"); }
  };

  const totals = useMemo(() => ({
    done: rows.filter((r) => r.status === "done").length,
    failed: rows.filter((r) => r.status === "failed").length,
    size: rows.reduce((a, r) => a + (r.size ?? 0), 0),
  }), [rows]);

  return (
    <div className="flex h-full flex-col">
      <header className="flex items-center gap-4 border-b border-line px-6 py-3.5">
        <div>
          <div className="label">{t("Convert & download")}</div>
          <div className="font-display text-xl font-bold tracking-tight">{t("Media converter")}</div>
        </div>
        <div className="ml-6"><Segmented<ConvertKind> value={kind} onChange={setKind} options={[{ value: "mp4", label: t("Video → MP4") }, { value: "mp3", label: t("Video → MP3") }]} /></div>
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
            <Field label={t("Destination")}>
              <div className="flex gap-1.5">
                <input value={outDir} onChange={(e) => setOutDir(e.target.value)} className={`${inputCls} min-w-0 flex-1 text-xs`} />
                <Button size="sm" className="h-10" icon={<FolderOpen size={13} />} onClick={async () => { const d = await open({ directory: true }); if (d) setOutDir(d as string); }} />
              </div>
            </Field>
            {kind === "mp4" ? (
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
                <Field label={t("Quality")} hint={t("High = CRF 18 · Balanced = 22 · Small = 27")}>
                  <Segmented value={quality} onChange={setQuality} options={[{ value: "high", label: t("High") }, { value: "balanced", label: t("Balanced") }, { value: "small", label: t("Small") }]} />
                </Field>
              </>
            ) : (
              <Field label={t("MP3 bitrate")} hint={t("A higher bitrate never improves on the source audio — TikTake warns when the source is lower.")}>
                <Segmented value={String(bitrate)} onChange={(v) => setBitrate(+v)} options={["128", "192", "256", "320"].map((v) => ({ value: v, label: `${v}` }))} />
              </Field>
            )}
            <div className="text-[11px] leading-relaxed text-faint">{t("New files get the current mode ({mode}). Existing files are never overwritten.", { mode: kind.toUpperCase() })}</div>
          </div>
        </aside>

        <section className="relative min-w-0 flex-1 overflow-auto p-6">
          {dragging && <div className="pointer-events-none absolute inset-4 z-10 flex items-center justify-center rounded-2xl border-2 border-dashed border-accent/60 bg-accent/5 text-sm text-ink">{t("Drop videos to add")}</div>}
          {rows.length > 0 && (
            <div className="mb-4 flex items-center gap-4 text-xs text-muted">
              <span>{t("{n} in queue", { n: rows.length })} · {t("{n} done", { n: totals.done })}{totals.failed ? ` · ${t("{n} failed", { n: totals.failed })}` : ""} · {t("output")} {bytes(totals.size)}</span>
              {(batch || overall > 0) && <Progress value={overall} className="max-w-xs" />}
              <span className="font-mono tabular">{Math.round(overall * 100)}%</span>
              <button className="ml-auto text-faint hover:text-soft" disabled={!!batch} onClick={() => setRows(rows.filter((r) => r.status !== "done"))}>{t("Clear finished")}</button>
            </div>
          )}
          {rows.length === 0 ? (
            <button onClick={pick} className="w-full">
              <Empty icon={<Upload size={30} />} title={t("Drop videos here or click to choose")}>{t("MOV, MKV, WEBM, AVI, WMV, MP4 → MP4 (H.264/AAC) or MP3. Processed locally with FFmpeg.")}</Empty>
            </button>
          ) : (
            <div className="flex flex-col gap-2">
              {rows.map((r) => (
                <div key={r.id} className="flex items-center gap-4 rounded-xl border border-line bg-panel px-4 py-3">
                  <div className="text-faint">{r.kind === "mp3" ? <AudioLines size={18} /> : <FileVideo size={18} />}</div>
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <input value={r.fileName} disabled={r.status === "running"} onChange={(e) => setRows(rows.map((x) => (x.id === r.id ? { ...x, fileName: e.target.value } : x)))} className="min-w-0 flex-1 truncate bg-transparent text-[13px] font-semibold outline-none" />
                      <span className="text-xs text-faint">.{r.kind}</span>
                    </div>
                    <div className="truncate text-[11px] text-muted" title={r.input}>
                      {basename(r.input)}{r.info ? ` · ${r.info.displayWidth}×${r.info.displayHeight} · ${ts(r.info.duration)} · ${r.info.fps.toFixed(0)} fps · ${bytes(r.info.size)}${r.info.hasAudio ? "" : ` · ${t("no audio")}`}` : r.probeError ? ` · ${r.probeError}` : ` · ${t("reading…")}`}
                    </div>
                    {r.status === "running" && <Progress value={r.progress} className="mt-2" />}
                    {r.note && <div className="mt-1 text-[11px] text-warn">{r.note}</div>}
                    {r.error && <div className="mt-1 text-[11px] text-accent">{r.error}</div>}
                  </div>
                  <div className="flex w-36 items-center justify-end gap-2 text-xs">
                    {r.status === "queued" && <span className="text-faint">{t("Queued")}</span>}
                    {r.status === "running" && <span className="flex items-center gap-1 font-mono text-accent tabular"><Loader2 size={12} className="animate-spin" />{Math.round(r.progress * 100)}%</span>}
                    {r.status === "done" && <><span className="flex items-center gap-1 text-ok"><CheckCircle2 size={13} />{bytes(r.size)}</span>
                      <button title={t("Open")} onClick={() => r.output && openPath(r.output)} className="text-faint hover:text-ink"><Play size={13} /></button>
                      <button title={t("Show in folder")} onClick={() => r.output && revealItemInDir(r.output)} className="text-faint hover:text-ink"><FolderOpen size={13} /></button></>}
                    {r.status === "failed" && <span className="flex items-center gap-1 text-accent"><XCircle size={13} />{t("Failed")}</span>}
                    {r.status === "cancelled" && <span className="flex items-center gap-1 text-muted"><CircleAlert size={13} />{t("Cancelled")}</span>}
                    {r.status !== "running" && <button title={t("Remove")} onClick={() => setRows(rows.filter((x) => x.id !== r.id))} className="text-faint hover:text-accent"><Trash2 size={13} /></button>}
                  </div>
                </div>
              ))}
              <Button size="sm" variant="ghost" className="self-start" icon={<Upload size={13} />} onClick={pick}>{t("Add more files")}</Button>
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
