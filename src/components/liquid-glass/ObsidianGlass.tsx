import {
  createContext,
  useCallback,
  useContext,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { GlassBadge } from "./glass-badge";
import { GlassButton, type GlassButtonSize } from "./glass-button";
import { GlassCard } from "./glass-card";
import type { GlassTabOption } from "./glass-tabs";
import { RangeSlider } from "./controls/RangeSlider";
import { Switch } from "./controls/Switch";
import type { GlassMode } from "./LiquidGlassSurface";

const GlassModeContext = createContext<GlassMode>("liquid_glass");

export function GlassModeProvider({
  mode,
  children,
}: {
  mode: GlassMode;
  children: ReactNode;
}) {
  return (
    <GlassModeContext.Provider value={mode}>
      {children}
    </GlassModeContext.Provider>
  );
}

export function useGlassMode(): GlassMode {
  return useContext(GlassModeContext);
}

export function ObsidianGlassCard({
  children,
  className = "",
  tint,
  blur,
  style,
}: {
  children: ReactNode;
  className?: string;
  tint?: number;
  blur?: number;
  style?: CSSProperties;
}) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return (
      <GlassCard tint={tint} blur={blur} style={style} className={`w-full rounded-[22px] ${className}`}>
        {children}
      </GlassCard>
    );
  }
  return <div style={style} className={`ps-card ps-card-${mode} ${className}`}>{children}</div>;
}

export function ObsidianGlassButton({
  children,
  className = "",
  size = "sm",
  variant = "clear",
  active = false,
  onClick,
  disabled,
  title,
  type = "button",
  "aria-label": ariaLabel,
}: {
  children: ReactNode;
  className?: string;
  size?: GlassButtonSize;
  variant?: "clear" | "tinted";
  active?: boolean;
  onClick?: () => void;
  disabled?: boolean;
  title?: string;
  type?: "button" | "submit" | "reset";
  "aria-label"?: string;
}) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return (
      <GlassButton
        type={type}
        size={size}
        material={active ? "tinted" : variant}
        disabled={disabled}
        title={title}
        aria-label={ariaLabel}
        data-active={active ? "true" : undefined}
        onClick={onClick}
        className={className}
      >
        {children}
      </GlassButton>
    );
  }
  return (
    <button
      type={type}
      disabled={disabled}
      title={title}
      aria-label={ariaLabel}
      onClick={onClick}
      className={`ps-fallback-btn ${className}`}
    >
      {children}
    </button>
  );
}

export function ObsidianGlassTabs<T extends string>({
  value,
  options,
  onValueChange,
  "aria-label": ariaLabel,
  size = "sm",
  className = "",
}: {
  value: T;
  options: readonly GlassTabOption<T>[];
  onValueChange: (value: T) => void;
  "aria-label": string;
  size?: "sm" | "md" | "lg";
  className?: string;
}) {
  const trackRef = useRef<HTMLDivElement | null>(null);
  const btnRefs = useRef<Map<T, HTMLButtonElement>>(new Map());
  const [pill, setPill] = useState<{ left: number; width: number; ready: boolean; animate: boolean }>({
    left: 0,
    width: 0,
    ready: false,
    animate: false,
  });

  const measure = useCallback(
    (animate: boolean) => {
      const btn = btnRefs.current.get(value);
      if (!btn) return;
      setPill((prev) => {
        const nextLeft = btn.offsetLeft;
        const nextWidth = btn.offsetWidth;
        if (prev.ready && prev.left === nextLeft && prev.width === nextWidth) {
          return prev;
        }
        return {
          left: nextLeft,
          width: nextWidth,
          ready: nextWidth > 0,
          animate: prev.ready && animate,
        };
      });
    },
    [value]
  );

  useLayoutEffect(() => {
    measure(true);
  }, [measure, options]);

  useLayoutEffect(() => {
    const track = trackRef.current;
    if (!track || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => measure(false));
    ro.observe(track);
    return () => ro.disconnect();
  }, [measure]);

  return (
    <div
      ref={trackRef}
      role="tablist"
      aria-label={ariaLabel}
      className={`obs-tabs obs-tabs--${size} ${className}`}
    >
      <span
        aria-hidden="true"
        className={`obs-tabs-pill${pill.animate ? " is-animated" : ""}`}
        style={{
          width: pill.width,
          transform: `translate3d(${pill.left}px, 0, 0)`,
          opacity: pill.ready ? 1 : 0,
        }}
      />
      {options.map((o) => {
        const selected = o.value === value;
        return (
          <button
            key={o.value}
            ref={(el) => {
              if (el) btnRefs.current.set(o.value, el);
              else btnRefs.current.delete(o.value);
            }}
            type="button"
            role="tab"
            aria-selected={selected}
            aria-label={o["aria-label"]}
            className={`obs-tabs-btn${selected ? " is-active" : ""}`}
            onClick={() => onValueChange(o.value)}
          >
            {o.icon && <span className="obs-tabs-icon">{o.icon}</span>}
            {o.label !== undefined && o.label !== null && o.label !== "" && (
              <span className="obs-tabs-label">{o.label}</span>
            )}
          </button>
        );
      })}
    </div>
  );
}

export function ObsidianGlassBadge({
  children,
  className = "",
}: {
  children: string;
  className?: string;
}) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return <GlassBadge className={className}>{children}</GlassBadge>;
  }
  return <span className={`ps-badge active ${className}`}>{children}</span>;
}

export function ObsidianGlassSwitch({
  checked,
  onChange,
  label,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
}) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return <Switch checked={checked} onChange={onChange} label="" theme="dark" size="sm" />;
  }
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      className={`ps-fallback-switch${checked ? " on" : ""}`}
      onClick={() => onChange(!checked)}
    >
      <span />
    </button>
  );
}

export function ObsidianGlassSlider({
  value,
  min,
  max,
  step = 1,
  label,
  onChange,
}: {
  value: number;
  min: number;
  max: number;
  step?: number;
  label: string;
  onChange: (next: number) => void;
}) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return (
      <RangeSlider
        value={value}
        min={min}
        max={max}
        step={step}
        label={label}
        theme="dark"
        size="sm"
        onChange={onChange}
      />
    );
  }
  return (
    <input
      type="range"
      className="obsidian-range"
      aria-label={label}
      min={min}
      max={max}
      step={step}
      value={value}
      onChange={(e) => onChange(Number(e.target.value))}
    />
  );
}
