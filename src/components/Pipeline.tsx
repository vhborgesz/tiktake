import { Check, Circle, Loader2, MinusCircle, XCircle } from "lucide-react";
import { STAGES, type StageState } from "../lib/store";
import { Progress } from "./ui";
import { t } from "../lib/i18n";

export function StageList({ stages, running }: { stages: StageState[]; running: boolean }) {
  const doneCount = stages.filter((s) => s.status === "done" || s.status === "skipped").length;
  return (
    <div className="flex flex-col">
      <div className="mb-4 flex items-baseline justify-between">
        <span className="label">{t("Pipeline")}</span>
        <span className="font-mono text-[11px] text-muted tabular">{String(doneCount).padStart(2, "0")}/12</span>
      </div>
      <ol className="flex flex-col">
        {stages.map((s, i) => {
          const active = s.status === "running";
          return (
            <li key={i} className={`relative flex gap-3 pb-3.5 ${i < 11 ? "before:absolute before:left-[9px] before:top-6 before:h-[calc(100%-18px)] before:w-px before:bg-line" : ""}`}>
              <div className="relative z-10 mt-0.5 flex h-[19px] w-[19px] shrink-0 items-center justify-center rounded-full bg-panel">
                {s.status === "done" && <Check size={13} className="text-ink" strokeWidth={3} />}
                {s.status === "running" && <Loader2 size={15} className="animate-spin text-accent" />}
                {s.status === "failed" && <XCircle size={15} className="text-accent" />}
                {s.status === "skipped" && <MinusCircle size={14} className="text-faint" />}
                {s.status === "pending" && <Circle size={9} className={running ? "text-line-strong" : "text-faint"} fill="currentColor" />}
              </div>
              <div className="min-w-0 flex-1">
                <div className={`flex items-center justify-between gap-2 text-[13px] ${active ? "font-semibold text-ink" : s.status === "pending" ? "text-faint" : s.status === "skipped" ? "text-muted" : "text-soft"}`}>
                  <span className="truncate">{t(STAGES[i])}</span>
                  {active && s.progress !== null && <span className="font-mono text-[11px] text-accent tabular">{Math.round(s.progress * 100)}%</span>}
                </div>
                {(active || s.status === "failed" || (s.message && s.status !== "pending")) && (
                  <div className="mt-0.5 truncate text-[11px] text-muted" title={s.message}>{s.message}</div>
                )}
                {active && <Progress value={s.progress} className="mt-1.5" />}
              </div>
            </li>
          );
        })}
      </ol>
    </div>
  );
}
