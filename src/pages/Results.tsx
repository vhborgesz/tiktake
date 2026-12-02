import { useCallback, useEffect, useMemo, useState } from "react";
import { open, save, ask } from "@tauri-apps/plugin-dialog";
import { openPath, revealItemInDir, openUrl } from "@tauri-apps/plugin-opener";
import { Columns2, Download, ExternalLink, FileArchive, Film, FolderOpen, RefreshCw, Trash2, Wand2, Info, Scissors, Save } from "lucide-react";
import { api, optionsFromSettings, fileSrc, waitJob, type CropMode, type Highlight, type RunSummary } from "../lib/api";
import { platformLabel, ts } from "../lib/format";
import { useStore } from "../lib/store";
import { HighlightCard } from "../components/HighlightCard";
import { TakeEditor } from "../components/TakeEditor";
import { Badge, Button, Empty, Modal, Progress, ScoreRing } from "../components/ui";
import { fmtDate, scoreLabel, t, tk } from "../lib/i18n";

export default function Results() {
  const { resultsRunId, setResultsRunId, toast, startRun, setPage, settings, run } = useStore();
  const [runs, setRuns] = useState<RunSummary[]>([]);
  const [items, setItems] = useState<Highlight[]>([]);
  const [selected, setSelected] = useState<string[]>([]);
  const [detail, setDetail] = useState<Highlight | null>(null);
  const [compare, setCompare] = useState(false);
  const [editing, setEditing] = useState<Highlight | null>(null);
  const [busy, setBusy] = useState<{ label: string; progress: number | null } | null>(null);

  const load = useCallback(async () => {
    const rs = (await api.listRuns()).filter((r) => r.highlights > 0);
    setRuns(rs);
    setItems(await api.listHighlights(resultsRunId ?? undefined));
  }, [resultsRunId]);

  useEffect(() => { load().catch((e) => toast(String(e), "error")); }, [load, toast, run.summary]);

  const sel = useMemo(() => items.filter((h) => selected.includes(h.id)), [items, selected]);
  const targetIds = sel.length ? sel.map((h) => h.id) : items.map((h) => h.id);
  const currentRun = runs.find((r) => r.runId === resultsRunId);

  const job = async (label: string, start: () => Promise<string>) => {
    setBusy({ label, progress: 0 });
    try {
      const id = await start();
      const r = await waitJob(id, (e) => setBusy({ label, progress: e.progress }));
      return r.result;
    } finally {
      setBusy(null);
    }
  };

  const exportMp4 = async () => {
    const dir = await open({ directory: true, title: t("Export MP4 files to…") });
    if (!dir) return;
    try {
      const r = await job(t("Exporting"), () => api.exportHighlights(targetIds, dir as string));
      toast(t("{n} file(s) exported", { n: r.files.length }), "ok");
      revealItemInDir(r.files[0]).catch(() => {});
    } catch (e) { toast(String(e), "error"); }
  };

  const exportZip = async () => {
    const name = `TikTake_${(currentRun?.artist || "highlights").replace(/\W+/g, "_")}.zip`;
    const dest = await save({ title: t("Save ZIP"), defaultPath: name, filters: [{ name: "ZIP", extensions: ["zip"] }] });
    if (!dest) return;
    try {
      const r = await job(t("Zipping"), () => api.exportZip(targetIds, dest, true));
      toast(t("ZIP saved ({mb} MB)", { mb: (r.size / 1e6).toFixed(1) }), "ok");
      revealItemInDir(r.path).catch(() => {});
    } catch (e) { toast(String(e), "error"); }
  };

  const remove = async (ids: string[]) => {
    const ok = await ask(t("Delete {n} highlight(s)? The MP4 files will be removed from disk.", { n: ids.length }), { title: t("Delete highlights"), kind: "warning" });
    if (!ok) return;
    for (const id of ids) await api.deleteHighlight(id, true);
    setSelected([]);
    setDetail(null);
    load();
  };

  const rerender = async (h: Highlight, mode: CropMode) => {
    try {
      const n: Highlight = await job(t("Re-rendering"), () => api.rerenderHighlight(h.id, mode));
      toast(t("Alternative framing rendered"), "ok");
      await load();
      setDetail(n);
    } catch (e) { toast(String(e), "error"); }
  };

  const regenerate = async () => {
    if (!currentRun || !settings) return;
    try {
      // Same artist; when the run had no artist, reuse the run's own source files.
      const own = Array.from(new Set(items.filter((h) => h.runId === currentRun.runId).map((h) => h.sourcePath)));
      const id = await api.startGenerate({
        ...optionsFromSettings(settings, false), artist: currentRun.artist,
        localFiles: currentRun.artist ? [] : own, onlyProvided: !currentRun.artist,
      });
      startRun(id, currentRun.artist);
      setPage("generate");
    } catch (e) { toast(String(e), "error"); }
  };

  const toggle = (id: string) => setSelected((s) => (s.includes(id) ? s.filter((x) => x !== id) : [...s, id]));

  return (
    <div className="flex h-full flex-col">
      <header className="flex flex-wrap items-center gap-3 border-b border-line px-6 py-3.5">
        <div className="mr-2">
          <div className="label">{t("Results studio")}</div>
          <div className="font-display text-xl font-bold tracking-tight">{currentRun ? currentRun.artist || t("Your footage") : t("All highlights")}</div>
        </div>
        <select value={resultsRunId ?? ""} onChange={(e) => { setResultsRunId(e.target.value || null); setSelected([]); }} className="h-9 max-w-xs rounded-lg border border-line-strong bg-panel px-2.5 text-xs text-soft">
          <option value="">{t("All runs")}</option>
          {runs.map((r) => <option key={r.runId} value={r.runId}>{r.artist || t("Your footage")} · {fmtDate(r.startedAt)} · {r.highlights}</option>)}
        </select>
        <div className="ml-auto flex flex-wrap items-center gap-2">
          {sel.length > 0 && <span className="text-xs text-muted">{t("{n} selected", { n: sel.length })}</span>}
          <Button size="sm" icon={<Columns2 size={13} />} disabled={sel.length !== 2} onClick={() => setCompare(true)} title={t("Select exactly two highlights")}>{t("Compare")}</Button>
          <Button size="sm" icon={<Download size={13} />} disabled={!items.length} onClick={exportMp4}>{sel.length ? t("Export selected") : t("Export all")}</Button>
          <Button size="sm" icon={<FileArchive size={13} />} disabled={!items.length} onClick={exportZip}>ZIP</Button>
          <Button size="sm" variant="danger" icon={<Trash2 size={13} />} disabled={!sel.length} onClick={() => remove(sel.map((h) => h.id))}>{t("Delete")}</Button>
          {currentRun?.artist && <Button size="sm" variant="primary" icon={<RefreshCw size={13} />} onClick={regenerate}>{t("New selection")}</Button>}
        </div>
      </header>
      {busy && (
        <div className="flex items-center gap-3 border-b border-line bg-base px-6 py-2 text-xs text-muted">
          <span className="w-28">{busy.label}…</span><Progress value={busy.progress} className="max-w-sm" />
        </div>
      )}
      <div className="flex-1 overflow-auto px-6 py-6">
        {items.length === 0 ? (
          <Empty icon={<Film size={30} />} title={t("No highlights yet")}>{t("Generate takes from the GENERATE tab. Finished clips show up here with preview, timestamps, Viral Score and music suggestions.")}</Empty>
        ) : (
          <div className={`grid gap-4 ${items.some((h) => h.width > h.height) ? "grid-cols-[repeat(auto-fill,minmax(300px,1fr))]" : "grid-cols-[repeat(auto-fill,minmax(210px,1fr))]"}`}>
            {items.map((h) => <HighlightCard key={h.id} h={h} selected={selected.includes(h.id)} onSelect={() => toggle(h.id)} onOpen={() => setDetail(h)} />)}
          </div>
        )}
      </div>

      <Modal open={!!detail} onClose={() => setDetail(null)} title={detail ? `Highlight ${String(detail.index).padStart(2, "0")} · ${detail.artist || t("Your footage")}` : ""} wide>
        {detail && <Detail h={detail} onRerender={rerender} onDelete={() => remove([detail.id])} onEdit={() => { setEditing(detail); setDetail(null); }} />}
      </Modal>

      <Modal open={!!editing} onClose={() => setEditing(null)} title={editing ? `${t("Edit take")} ${String(editing.index).padStart(2, "0")} · ${editing.sourceTitle}` : ""} wide>
        {editing && <TakeEditor target={{ kind: "edit", h: editing }} onCancel={() => { setDetail(editing); setEditing(null); }} onDone={async (n) => { setEditing(null); await load(); setDetail(n); }} />}
      </Modal>

      <Modal open={compare && sel.length === 2} onClose={() => setCompare(false)} title={t("Compare")} wide>
        <div className="grid grid-cols-2 gap-6 p-6">
          {sel.slice(0, 2).map((h) => (
            <div key={h.id} className="flex flex-col items-center gap-3">
              <video src={fileSrc(h.filePath)} poster={fileSrc(h.thumbPath)} controls loop autoPlay muted className="max-h-[60vh] rounded-xl bg-black" />
              <div className="flex items-center gap-3"><ScoreRing score={h.viralScore} size={44} /><div className="font-mono text-xs tabular">{ts(h.start)}–{ts(h.end)} · {h.duration.toFixed(1)}s<div className="font-sans text-muted">{h.sourceTitle}</div></div></div>
              <ScoreBars h={h} />
            </div>
          ))}
        </div>
      </Modal>
    </div>
  );
}

