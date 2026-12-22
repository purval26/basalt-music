import {
  useRef,
  useState,
  type ButtonHTMLAttributes,
  type MouseEvent,
  type ReactNode,
} from "react";

function useCardSheen() {
  const ref = useRef<HTMLDivElement>(null);
  const onMouseMove = (e: MouseEvent<HTMLDivElement>) => {
    const el = ref.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const x = ((e.clientX - rect.left) / Math.max(rect.width, 1)) * 100;
    const y = ((e.clientY - rect.top) / Math.max(rect.height, 1)) * 100;
    el.style.setProperty("--sheen-x", `${x.toFixed(1)}%`);
    el.style.setProperty("--sheen-y", `${y.toFixed(1)}%`);
  };
  return { ref, onMouseMove };
}

/**
 * Refracting Liquid Glass card container with pointer-tracked specular sheen.
 */
export function GlassCard({
  children,
  className = "",
}: {
  children: ReactNode;
  className?: string;
}) {
  const { ref, onMouseMove } = useCardSheen();
  return (
    <div
      ref={ref}
      onMouseMove={onMouseMove}
      className={`lg-card ${className}`.trim()}
    >
      <div className="lg-card-rim" aria-hidden="true" />
      <div className="lg-card-content">{children}</div>
    </div>
  );
}

/**
 * Interactive Liquid Glass button with spring swell and specular glint.
 */
export function GlassButton({
  children,
  variant = "default",
  className = "",
  ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "default" | "primary" | "ghost";
}) {
  return (
    <button
      {...props}
      className={`lg-btn lg-btn-${variant} ${className}`.trim()}
    >
      {children}
    </button>
  );
}

/**
 * Tactile Liquid Glass switch with spring-loaded clear-lens thumb.
 */
export function GlassSwitch({
  checked,
  onChange,
  label,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      className={`lg-switch${checked ? " on" : ""}`}
      onClick={() => onChange(!checked)}
    >
      <span className="lg-switch-track" aria-hidden="true" />
      <span className="lg-switch-thumb" aria-hidden="true" />
    </button>
  );
}

/**
 * Liquid Glass range slider with magnifying droplet thumb & live value fill.
 */
export function GlassSlider({
  value,
  min,
  max,
  step = 1,
  onChange,
  ariaLabel,
  formatValue,
}: {
  value: number;
  min: number;
  max: number;
  step?: number;
  onChange: (next: number) => void;
  ariaLabel: string;
  formatValue?: (v: number) => string;
}) {
  const [dragging, setDragging] = useState(false);
  const pct = Math.max(0, Math.min(100, ((value - min) / Math.max(max - min, 0.0001)) * 100));

  return (
    <div className={`lg-slider-wrap${dragging ? " dragging" : ""}`}>
      <div className="lg-slider-track">
        <div className="lg-slider-fill" style={{ width: `${pct}%` }} />
        <span className="lg-slider-droplet" style={{ left: `${pct}%` }} aria-hidden="true">
          {dragging && formatValue && (
            <span className="lg-slider-bubble">{formatValue(value)}</span>
          )}
        </span>
      </div>
      <input
        className="lg-slider-input"
        type="range"
        aria-label={ariaLabel}
        min={min}
        max={max}
        step={step}
        value={value}
        onPointerDown={() => setDragging(true)}
        onPointerUp={() => setDragging(false)}
        onPointerCancel={() => setDragging(false)}
        onBlur={() => setDragging(false)}
        onChange={(e) => onChange(Number(e.target.value))}
      />
    </div>
  );
}

/**
 * Sliding Liquid Glass segmented control with gliding lens pill.
 */
export function GlassSegmented<T extends string>({
  value,
  options,
  onChange,
  ariaLabel,
}: {
  value: T;
  options: Array<{ value: T; label: string }>;
  onChange: (next: T) => void;
  ariaLabel: string;
}) {
  const activeIdx = Math.max(
    0,
    options.findIndex((o) => o.value === value)
  );
  const widthPct = 100 / Math.max(options.length, 1);

  return (
    <div
      className="lg-segmented"
      role="radiogroup"
      aria-label={ariaLabel}
      style={{ gridTemplateColumns: `repeat(${options.length}, minmax(0, 1fr))` }}
    >
      <span
        className="lg-seg-lens"
        aria-hidden="true"
        style={{
          width: `calc(${widthPct}% - 4px)`,
          transform: `translateX(calc(${activeIdx * 100}% + ${activeIdx * 4}px))`,
        }}
      />
      {options.map((opt) => {
        const isActive = opt.value === value;
        return (
          <button
            key={opt.value}
            type="button"
            role="radio"
            aria-checked={isActive}
            className={`lg-seg-option${isActive ? " active" : ""}`}
            onClick={() => onChange(opt.value)}
          >
            {opt.label}
          </button>
        );
      })}
    </div>
  );
}

/**
 * Refracting Liquid Glass select capsule.
 */
export function GlassSelect<T extends string>({
  value,
  options,
  onChange,
  ariaLabel,
}: {
  value: T;
  options: Array<{ value: T; label: string }>;
  onChange: (next: T) => void;
  ariaLabel: string;
}) {
  return (
    <div className="lg-select-wrap">
      <select
        className="lg-select"
        aria-label={ariaLabel}
        value={value}
        onChange={(e) => onChange(e.target.value as T)}
      >
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
      <span className="lg-select-caret" aria-hidden="true">▾</span>
    </div>
  );
}

/**
 * Elevated Liquid Glass modal dialog with deep blur backdrop.
 */
export function GlassModal({
  title,
  onClose,
  children,
}: {
  title: string;
  onClose: () => void;
  children: ReactNode;
}) {
  return (
    <div className="lg-modal-backdrop" onClick={onClose}>
      <div className="lg-modal" role="dialog" aria-modal="true" aria-label={title} onClick={(e) => e.stopPropagation()}>
        <div className="lg-modal-rim" aria-hidden="true" />
        <div className="lg-modal-head">
          <h3>{title}</h3>
          <GlassButton variant="ghost" onClick={onClose} aria-label="Close dialog">
            Done
          </GlassButton>
        </div>
        <div className="lg-modal-body">{children}</div>
      </div>
    </div>
  );
}
