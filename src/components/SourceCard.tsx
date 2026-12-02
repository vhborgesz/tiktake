import { Download, ExternalLink, FileVideo, Globe, Play, CircleCheck, CircleSlash, History, MonitorPlay, Paperclip, Scale, Scissors } from "lucide-react";
import { openUrl, openPath } from "@tauri-apps/plugin-opener";
import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { api, fileSrc, optionsFromSettings, waitJob, youtubeId, type RightsStatus, type SourceCandidate } from "../lib/api";
import { bytes, platformLabel, ts } from "../lib/format";
import { useStore } from "../lib/store";
import { Badge, Button, Modal } from "./ui";
import { TakeEditor } from "./TakeEditor";
import { categoryLabel, t, tk } from "../lib/i18n";

// Technical availability of the file.
const procBadge = {
  processable: { tone: "ok" as const, label: "Processable", icon: CircleCheck },
  previewOnly: { tone: "neutral" as const, label: "Preview only", icon: Globe },
  unverified: { tone: "muted" as const, label: "Older run", icon: History },
  unavailable: { tone: "muted" as const, label: "Unavailable", icon: CircleSlash },
};
// Rights information — informational, never a gate.
const rightsLabel: Record<RightsStatus, string> = { licensed: "Open license", userProvided: "Your source", unknown: "License not informed" };
const VIDEO_EXT = ["mp4", "mov", "mkv", "webm", "avi", "wmv", "m4v", "mpg", "mpeg", "ts", "ogv"];