function ScoreBars({ h }: { h: Highlight }) {
  return (
    <div className="flex w-full flex-col gap-1.5">
      {h.scoreBreakdown.map((c) => (
        <div key={c.key} className="grid grid-cols-[1fr_120px_32px] items-center gap-3 text-[11.5px]">
          <span className="text-muted">{scoreLabel(c.key, c.label)} <span className="text-faint">· {Math.round(c.weight * 100)}%</span></span>
          <div className="h-1 overflow-hidden rounded-full bg-line"><div className="h-full rounded-full bg-ink" style={{ width: `${c.value * 100}%` }} /></div>
          <span className="text-right font-mono tabular text-soft">{Math.round(c.value * 100)}</span>
        </div>
      ))}
    </div>
  );
}

function Detail({ h, onRerender, onDelete, onEdit }: { h: Highlight; onRerender: (h: Highlight, m: CropMode) => void; onDelete: () => void; onEdit: () => void }) {
  const { info, toast } = useStore();
  const saveAs = async () => {
    const name = h.filePath.split(/[\\/]/).pop() ?? "take.mp4";
    const dest = await save({ title: t("Save MP4"), defaultPath: name, filters: [{ name: "MP4", extensions: ["mp4"] }] });
    if (!dest) return;
    try {
      await api.copyFile(h.filePath, dest);
      toast(t("Saved to {path}", { path: dest }), "ok");
    } catch (e) { toast(String(e), "error"); }
  };
  const alt: CropMode = h.cropMode === "fitBlur" ? "tracked" : "fitBlur";
  const wide = h.width > h.height;
  return (
    <div className={`grid gap-0 ${wide ? "" : "md:grid-cols-[minmax(0,380px)_1fr]"}`}>
      <div className="flex items-center justify-center bg-black p-4">
        <video key={h.filePath} src={fileSrc(h.filePath)} poster={fileSrc(h.thumbPath)} controls autoPlay className={`${wide ? "max-h-[40vh] w-full" : "max-h-[60vh]"} rounded-lg`} />
      </div>
      <div className="flex flex-col gap-5 p-6">
        <div className="flex items-start gap-4">
          <ScoreRing score={h.viralScore} size={64} />
          <div className="min-w-0">
            <div className="label">{t("Viral Score")}</div>
            <p className="mt-1 text-sm leading-relaxed text-soft">{h.justification}</p>
            <p className="mt-1 text-[11px] text-faint">{info?.viralDisclaimer}</p>
          </div>
        </div>
        {h.aiNote && <div className="flex gap-2 rounded-lg border border-line bg-panel p-3 text-xs text-soft"><Wand2 size={14} className="shrink-0 text-accent" /> {t("AI")}: {h.aiNote}</div>}
        <ScoreBars h={h} />
        <div className="grid grid-cols-2 gap-x-6 gap-y-2.5 text-xs">
          <Meta k={t("File")} v={h.filePath.split(/[\\/]/).pop()} />
          <Meta k={t("Timestamps")} v={`${ts(h.start)} – ${ts(h.end)}`} mono />
          <Meta k={t("Duration")} v={`${h.duration.toFixed(2)} s`} mono />
          <Meta k={t("Resolution")} v={`${h.width} × ${h.height}`} mono />
          <Meta k={t("Source")} v={h.sourceTitle} />
          <Meta k={t("Platform")} v={platformLabel(h.sourcePlatform)} />
          <Meta k={t("Framing")} v={t({ tracked: "Subject-tracked crop", fitBlur: "Full frame + blurred fill", native: "Native aspect" }[h.cropMode])} />
          <Meta k={t("Tags")} v={h.tags.map(tk).join(", ") || "—"} />
        </div>
        {h.cropNote && <div className="flex gap-2 rounded-lg border border-warn/30 bg-warn/5 p-3 text-xs text-soft"><Info size={14} className="shrink-0 text-warn" />{h.cropNote}</div>}
        <div>
          <div className="label mb-2">{t("Recommended music")}</div>
          {h.music.length === 0 ? (
            <div className="text-xs text-muted">{t("Your music library is empty. Add a folder in Settings → Music library to get matches.")}</div>
          ) : (
            <div className="flex flex-col gap-1.5">
              {h.music.map((m) => (
                <div key={m.trackId} className="flex items-center gap-3 rounded-lg border border-line bg-panel px-3 py-2">
                  <span className="w-9 font-mono text-xs text-accent tabular">{Math.round(m.matchScore * 100)}</span>
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-[13px] font-semibold">{m.title}{m.artist ? <span className="font-normal text-muted"> · {m.artist}</span> : null}</div>
                    <div className="truncate text-[11px] text-muted">{tk(m.category)}{m.bpm ? ` · ${Math.round(m.bpm)} BPM` : ""}{m.suggestedOffset != null ? ` · ${t("start at")} ${ts(m.suggestedOffset)}` : ""} — {m.reason}</div>
                  </div>
                  {m.metadataOnly && <Badge tone="muted">{t("Manual")}</Badge>}
                  {m.path && <button onClick={() => openPath(m.path!)} className="text-faint hover:text-ink" title={t("Open track")}><ExternalLink size={13} /></button>}
                </div>
              ))}
            </div>
          )}
        </div>
        <div className="flex flex-wrap gap-2 border-t border-line pt-4">
          <Button size="sm" variant="primary" icon={<Scissors size={13} />} onClick={onEdit}>{t("Edit cut")}</Button>
          <Button size="sm" icon={<Save size={13} />} onClick={saveAs}>{t("Save MP4…")}</Button>
          <Button size="sm" icon={<ExternalLink size={13} />} onClick={() => openPath(h.filePath)}>{t("Open in editor")}</Button>
          <Button size="sm" icon={<FolderOpen size={13} />} onClick={() => revealItemInDir(h.filePath)}>{t("Show in folder")}</Button>
          {h.cropMode !== "native" && <Button size="sm" icon={<Wand2 size={13} />} onClick={() => onRerender(h, alt)}>{alt === "fitBlur" ? t("Alternative: full frame + blur") : t("Alternative: tracked crop")}</Button>}
          {h.sourcePlatform !== "localFile" && <Button size="sm" icon={<ExternalLink size={13} />} onClick={() => openUrl(h.sourceUrl)}>{t("Source page")}</Button>}
          <Button size="sm" variant="danger" icon={<Trash2 size={13} />} onClick={onDelete}>{t("Delete")}</Button>
        </div>
      </div>
    </div>
  );
}

function Meta({ k, v, mono }: { k: string; v: string | undefined; mono?: boolean }) {
  return (
    <div className="min-w-0">
      <div className="label !text-[9.5px]">{k}</div>
      <div className={`truncate text-soft ${mono ? "font-mono tabular" : ""}`} title={v}>{v}</div>
    </div>
  );
}
