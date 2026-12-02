import { Download, ExternalLink, FileVideo, Globe, Play, ShieldAlert, ShieldCheck, ShieldOff, MonitorPlay } from "lucide-react";
import { openUrl, openPath } from "@tauri-apps/plugin-opener";
import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { api, fileSrc, waitJob, type SourceCandidate } from "../lib/api";
import { bytes, platformLabel, ts } from "../lib/format";
import { useStore } from "../lib/store";
import { Badge, Button, Modal } from "./ui";
import { categoryLabel, t, tk } from "../lib/i18n";

const procBadge = {
  processable: { tone: "ok" as const, label: "Processable", icon: ShieldCheck },
  previewOnly: { tone: "neutral" as const, label: "Preview only", icon: Globe },
  unverified: { tone: "warn" as const, label: "Unverified", icon: ShieldAlert },
  unavailable: { tone: "muted" as const, label: "Unavailable", icon: ShieldOff },
};

export function SourceCard({ s, runId }: { s: SourceCandidate; runId: string | null }) {
  const [preview, setPreview] = useState(false);
  const [dl, setDl] = useState<number | null>(null);
  const { toast } = useStore();
  const b = procBadge[s.processability];
  const isLocal = s.platform === "localFile";
  const canPreview = !!s.embedUrl || (isLocal && s.processability !== "unavailable") || !!s.localPath;
  const canDownload = s.processability === "processable" && !isLocal && !!runId && (!!s.downloadUrl || !!s.localPath);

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
        {s.thumbnail ? (
          <img src={/^https?:/.test(s.thumbnail) ? s.thumbnail : fileSrc(s.thumbnail)} alt="" className="h-full w-full object-cover opacity-90 transition group-hover:opacity-100" loading="lazy" />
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
          {s.license && <Badge tone="muted" title={s.licenseUrl ?? undefined}>{tk(s.license).length > 28 ? tk(s.license).slice(0, 28) + "…" : tk(s.license)}</Badge>}
        </div>
        <div className="mt-1.5 line-clamp-2 text-[11px] leading-relaxed text-faint" title={s.processabilityReason}>{s.validation && s.processability !== "previewOnly" ? `${s.validation} — ` : ""}{s.processabilityReason}</div>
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
        <div className="mt-2 flex gap-1.5">
          {canPreview && <Button size="sm" variant="ghost" icon={<Play size={12} />} onClick={() => setPreview(true)}>{t("Preview")}</Button>}
          <Button size="sm" variant="ghost" icon={<ExternalLink size={12} />} onClick={() => (isLocal ? openPath(s.url) : openUrl(s.url))}>{isLocal ? t("Open file") : t("Open source")}</Button>
          {canDownload && (
            <Button size="sm" variant="ghost" icon={<Download size={12} />} onClick={download} disabled={dl !== null}>
              {dl !== null ? `${t("Downloading")} ${Math.round((dl ?? 0) * 100)}%` : t("Download")}
            </Button>
          )}
        </div>
      </div>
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