export function SourceCard({ s, runId }: { s: SourceCandidate; runId: string | null }) {
  const [preview, setPreview] = useState(false);
  const [thumbFailed, setThumbFailed] = useState(false);
  const [dl, setDl] = useState<number | null>(null);
  const [cutting, setCutting] = useState(false);
  const { toast, settings, keys, run, startRun, setPage, setResultsRunId } = useStore();
  const canCut = !!runId && !run.running && s.processability === "processable" && !!s.localPath;
  const b = procBadge[s.processability] ?? procBadge.unavailable;
  const rights = s.rights ?? "unknown";
  const isLocal = s.platform === "localFile";
  const canPreview = !!s.embedUrl || (isLocal && s.processability !== "unavailable") || !!s.localPath;
  const canDownload = s.processability === "processable" && !isLocal && !!runId && (!!s.downloadUrl || !!s.localPath);

  // Preview-only source (e.g. YouTube): process your own copy of the video, keeping this link as the origin.
  const attachAndProcess = async () => {
    if (!settings) return;
    const f = await open({ multiple: false, title: t("Your copy of this video"), filters: [{ name: t("Video"), extensions: VIDEO_EXT }] });
    if (!f) return;
    const base = optionsFromSettings(settings, !!keys.anthropic);
    const yt = youtubeId(s.url);
    try {
      const id = await api.startGenerate({
        ...base, artist: run.artist, onlyProvided: true,
        youtubeSources: yt ? [{ url: s.url, file: f as string }] : [],
        localFiles: yt ? [] : [f as string],
      });
      startRun(id, run.artist);
    } catch (e) {
      toast(String(e), "error");
    }
  };

  const download = async () => {
    const dir = await open({ directory: true, title: t("Save original file to…") });
    if (!dir || !runId) return;
    try {
      setDl(0);
      const id = await api.downloadSource(runId, s.id, dir as string);
      const r = await waitJob(id, (e) => setDl(e.progress ?? null));
      toast(`${t("Saved")} ${r.result.path}${r.result.license ? ` · ${r.result.license}` : ""}`, "ok");
    } catch (e) {
      toast(String(e), "error");
    } finally {
      setDl(null);
    }
  };

  return (
    <div className="group flex gap-3 rounded-xl border border-line bg-panel p-2.5 transition hover:border-line-strong">
      <button onClick={() => canPreview && setPreview(true)} className="relative aspect-video w-36 shrink-0 overflow-hidden rounded-lg bg-raised" disabled={!canPreview}>
        {s.thumbnail && !thumbFailed ? (
          <img src={/^https?:/.test(s.thumbnail) ? s.thumbnail : fileSrc(s.thumbnail)} alt="" onError={() => setThumbFailed(true)} className="h-full w-full object-cover opacity-90 transition group-hover:opacity-100" loading="lazy" />
        ) : (
          <div className="flex h-full items-center justify-center text-faint"><FileVideo size={22} /></div>
        )}
        {canPreview && <div className="absolute inset-0 flex items-center justify-center bg-black/40 opacity-0 transition group-hover:opacity-100"><Play size={22} fill="white" /></div>}
        {s.durationSec ? <span className="absolute bottom-1 right-1 rounded bg-black/75 px-1 font-mono text-[10px] tabular">{ts(s.durationSec)}</span> : null}
      </button>
      <div className="min-w-0 flex-1">
        <div className="flex items-start justify-between gap-2">
          <div className="line-clamp-2 text-[13px] font-semibold leading-snug" title={s.title}>{s.title}</div>
        </div>
        <div className="mt-1 flex flex-wrap items-center gap-1.5 text-[11px] text-muted">
          {s.platform === "youtube" ? <MonitorPlay size={12} /> : null}
          <span>{platformLabel(s.platform)}</span>
          {s.channel && <span className="truncate">· {s.channel}</span>}
          {s.height ? <span>· {s.height}p</span> : null}
          {s.fileSize ? <span>· {bytes(s.fileSize)}</span> : null}
          <span>· {categoryLabel(s.category, tk(s.category))}</span>
        </div>
        <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
          <Badge tone={b.tone} title={s.processabilityReason}><b.icon size={10} /> {t(b.label)}</Badge>
          {s.official && <Badge tone="accent">{t("Official")}</Badge>}
          <Badge tone="muted" title={s.rightsNote ?? s.licenseUrl ?? undefined}>
            <Scale size={10} /> {rights === "licensed" && s.license ? (tk(s.license).length > 26 ? tk(s.license).slice(0, 26) + "…" : tk(s.license)) : t(rightsLabel[rights])}
          </Badge>
        </div>
        <div className="mt-1.5 line-clamp-2 text-[11px] leading-relaxed text-faint" title={s.processabilityReason}>{s.validation && s.processability !== "previewOnly" ? `${s.validation} — ` : ""}{s.processabilityReason}</div>
        {s.rightsNote && <div className="mt-1 line-clamp-2 text-[10.5px] leading-snug text-faint/80" title={s.rightsNote}><Scale size={9} className="mr-1 inline" />{s.rightsNote}</div>}
        {s.suggestedTimestamps.length > 0 && (
          <div className="mt-2">
            <div className="label mb-1 !text-[9.5px]">{t("Suggested timestamps")} · {s.suggestedTimestamps[0].basis.toLowerCase()}</div>
            <div className="flex flex-wrap gap-1">
              {s.suggestedTimestamps.slice(0, 8).map((t, i) => (
                <button key={i} onClick={() => openUrl(`${s.url}&t=${Math.floor(t.start)}s`)} className="rounded border border-line px-1.5 py-0.5 font-mono text-[10.5px] text-soft hover:border-accent/50 hover:text-ink" title={t.label}>
                  {ts(t.start)}{t.end ? `–${ts(t.end)}` : ""} <span className="font-sans text-muted">{t.label.slice(0, 18)}</span>
                </button>
              ))}
            </div>
          </div>
        )}
        <div className="mt-2 flex flex-wrap gap-1.5">
          {canPreview && <Button size="sm" variant="ghost" icon={<Play size={12} />} onClick={() => setPreview(true)}>{t("Preview")}</Button>}
          <Button size="sm" variant="ghost" icon={<ExternalLink size={12} />} onClick={() => (isLocal ? openPath(s.url) : openUrl(s.url))}>{isLocal ? t("Open file") : t("Open source")}</Button>
          {canCut && <Button size="sm" variant="outline" icon={<Scissors size={12} />} onClick={() => setCutting(true)} title={t("Choose the start and end yourself")}>{t("Cut take")}</Button>}
          {s.processability === "previewOnly" && !run.running && (
            <Button size="sm" variant="outline" icon={<Paperclip size={12} />} onClick={attachAndProcess} title={t("Generate takes from your own copy of this video. The link stays recorded as the origin.")}>{t("Attach file")}</Button>
          )}
          {canDownload && (
            <Button size="sm" variant="ghost" icon={<Download size={12} />} onClick={download} disabled={dl !== null}>
              {dl !== null ? `${t("Downloading")} ${Math.round((dl ?? 0) * 100)}%` : t("Download")}
            </Button>
          )}
        </div>
      </div>
      <Modal open={cutting} onClose={() => setCutting(false)} title={`${t("New take")} · ${s.title}`} wide>
        {cutting && runId && (
          <TakeEditor target={{ kind: "create", runId, source: s }} onCancel={() => setCutting(false)}
            onDone={() => { setCutting(false); setResultsRunId(runId); setPage("results"); }} />
        )}
      </Modal>
      <Modal open={preview} onClose={() => setPreview(false)} title={s.title} wide>
        <div className="bg-black">
          {s.embedUrl ? (
            <iframe src={s.embedUrl} className="aspect-video w-full" allow="autoplay; encrypted-media; picture-in-picture; fullscreen" allowFullScreen title={s.title} referrerPolicy="strict-origin-when-cross-origin" />
          ) : (
            <video src={fileSrc(s.localPath ?? s.url)} controls autoPlay className="aspect-video w-full" />
          )}
        </div>
        <div className="px-5 py-3 text-xs text-muted">{s.processabilityReason}</div>
      </Modal>
    </div>
  );
}
