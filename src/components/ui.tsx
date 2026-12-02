import { type ButtonHTMLAttributes, type ReactNode, useEffect } from "react";
import { X } from "lucide-react";

type BtnProps = ButtonHTMLAttributes<HTMLButtonElement> & { variant?: "primary" | "ghost" | "outline" | "danger"; size?: "sm" | "md" | "lg"; icon?: ReactNode };

export function Button({ variant = "outline", size = "md", icon, className = "", children, ...rest }: BtnProps) {
  const base = "inline-flex items-center justify-center gap-2 rounded-lg font-semibold transition-all duration-150 disabled:opacity-40 disabled:pointer-events-none select-none whitespace-nowrap";
  const sizes = { sm: "h-8 px-3 text-xs", md: "h-10 px-4 text-sm", lg: "h-14 px-8 text-base tracking-[0.18em]" }[size];
  const variants = {
    primary: "bg-accent text-white hover:bg-[#ff4452] active:bg-accent-deep shadow-[0_0_0_1px_rgba(255,45,61,.4),0_10px_30px_-10px_rgba(255,45,61,.6)]",
    ghost: "text-soft hover:text-ink hover:bg-raised",
    outline: "border border-line-strong text-soft hover:text-ink hover:border-faint bg-panel",
    danger: "border border-accent/40 text-accent hover:bg-accent/10",
  }[variant];
  return (
    <button className={`${base} ${sizes} ${variants} ${className}`} {...rest}>
      {icon}
      {children}
    </button>
  );
}

export function Panel({ className = "", children }: { className?: string; children: ReactNode }) {
  return <div className={`rounded-2xl border border-line bg-panel ${className}`}>{children}</div>;
}

export function Badge({ tone = "neutral", children, title }: { tone?: "neutral" | "accent" | "ok" | "warn" | "muted"; children: ReactNode; title?: string }) {
  const t = {
    neutral: "border-line-strong text-soft",
    accent: "border-accent/50 text-accent bg-accent/10",
    ok: "border-ok/40 text-ok bg-ok/10",
    warn: "border-warn/40 text-warn bg-warn/10",
    muted: "border-line text-muted",
  }[tone];
  return <span title={title} className={`inline-flex items-center gap-1 rounded-md border px-1.5 py-0.5 text-[10.5px] font-semibold uppercase tracking-wider ${t}`}>{children}</span>;
}

export function Progress({ value, indeterminate, className = "" }: { value: number | null; indeterminate?: boolean; className?: string }) {
  return (
    <div className={`h-1 w-full overflow-hidden rounded-full bg-line ${className}`}>
      {indeterminate || value === null ? (
        <div className="h-full w-full animate-shimmer bg-[linear-gradient(90deg,transparent,rgba(255,45,61,.8),transparent)] bg-[length:50%_100%] bg-no-repeat" />
      ) : (
        <div className="h-full rounded-full bg-accent transition-[width] duration-300" style={{ width: `${Math.max(0, Math.min(1, value)) * 100}%` }} />
      )}
    </div>
  );
}

export function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="flex flex-col gap-1.5">
      <span className="label">{label}</span>
      {children}
      {hint && <span className="text-[11px] text-faint">{hint}</span>}
    </label>
  );
}

export const inputCls = "h-10 rounded-lg border border-line-strong bg-base px-3 text-sm text-ink placeholder:text-faint focus:border-faint outline-none";

export function Segmented<T extends string>({ value, options, onChange }: { value: T; options: { value: T; label: string }[]; onChange: (v: T) => void }) {
  return (
    <div className="inline-flex rounded-lg border border-line-strong bg-base p-0.5">
      {options.map((o) => (
        <button key={o.value} type="button" onClick={() => onChange(o.value)}
          className={`h-8 rounded-md px-3 text-xs font-semibold transition ${value === o.value ? "bg-raised text-ink shadow-[inset_0_0_0_1px_var(--color-line-strong)]" : "text-muted hover:text-soft"}`}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function Modal({ open, onClose, title, children, wide }: { open: boolean; onClose: () => void; title: ReactNode; children: ReactNode; wide?: boolean }) {
  useEffect(() => {
    if (!open) return;
    const h = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, [open, onClose]);
  if (!open) return null;
  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/70 p-6 backdrop-blur-sm animate-fade-in" onMouseDown={onClose}>
      <div className={`max-h-full w-full overflow-hidden rounded-2xl border border-line-strong bg-base shadow-2xl animate-rise ${wide ? "max-w-6xl" : "max-w-xl"}`} onMouseDown={(e) => e.stopPropagation()}>
        <div className="flex items-center justify-between border-b border-line px-5 py-3.5">
          <div className="text-sm font-semibold">{title}</div>
          <button onClick={onClose} className="rounded-md p-1 text-muted hover:bg-raised hover:text-ink" aria-label="Close"><X size={16} /></button>
        </div>
        <div className="max-h-[calc(100vh-10rem)] overflow-auto">{children}</div>
      </div>
    </div>
  );
}

export function Empty({ icon, title, children }: { icon: ReactNode; title: string; children?: ReactNode }) {
  return (
    <div className="flex flex-col items-center justify-center gap-3 rounded-2xl border border-dashed border-line px-6 py-16 text-center">
      <div className="text-faint">{icon}</div>
      <div className="text-sm font-semibold text-soft">{title}</div>
      {children && <div className="max-w-md text-xs leading-relaxed text-muted">{children}</div>}
    </div>
  );
}

export function ScoreRing({ score, size = 56 }: { score: number; size?: number }) {
  const r = size / 2 - 4, c = 2 * Math.PI * r, v = Math.max(0, Math.min(100, score)) / 100;
  return (
    <div className="relative" style={{ width: size, height: size }} title="Viral Score — internal estimate, not a prediction">
      <svg width={size} height={size} className="-rotate-90">
        <circle cx={size / 2} cy={size / 2} r={r} stroke="var(--color-line-strong)" strokeWidth="3" fill="none" />
        <circle cx={size / 2} cy={size / 2} r={r} stroke={score >= 80 ? "var(--color-accent)" : "var(--color-ink)"} strokeWidth="3" fill="none" strokeLinecap="round" strokeDasharray={`${c * v} ${c}`} />
      </svg>
      <div className="absolute inset-0 flex items-center justify-center font-display text-[15px] font-bold tabular">{score}</div>
    </div>
  );
}
