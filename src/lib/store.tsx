import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api, onPipeline, type AppInfo, type AppSettings, type Highlight, type KeyStatus, type RunSummary, type SourceCandidate, type StageStatus } from "./api";
import { resolveLang, setLang, t } from "./i18n";

export const STAGES = [
  "Searching for artist", "Discovering videos", "Validating sources", "Collecting authorized footage", "Analyzing footage",
  "Detecting highlights", "Selecting best moments", "Creating clips", "Matching music", "Calculating Viral Score",
  "Exporting results", "Completed",
];

export interface StageState { status: StageStatus; progress: number | null; message: string }
export interface RunState {
  runId: string | null;
  artist: string;
  running: boolean;
  stages: StageState[];
  logs: { level: string; message: string; at: number }[];
  sources: SourceCandidate[];
  highlights: Highlight[];
  summary: RunSummary | null;
}

const emptyRun = (): RunState => ({
  runId: null, artist: "", running: false,
  stages: STAGES.map(() => ({ status: "pending", progress: null, message: "" })),
  logs: [], sources: [], highlights: [], summary: null,
});

export type Page = "generate" | "results" | "convert" | "settings";

interface Toast { id: number; text: string; tone: "info" | "error" | "ok" }

interface Store {
  page: Page; setPage: (p: Page) => void;
  info: AppInfo | null; refreshInfo: () => Promise<void>;
  settings: AppSettings | null; saveSettings: (s: AppSettings) => Promise<void>;
  keys: KeyStatus; setKeys: (k: KeyStatus) => void;
  run: RunState; startRun: (runId: string, artist: string) => void; loadRun: (runId: string) => Promise<void>;
  resultsRunId: string | null; setResultsRunId: (id: string | null) => void;
  toasts: Toast[]; toast: (text: string, tone?: Toast["tone"]) => void;
}

const Ctx = createContext<Store | null>(null);

export function StoreProvider({ children }: { children: ReactNode }) {
  const [page, setPage] = useState<Page>("generate");
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [keys, setKeys] = useState<KeyStatus>({ youtube: null, anthropic: null });
  const [run, setRun] = useState<RunState>(emptyRun);
  const [resultsRunId, setResultsRunId] = useState<string | null>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const runIdRef = useRef<string | null>(null);

  const toast = useCallback((text: string, tone: Toast["tone"] = "info") => {
    const id = Date.now() + Math.random();
    setToasts((t) => [...t, { id, text, tone }]);
    setTimeout(() => setToasts((t) => t.filter((x) => x.id !== id)), tone === "error" ? 7000 : 4000);
  }, []);

  const refreshInfo = useCallback(async () => setInfo(await api.appInfo()), []);

  useEffect(() => {
    refreshInfo().catch(() => {});
    api.getSettings().then((s) => { setLang(resolveLang(s.language)); setSettings(s); }).catch(() => {});
    api.keyStatus().then(setKeys).catch(() => {});
  }, [refreshInfo]);

  useEffect(() => {
    const un = onPipeline((e) => {
      if (e.runId !== runIdRef.current) return;
      setRun((r) => {
        switch (e.type) {
          case "stage": {
            const stages = r.stages.slice();
            stages[e.index] = { status: e.status, progress: e.progress, message: e.message };
            return { ...r, stages };
          }
          case "log":
            return { ...r, logs: [...r.logs.slice(-300), { level: e.level, message: e.message, at: Date.now() }] };
          case "sources":
            return { ...r, sources: e.sources };
          case "highlight":
            return { ...r, highlights: [...r.highlights, e.highlight] };
          case "finished":
            return { ...r, running: false, summary: e.summary };
        }
      });
      if (e.type === "finished") {
        const s = e.summary;
        if (s.status === "completed" && s.highlights > 0) toast(t("{n} highlight(s) ready for {artist}", { n: s.highlights, artist: s.artist }), "ok");
        else if (s.status === "cancelled") toast(t("Generation cancelled"));
        else if (s.status === "failed") toast(s.errors[s.errors.length - 1] || t("Generation failed"), "error");
      }
    });
    return () => { un.then((f) => f()); };
  }, [toast]);

  const startRun = useCallback((runId: string, artist: string) => {
    runIdRef.current = runId;
    setRun({ ...emptyRun(), runId, artist, running: true });
  }, []);

  const loadRun = useCallback(async (runId: string) => {
    const r = await api.getRun(runId);
    runIdRef.current = runId;
    const done: StageState = { status: "done", progress: 1, message: "" };
    setRun({
      runId, artist: r.summary?.artist ?? "", running: false,
      stages: STAGES.map(() => done), logs: r.logs.map((l) => ({ level: l.level, message: l.message, at: Date.parse(l.ts) })),
      sources: r.sources, highlights: r.highlights, summary: r.summary,
    });
  }, []);

  const saveSettings = useCallback(async (s: AppSettings) => {
    const saved = await api.saveSettings(s);
    setLang(resolveLang(saved.language));
    setSettings(saved);
    await refreshInfo();
  }, [refreshInfo]);

  const value = useMemo<Store>(() => ({
    page, setPage, info, refreshInfo, settings, saveSettings, keys, setKeys, run, startRun, loadRun,
    resultsRunId, setResultsRunId, toasts, toast,
  }), [page, info, refreshInfo, settings, saveSettings, keys, run, startRun, loadRun, resultsRunId, toasts, toast]);

  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useStore() {
  const s = useContext(Ctx);
  if (!s) throw new Error("StoreProvider missing");
  return s;
}
