import { useEffect, useState, type ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { openPath, openUrl } from "@tauri-apps/plugin-opener";
import { CheckCircle2, FolderOpen, KeyRound, Loader2, Music2, Plus, RefreshCw, Save, Trash2, TriangleAlert, XCircle } from "lucide-react";
import { api, waitJob, type AppSettings, type MusicTrack } from "../lib/api";
import { ts } from "../lib/format";
import { useStore } from "../lib/store";
import { Badge, Button, Field, inputCls, Progress, Segmented } from "../components/ui";

function Section({ title, desc, children }: { title: string; desc?: string; children: ReactNode }) {
  return (
    <section className="grid grid-cols-[220px_1fr] gap-8 border-b border-line py-7">
      <div>
        <div className="font-display text-[15px] font-bold">{title}</div>
        {desc && <p className="mt-1.5 text-[11.5px] leading-relaxed text-muted">{desc}</p>}
      </div>
      <div className="flex min-w-0 flex-col gap-4">{children}</div>
    </section>
  );
}

function Toggle({ on, onChange, label, hint }: { on: boolean; onChange: (v: boolean) => void; label: string; hint?: string }) {
  return (
    <label className="flex cursor-pointer items-start gap-3">
      <button type="button" onClick={() => onChange(!on)} className={`mt-0.5 h-5 w-9 shrink-0 rounded-full p-0.5 transition ${on ? "bg-accent" : "bg-line-strong"}`} aria-pressed={on}>
        <span className={`block h-4 w-4 rounded-full bg-white transition ${on ? "translate-x-4" : ""}`} />
      </button>
      <span><span className="text-[13px]">{label}</span>{hint && <span className="block text-[11px] text-muted">{hint}</span>}</span>
    </label>
  );
}

function DirField({ label, hint, value, onChange }: { label: string; hint?: string; value: string; onChange: (v: string) => void }) {
  return (
    <Field label={label} hint={hint}>
      <div className="flex gap-1.5">
        <input value={value} onChange={(e) => onChange(e.target.value)} className={`${inputCls} min-w-0 flex-1 text-xs`} placeholder="Not set" />
        <Button size="sm" className="h-10" icon={<FolderOpen size={13} />} onClick={async () => { const d = await open({ directory: true }); if (d) onChange(d as string); }} />
      </div>
    </Field>
  );
}

function KeyRow({ provider, label, hint, link }: { provider: "youtube" | "anthropic"; label: string; hint: string; link: string }) {
  const { keys, setKeys, toast } = useStore();
  const [val, setVal] = useState("");
  const masked = keys[provider];
  return (
    <div className="rounded-xl border border-line bg-base p-4">
      <div className="flex items-center gap-2">
        <KeyRound size={14} className="text-muted" />
        <span className="text-[13px] font-semibold">{label}</span>
        {masked ? <Badge tone="ok">Stored · {masked}</Badge> : <Badge tone="muted">Not set</Badge>}
        <button onClick={() => openUrl(link)} className="ml-auto text-[11px] text-muted underline-offset-2 hover:text-ink hover:underline">How to get a key</button>
      </div>
      <p className="mt-1.5 text-[11px] text-muted">{hint}</p>
      <div className="mt-3 flex gap-1.5">
        <input type="password" autoComplete="off" spellCheck={false} value={val} onChange={(e) => setVal(e.target.value)} placeholder={masked ? "Replace key…" : "Paste key…"} className={`${inputCls} min-w-0 flex-1 font-mono text-xs`} />
        <Button size="sm" className="h-10" variant="primary" disabled={!val.trim()} onClick={async () => {
          try { setKeys(await api.setApiKey(provider, val.trim())); setVal(""); toast(`${label} saved to the system keychain`, "ok"); } catch (e) { toast(String(e), "error"); }
        }}>Save</Button>
        {masked && <Button size="sm" className="h-10" variant="ghost" icon={<Trash2 size={13} />} onClick={async () => {
          try { setKeys(await api.deleteApiKey(provider)); toast(`${label} removed`); } catch (e) { toast(String(e), "error"); }
        }} />}
      </div>
    </div>
  );
}

function MusicLibrary({ musicDir }: { musicDir: string }) {
  const { info, toast } = useStore();
  const [tracks, setTracks] = useState<MusicTrack[]>([]);
  const [scan, setScan] = useState<{ id: string; p: number | null; msg: string } | null>(null);
  const [manual, setManual] = useState({ title: "", artist: "", category: "Dark Trap", bpm: "", reference: "" });
  const reload = () => api.listTracks().then(setTracks).catch((e) => toast(String(e), "error"));
  useEffect(() => { reload(); }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const runScan = async (dir: string, files?: string[]) => {
    try {
      const id = await api.scanMusic(dir, files);
      setScan({ id, p: 0, msg: "Starting…" });
      const r = await waitJob(id, (e) => setScan({ id, p: e.progress, msg: e.message }));
      toast(r.message || "Library updated", "ok");
    } catch (e) { toast(String(e), "error"); }
    finally { setScan(null); reload(); }
  };

  return (
    <>
      <div className="flex flex-wrap gap-2">
        <Button size="sm" icon={<RefreshCw size={13} />} disabled={!musicDir || !!scan} onClick={() => runScan(musicDir)}>Scan music folder</Button>
        <Button size="sm" icon={<Plus size={13} />} disabled={!!scan} onClick={async () => {
          const f = await open({ multiple: true, filters: [{ name: "Audio", extensions: ["mp3", "wav", "flac", "m4a", "aac", "ogg", "opus"] }] });
          if (f) runScan("", Array.isArray(f) ? f : [f]);
        }}>Add audio files</Button>
        {scan && <Button size="sm" variant="danger" onClick={() => api.cancelJob(scan.id)}>Cancel</Button>}
      </div>
      {scan && <div className="flex items-center gap-3 text-[11px] text-muted"><Loader2 size={12} className="animate-spin" /><Progress value={scan.p} className="max-w-xs" /><span className="truncate">{scan.msg}</span></div>}
      <p className="text-[11px] leading-relaxed text-faint">Files are analysed locally (BPM, energy, brightness, bass, dynamics). Categories are heuristic suggestions from those features. TikTake never downloads music; only tracks you own or are licensed to use should be added.</p>

      <details className="rounded-xl border border-line bg-base p-4">
        <summary className="cursor-pointer text-[12.5px] font-semibold">Add a reference track (metadata only)</summary>
        <p className="mt-1 text-[11px] text-muted">For songs you don't have as files. They can be recommended but never mixed into a render.</p>
        <div className="mt-3 grid grid-cols-2 gap-2">
          <input className={inputCls} placeholder="Title *" value={manual.title} onChange={(e) => setManual({ ...manual, title: e.target.value })} />
          <input className={inputCls} placeholder="Artist" value={manual.artist} onChange={(e) => setManual({ ...manual, artist: e.target.value })} />
          <select className={inputCls} value={manual.category} onChange={(e) => setManual({ ...manual, category: e.target.value })}>
            {(info?.musicCategories ?? []).map((c) => <option key={c}>{c}</option>)}
          </select>
          <input className={inputCls} type="number" placeholder="BPM" value={manual.bpm} onChange={(e) => setManual({ ...manual, bpm: e.target.value })} />
          <input className={`${inputCls} col-span-2`} placeholder="Reference link (optional)" value={manual.reference} onChange={(e) => setManual({ ...manual, reference: e.target.value })} />
        </div>
        <Button size="sm" className="mt-3" variant="primary" disabled={!manual.title.trim()} onClick={async () => {
          try {
            await api.addManualTrack({ title: manual.title, artist: manual.artist || null, category: manual.category, bpm: manual.bpm ? +manual.bpm : null, reference: manual.reference || null, moods: [] });
            setManual({ ...manual, title: "", artist: "", bpm: "", reference: "" }); reload();
          } catch (e) { toast(String(e), "error"); }
        }}>Add</Button>
      </details>

      <div className="overflow-hidden rounded-xl border border-line">
        <div className="grid grid-cols-[1fr_130px_60px_70px_60px_28px] gap-3 border-b border-line bg-raised px-3 py-2 text-[10px] uppercase tracking-wider text-faint">
          <span>Track · {tracks.length}</span><span>Category</span><span>BPM</span><span>Energy</span><span>Length</span><span />
        </div>
        <div className="max-h-[320px] overflow-auto">
          {tracks.length === 0 && <div className="px-3 py-6 text-center text-[12px] text-muted">No tracks yet. Music recommendations need a local library.</div>}
          {tracks.map((t) => (
            <div key={t.id} className="grid grid-cols-[1fr_130px_60px_70px_60px_28px] items-center gap-3 border-b border-line/60 px-3 py-2 text-[12px] last:border-0">
              <div className="min-w-0">
                <div className="flex items-center gap-1.5 truncate"><Music2 size={11} className="shrink-0 text-accent" /><span className="truncate">{t.title}</span>{t.manual && <Badge tone="muted">reference</Badge>}</div>
                <div className="truncate text-[10.5px] text-faint" title={t.path ?? t.reference ?? ""}>{t.artist ?? "—"}</div>
              </div>
              <span className="truncate text-muted">{t.category}</span>
              <span className="font-mono tabular text-soft" title={t.bpm ? `confidence ${(t.bpmConfidence * 100).toFixed(0)}%` : ""}>{t.bpm ? Math.round(t.bpm) : "—"}</span>
              <span>{t.manual ? "—" : <Progress value={t.energy} />}</span>
              <span className="font-mono tabular text-muted">{t.duration ? ts(t.duration) : "—"}</span>
              <button onClick={async () => { await api.deleteTrack(t.id); reload(); }} className="text-faint hover:text-accent" title="Remove from library (file is kept)"><Trash2 size={13} /></button>
            </div>
          ))}
        </div>
      </div>
    </>
  );
}

export default function Settings() {
  const { settings, saveSettings, info, refreshInfo, keys, toast } = useStore();
  const [s, setS] = useState<AppSettings | null>(settings);
  const [trending, setTrending] = useState<{ title: string; channel: string; url: string }[] | null>(null);
  const [trendBusy, setTrendBusy] = useState(false);
  useEffect(() => { if (settings && !s) setS(settings); }, [settings, s]);
  if (!s) return <div className="p-8 text-sm text-muted">Loading settings…</div>;
  const set = <K extends keyof AppSettings>(k: K, v: AppSettings[K]) => setS({ ...s, [k]: v });
  const dirty = JSON.stringify(s) !== JSON.stringify(settings);

  const save = async () => {
    if (s.minDuration > s.maxDuration) return toast("Minimum duration must be ≤ maximum.", "error");
    try { await saveSettings(s); await refreshInfo(); toast("Settings saved", "ok"); } catch (e) { toast(String(e), "error"); }
  };

  return (
    <div className="flex h-full flex-col">
      <header className="flex items-center gap-4 border-b border-line px-6 py-3.5">
        <div>
          <div className="label">Settings</div>
          <div className="font-display text-xl font-bold tracking-tight">Preferences &amp; integrations</div>
        </div>
        <div className="ml-auto flex items-center gap-2">
          {dirty && <span className="text-[11px] text-warn">Unsaved changes</span>}
          <Button size="sm" variant="ghost" disabled={!dirty} onClick={() => setS(settings)}>Revert</Button>
          <Button size="sm" variant="primary" icon={<Save size={13} />} disabled={!dirty} onClick={save}>Save</Button>
        </div>
      </header>
      <div className="flex-1 overflow-auto px-8">
        <div className="mx-auto max-w-4xl">
          <Section title="Engine" desc="FFmpeg does all decoding, analysis input and encoding locally.">
            <div className="flex items-center gap-2 text-[12.5px]">
              {info?.ffmpeg.ok ? <CheckCircle2 size={15} className="text-ok" /> : <XCircle size={15} className="text-accent" />}
              <span>{info?.ffmpeg.ok ? info.ffmpeg.version : "FFmpeg not found"}</span>
            </div>
            {info?.ffmpeg.ok ? <div className="truncate font-mono text-[11px] text-faint">{info.ffmpeg.path}</div> : <div className="text-[11.5px] text-muted">{info?.ffmpeg.error} Install FFmpeg (it must include ffprobe), add it to PATH, or point to its folder below.</div>}
            <DirField label="FFmpeg folder (optional)" hint="Folder containing ffmpeg and ffprobe. Empty = bundled copy, then PATH." value={s.ffmpegDir} onChange={(v) => set("ffmpegDir", v)} />
            <div className="flex items-center gap-2 text-[11px] text-faint">Data folder: <span className="truncate font-mono">{info?.dataDir}</span>{info && <button onClick={() => openPath(info.dataDir)} className="hover:text-ink"><FolderOpen size={12} /></button>}</div>
          </Section>

          <Section title="Folders">
            <DirField label="Output folder" hint="Highlights go to <output>/<Artist>/<date-time>/" value={s.outputDir} onChange={(v) => set("outputDir", v)} />
            <DirField label="Footage folder" hint="Local videos whose path mentions the artist are used automatically." value={s.footageDir} onChange={(v) => set("footageDir", v)} />
            <DirField label="Music library folder" value={s.musicDir} onChange={(v) => set("musicDir", v)} />
          </Section>

          <Section title="Generation defaults">
            <div className="grid grid-cols-3 gap-4">
              <Field label="Highlights"><input type="number" min={1} max={20} value={s.count} onChange={(e) => set("count", +e.target.value)} className={inputCls} /></Field>
              <Field label="Min seconds"><input type="number" min={5} max={60} value={s.minDuration} onChange={(e) => set("minDuration", +e.target.value)} className={inputCls} /></Field>
              <Field label="Max seconds"><input type="number" min={5} max={90} value={s.maxDuration} onChange={(e) => set("maxDuration", +e.target.value)} className={inputCls} /></Field>
              <Field label="Max output height">
                <select value={s.maxOutputHeight} onChange={(e) => set("maxOutputHeight", +e.target.value)} className={inputCls}>
                  <option value={1920}>1920 (1080×1920)</option><option value={1280}>1280 (720×1280)</option><option value={960}>960</option>
                </select>
              </Field>
              <Field label="Max sources per run"><input type="number" min={1} max={20} value={s.maxSources} onChange={(e) => set("maxSources", +e.target.value)} className={inputCls} /></Field>
            </div>
            <Field label="Orientation"><Segmented value={s.orientation} onChange={(v) => set("orientation", v)} options={[{ value: "vertical", label: "9:16" }, { value: "square", label: "1:1" }, { value: "horizontal", label: "16:9" }]} /></Field>
            <Field label="Visual style"><Segmented value={s.style} onChange={(v) => set("style", v)} options={[{ value: "auto", label: "Auto" }, { value: "energetic", label: "Energetic" }, { value: "cinematic", label: "Cinematic" }, { value: "dark", label: "Dark" }, { value: "closeups", label: "Close-ups" }]} /></Field>
            <Field label="Audio"><Segmented value={s.audioMode} onChange={(v) => set("audioMode", v)} options={[{ value: "original", label: "Original" }, { value: "mute", label: "Mute" }, { value: "mixRecommended", label: "Mix recommended track" }]} /></Field>
            <div className="grid grid-cols-2 gap-4">
              <Field label="Convert quality"><Segmented value={s.convertQuality} onChange={(v) => set("convertQuality", v)} options={[{ value: "high", label: "High" }, { value: "balanced", label: "Balanced" }, { value: "small", label: "Small" }]} /></Field>
              <Field label="Default MP3 bitrate"><Segmented value={String(s.mp3Bitrate)} onChange={(v) => set("mp3Bitrate", +v)} options={["128", "192", "256", "320"].map((v) => ({ value: v, label: v }))} /></Field>
            </div>
          </Section>

          <Section title="Footage discovery" desc="Only sources whose license allows reuse are ever downloaded. YouTube results are preview-only.">
            <Toggle on={s.useYoutube} onChange={(v) => set("useYoutube", v)} label="YouTube Data API" hint={keys.youtube ? "Key stored. Search costs 100 quota units per query (10,000/day free)." : "Needs a free API key (below). Preview + suggested timestamps only."} />
            {s.useYoutube && (
              <div className="ml-12 grid grid-cols-2 gap-4">
                <Field label="Max queries per run" hint={`≈ ${s.maxYoutubeQueries * 101} quota units`}><input type="number" min={1} max={20} value={s.maxYoutubeQueries} onChange={(e) => set("maxYoutubeQueries", +e.target.value)} className={inputCls} /></Field>
                <Field label="Region (trends)"><input value={s.youtubeRegion} maxLength={2} onChange={(e) => set("youtubeRegion", e.target.value.toUpperCase())} className={inputCls} /></Field>
              </div>
            )}
            <Toggle on={s.useCommons} onChange={(v) => set("useCommons", v)} label="Wikimedia Commons" hint="Freely licensed video. No key needed." />
            <Toggle on={s.useArchive} onChange={(v) => set("useArchive", v)} label="Internet Archive" hint="Only items with a declared CC/PD license and no third-party signals are processed. No key needed." />
          </Section>

          <Section title="API keys" desc="Stored in the operating system keychain (Windows Credential Manager / macOS Keychain / Secret Service). Never written to the database, config files or logs; the app only ever shows a masked value.">
            <KeyRow provider="youtube" label="YouTube Data API v3" hint="Free with daily quota. Used for search and metadata only." link="https://developers.google.com/youtube/v3/getting-started" />
            <KeyRow provider="anthropic" label="Anthropic (Claude) API" hint="Optional and paid per request. Only used if AI re-ranking is enabled below." link="https://docs.claude.com/en/api/getting-started" />
          </Section>

          <Section title="AI re-ranking (optional)" desc="TikTake works fully without AI. When enabled, a few frames of each top candidate are sent to Claude for a second opinion on visual appeal.">
            <div className="flex items-start gap-2 rounded-lg border border-warn/30 bg-warn/5 px-3 py-2 text-[11.5px] text-soft">
              <TriangleAlert size={14} className="mt-0.5 shrink-0 text-warn" />
              <span>Paid service. Each request sends 3 JPEG frames of 512 px (no video or audio) and is billed to your Anthropic account. The cap below limits requests per run.</span>
            </div>
            <Toggle on={s.aiEnabled} onChange={(v) => set("aiEnabled", v)} label="Allow AI re-ranking" hint={keys.anthropic ? "Must also be switched on per run in Generate." : "Add an Anthropic key first."} />
            <div className="grid grid-cols-2 gap-4">
              <Field label="Model"><input value={s.aiModel} onChange={(e) => set("aiModel", e.target.value)} className={`${inputCls} font-mono text-xs`} /></Field>
              <Field label="Max requests per run"><input type="number" min={1} max={50} value={s.aiMaxRequests} onChange={(e) => set("aiMaxRequests", +e.target.value)} className={inputCls} /></Field>
            </div>
          </Section>

          <Section title="Music library" desc="Recommendations come only from tracks in this library.">
            <MusicLibrary musicDir={s.musicDir} />
          </Section>

          <Section title="Music trends" desc="YouTube's most-popular Music chart for a region. This is YouTube data only — not TikTok, and not proof that a song is trending on TikTok.">
            <div><Button size="sm" disabled={!keys.youtube || trendBusy} icon={trendBusy ? <Loader2 size={13} className="animate-spin" /> : <RefreshCw size={13} />} onClick={async () => {
              setTrendBusy(true);
              try { setTrending(await api.youtubeTrending(s.youtubeRegion || "US")); } catch (e) { toast(String(e), "error"); } finally { setTrendBusy(false); }
            }}>Load YouTube music chart ({s.youtubeRegion || "US"})</Button></div>
            {!keys.youtube && <div className="text-[11px] text-muted">Requires a YouTube key.</div>}
            {trending && (
              <ol className="flex flex-col gap-1 text-[12px]">
                {trending.length === 0 && <li className="text-muted">YouTube returned no entries for this region.</li>}
                {trending.map((t, i) => (
                  <li key={t.url} className="flex gap-2"><span className="w-5 font-mono text-faint tabular">{i + 1}</span>
                    <button onClick={() => openUrl(t.url)} className="truncate text-left hover:text-accent">{t.title}</button><span className="shrink-0 text-faint">· {t.channel}</span></li>
                ))}
              </ol>
            )}
          </Section>
          <div className="py-8 text-center text-[10.5px] text-faint">TikTake {info?.version}</div>
        </div>
      </div>
    </div>
  );
}
