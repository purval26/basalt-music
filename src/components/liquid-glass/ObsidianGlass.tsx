import {
  createContext,
  useContext,
  type ComponentProps,
  type CSSProperties,
  type HTMLAttributes,
  type MouseEvent,
  type ReactNode,
} from "react";
import {
  Menu,
  MenuCheckboxItem,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuItemIndicator,
  MenuSeparator,
  MenuSub,
  MenuSubContent,
  MenuSubTrigger,
  MenuTrigger,
} from "@ui-sdk/react/menu";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
} from "@ui-sdk/react/dialog";
import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverDescription,
  PopoverTitle,
  PopoverTrigger,
} from "@ui-sdk/react/popover";
import { GlassBadge } from "./glass-badge";
import { GlassButton, type GlassButtonSize } from "./glass-button";
import { GlassCard } from "./glass-card";
import { GlassInput, type GlassInputProps } from "./glass-input";
import { GlassSearch, type GlassSearchProps } from "./glass-search";
import { GlassSelect, type GlassSelectOption } from "./glass-select";
import {
  GlassMenu,
  GlassMenuCheckboxItem,
  GlassMenuContent,
  GlassMenuGroup,
  GlassMenuItem,
  GlassMenuLabel,
  GlassMenuSeparator,
  GlassMenuSub,
  GlassMenuSubContent,
  GlassMenuSubTrigger,
  GlassMenuTrigger,
  type GlassMenuCheckboxItemProps,
  type GlassMenuContentProps,
  type GlassMenuItemProps,
  type GlassMenuProps,
  type GlassMenuSubTriggerProps,
  type GlassMenuTriggerProps,
} from "./glass-menu";
import {
  GlassDialog,
  GlassDialogClose,
  GlassDialogContent,
  GlassDialogDescription,
  GlassDialogFooter,
  GlassDialogTitle,
  GlassDialogTrigger,
  type GlassDialogCloseProps,
  type GlassDialogContentProps,
  type GlassDialogProps,
  type GlassDialogTriggerProps,
} from "./glass-dialog";
import {
  GlassPopover,
  GlassPopoverClose,
  GlassPopoverContent,
  GlassPopoverDescription,
  GlassPopoverTitle,
  GlassPopoverTrigger,
  type GlassPopoverCloseProps,
  type GlassPopoverContentProps,
  type GlassPopoverProps,
  type GlassPopoverTriggerProps,
} from "./glass-popover";
import { GlassTabs, type GlassTabOption } from "./glass-tabs";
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
  live,
  style,
  ...rest
}: {
  children: ReactNode;
  className?: string;
  tint?: number;
  blur?: number;
  live?: boolean;
  style?: CSSProperties;
} & Omit<HTMLAttributes<HTMLDivElement>, "children" | "className" | "style">) {
  const mode = useGlassMode();
  const hasRadius = /(^|\s)!?rounded-/.test(className);
  const hasWidth = /(^|\s)(!?w-|dock-capsule)/.test(className);
  const baseClasses = `${hasWidth ? "" : "w-full "}${hasRadius ? "" : "rounded-[22px] "}${className}`.trim();
  if (mode === "liquid_glass") {
    return (
      <GlassCard tint={tint} blur={blur} live={live} style={style} className={baseClasses} {...rest}>
        {children}
      </GlassCard>
    );
  }
  return (
    <div style={style} className={`ps-card ps-card-${mode} ${className}`.trim()} {...rest}>
      {children}
    </div>
  );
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
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  disabled?: boolean;
  title?: string;
  type?: "button" | "submit" | "reset";
  "aria-label"?: string;
}) {
  const mode = useGlassMode();
  const resolvedMaterial = active ? "tinted" : variant;
  const tintedDefault =
    resolvedMaterial === "tinted" && !/(^|\s)!?bg-/.test(className)
      ? "bg-white/15 border border-white/20 text-white"
      : "";
  if (mode === "liquid_glass") {
    return (
      <GlassButton
        type={type}
        size={size}
        material={resolvedMaterial}
        disabled={disabled}
        title={title}
        aria-label={ariaLabel}
        data-active={active ? "true" : undefined}
        onClick={onClick}
        className={`${tintedDefault} ${className}`.trim()}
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
  highlightClassName = "bg-[var(--obs-surface-3)] border border-[var(--border-glass-strong)]",
  className = "",
}: {
  value: T;
  options: readonly GlassTabOption<T>[];
  onValueChange: (value: T) => void;
  "aria-label": string;
  size?: "sm" | "md" | "lg";
  highlightClassName?: string;
  className?: string;
}) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return (
      <GlassTabs<T>
        aria-label={ariaLabel}
        size={size}
        value={value}
        options={options}
        onValueChange={onValueChange}
        highlightClassName={highlightClassName}
        className={className}
      />
    );
  }
  return (
    <div className={`ps-fallback-tabs ${className}`} role="radiogroup" aria-label={ariaLabel}>
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          className={value === o.value ? "active" : ""}
          onClick={() => onValueChange(o.value)}
        >
          {o.label}
        </button>
      ))}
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
    return <Switch checked={checked} onChange={onChange} label="" theme="dark" color="#aea69b" size="sm" />;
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
  showValue = true,
  onChange,
}: {
  value: number;
  min: number;
  max: number;
  step?: number;
  label: string;
  showValue?: boolean;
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
        showValue={showValue}
        theme="dark"
        color="#ffffff"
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

export function ObsidianGlassInput({
  className = "",
  size = "md",
  clearable = true,
  start,
  end,
  clearLabel,
  shake,
  material,
  tint,
  blur,
  optics,
  inputClassName,
  onValueChange,
  ...rest
}: GlassInputProps) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return (
      <GlassInput
        size={size}
        clearable={clearable}
        start={start}
        end={end}
        clearLabel={clearLabel}
        shake={shake}
        material={material}
        tint={tint}
        blur={blur}
        optics={optics}
        className={className}
        inputClassName={inputClassName}
        onValueChange={onValueChange}
        {...rest}
      />
    );
  }
  return (
    <input
      className={`obs-frosted-input obs-mode-${mode} ${className}`}
      onChange={(e) => {
        rest.onChange?.(e);
        onValueChange?.(e.target.value, e as unknown as never);
      }}
      value={rest.value}
      defaultValue={rest.defaultValue}
      placeholder={rest.placeholder}
      type={rest.type}
      disabled={rest.disabled}
      spellCheck={rest.spellCheck}
      id={rest.id}
      aria-label={rest["aria-label"]}
      onKeyDown={rest.onKeyDown}
    />
  );
}

export function ObsidianGlassSelect({
  value,
  options,
  onChange,
  label = "",
  ariaLabel,
  className = "!w-48",
}: {
  value: string;
  options: GlassSelectOption[];
  onChange: (next: string) => void;
  label?: ReactNode;
  ariaLabel?: string;
  className?: string;
}) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return (
      <GlassSelect
        label={label}
        value={value}
        options={options}
        onValueChange={(next) => {
          if (next) onChange(next);
        }}
        className={`!gap-0 ${className}`}
      />
    );
  }
  return (
    <select
      className="ps-fallback-select"
      aria-label={ariaLabel || (typeof label === "string" && label ? label : "Select")}
      value={value}
      onChange={(e) => onChange(e.target.value)}
    >
      {options.map((o) => (
        <option key={o.value} value={o.value} disabled={o.disabled}>
          {o.label}
        </option>
      ))}
    </select>
  );
}

export function ObsidianGlassSearch({
  value,
  onFallbackSubmit,
  className = "",
  clearOnAction = false,
  ...props
}: GlassSearchProps & {
  value?: string;
  onFallbackSubmit?: (query: string) => void;
}) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return <GlassSearch className={className} value={value} clearOnAction={clearOnAction} {...props} />;
  }
  return (
    <input
      className={`obs-frosted-input obs-mode-${mode} ${className}`}
      aria-label={props.label}
      placeholder={props.placeholder}
      value={value ?? ""}
      onChange={(e) => props.onQueryChange?.(e.target.value)}
      onKeyDown={(e) => {
        if (e.key === "Enter" && onFallbackSubmit) {
          onFallbackSubmit((value ?? "").trim());
        }
      }}
    />
  );
}

export function ObsidianGlassMenu(props: GlassMenuProps) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") return <GlassMenu {...props} />;
  return <Menu {...props} />;
}

export function ObsidianGlassMenuTrigger({ className = "", ...props }: GlassMenuTriggerProps) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") return <GlassMenuTrigger className={className} {...props} />;
  return <MenuTrigger className={`obs-frosted-menu-trigger obs-mode-${mode} ${className}`} {...props} />;
}

export function ObsidianGlassMenuContent({ className = "", children, ...props }: GlassMenuContentProps) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return (
      <GlassMenuContent className={className} {...props}>
        {children}
      </GlassMenuContent>
    );
  }
  return (
    <MenuContent className={`obs-frosted-menu-content obs-mode-${mode} ${className}`} {...props}>
      {children}
    </MenuContent>
  );
}

export function ObsidianGlassMenuGroup(props: ComponentProps<typeof GlassMenuGroup>) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") return <GlassMenuGroup {...props} />;
  return <MenuGroup {...props} />;
}

export function ObsidianGlassMenuLabel({ className = "", ...props }: ComponentProps<typeof GlassMenuLabel>) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") return <GlassMenuLabel className={className} {...props} />;
  return <MenuGroupLabel className={`obs-frosted-menu-label ${className}`} {...props} />;
}

export function ObsidianGlassMenuItem({ className = "", destructive, ...props }: GlassMenuItemProps & { destructive?: boolean }) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return <GlassMenuItem className={className} destructive={destructive} {...props} />;
  }
  return (
    <MenuItem
      className={`obs-frosted-menu-item${destructive ? " is-destructive" : ""} ${className}`}
      {...props}
    />
  );
}

export function ObsidianGlassMenuCheckboxItem({
  className = "",
  children,
  ...props
}: GlassMenuCheckboxItemProps) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return (
      <GlassMenuCheckboxItem className={className} {...props}>
        {children}
      </GlassMenuCheckboxItem>
    );
  }
  return (
    <MenuCheckboxItem className={`obs-frosted-menu-item ${className}`} {...props}>
      <span className="obs-frosted-menu-item-body">{children}</span>
      <MenuItemIndicator className="obs-frosted-menu-check">✓</MenuItemIndicator>
    </MenuCheckboxItem>
  );
}

export function ObsidianGlassMenuSeparator({ className = "", ...props }: ComponentProps<typeof GlassMenuSeparator>) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") return <GlassMenuSeparator className={className} {...props} />;
  return <MenuSeparator className={`obs-frosted-menu-sep ${className}`} {...props} />;
}

export function ObsidianGlassMenuSub(props: ComponentProps<typeof MenuSub>) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") return <GlassMenuSub {...props} />;
  return <MenuSub {...props} />;
}

export function ObsidianGlassMenuSubTrigger({ className = "", children, ...props }: GlassMenuSubTriggerProps) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return (
      <GlassMenuSubTrigger className={className} {...props}>
        {children}
      </GlassMenuSubTrigger>
    );
  }
  return (
    <MenuSubTrigger className={`obs-frosted-menu-item ${className}`} {...props}>
      <span className="obs-frosted-menu-item-body">{children}</span>
      <span className="obs-frosted-menu-chevron" aria-hidden="true">›</span>
    </MenuSubTrigger>
  );
}

export function ObsidianGlassMenuSubContent({ className = "", children, ...props }: GlassMenuContentProps) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return (
      <GlassMenuSubContent className={className} {...props}>
        {children}
      </GlassMenuSubContent>
    );
  }
  return (
    <MenuSubContent className={`obs-frosted-menu-content obs-mode-${mode} ${className}`} {...props}>
      {children}
    </MenuSubContent>
  );
}

export function ObsidianGlassPopover(props: GlassPopoverProps) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") return <GlassPopover {...props} />;
  const { from: _from, tempo: _tempo, ...rest } = props;
  return <Popover {...rest} />;
}

export function ObsidianGlassPopoverTrigger({ className = "", ...props }: GlassPopoverTriggerProps) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") return <GlassPopoverTrigger className={className} {...props} />;
  return <PopoverTrigger className={`obs-frosted-popover-trigger obs-mode-${mode} ${className}`} {...props} />;
}

export function ObsidianGlassPopoverContent({
  className = "",
  children,
  over,
  side = "bottom",
  align = "center",
  sideOffset = 8,
  ...props
}: GlassPopoverContentProps) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return (
      <GlassPopoverContent
        className={className}
        over={over}
        side={side}
        align={align}
        sideOffset={sideOffset}
        {...props}
      >
        {children}
      </GlassPopoverContent>
    );
  }
  return (
    <PopoverContent
      side={side}
      align={align}
      sideOffset={sideOffset}
      className={`obs-frosted-popover-content obs-mode-${mode} ${className}`}
      {...props}
    >
      {children}
    </PopoverContent>
  );
}

export function ObsidianGlassPopoverTitle({
  className = "",
  ...props
}: { className?: string } & Omit<ComponentProps<typeof PopoverTitle>, "className" | "render">) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") return <GlassPopoverTitle className={className} {...props} />;
  return <PopoverTitle className={`obs-frosted-popover-title ${className}`} {...props} />;
}

export function ObsidianGlassPopoverDescription({
  className = "",
  ...props
}: { className?: string } & Omit<ComponentProps<typeof PopoverDescription>, "className" | "render">) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") return <GlassPopoverDescription className={className} {...props} />;
  return <PopoverDescription className={`obs-frosted-popover-desc ${className}`} {...props} />;
}

export function ObsidianGlassPopoverClose({
  className = "",
  variant = "quiet",
  ...props
}: GlassPopoverCloseProps) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") return <GlassPopoverClose variant={variant} className={className} {...props} />;
  return <PopoverClose className={`obs-frosted-popover-close obs-mode-${mode} ${className}`} {...props} />;
}

export function ObsidianGlassDialog(props: GlassDialogProps) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") return <GlassDialog {...props} />;
  const { alert: _alert, children, ...rest } = props as GlassDialogProps & { alert?: boolean };
  return <Dialog {...(rest as ComponentProps<typeof Dialog>)}>{children}</Dialog>;
}

export function ObsidianGlassDialogTrigger({
  className = "",
  asChild = false,
  children,
  ...props
}: GlassDialogTriggerProps) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return (
      <GlassDialogTrigger asChild={asChild} className={className} {...props}>
        {children}
      </GlassDialogTrigger>
    );
  }
  if (asChild) {
    return <DialogTrigger render={children as never} {...props} />;
  }
  return (
    <DialogTrigger className={`obs-frosted-dialog-trigger obs-mode-${mode} ${className}`} {...props}>
      {children}
    </DialogTrigger>
  );
}

export function ObsidianGlassDialogContent({
  className = "",
  children,
  dim = 0.3,
  tint,
  blur,
  optics,
  inline = false,
  ...props
}: GlassDialogContentProps) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return (
      <GlassDialogContent
        className={className}
        dim={dim}
        tint={tint}
        blur={blur}
        optics={optics}
        inline={inline}
        {...props}
      >
        {children}
      </GlassDialogContent>
    );
  }
  return (
    <>
      {dim > 0 && (
        <DialogBackdrop className="obs-frosted-dialog-backdrop" />
      )}
      <DialogContent
        inline={inline}
        className={`obs-frosted-dialog-content obs-mode-${mode} ${className}`}
        {...props}
      >
        {children}
      </DialogContent>
    </>
  );
}

export function ObsidianGlassDialogTitle({
  className = "",
  ...props
}: { className?: string } & Omit<ComponentProps<typeof DialogTitle>, "className" | "render">) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") return <GlassDialogTitle className={className} {...props} />;
  return <DialogTitle className={`obs-frosted-dialog-title ${className}`} {...props} />;
}

export function ObsidianGlassDialogDescription({
  className = "",
  ...props
}: { className?: string } & Omit<ComponentProps<typeof DialogDescription>, "className" | "render">) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") return <GlassDialogDescription className={className} {...props} />;
  return <DialogDescription className={`obs-frosted-dialog-desc ${className}`} {...props} />;
}

export function ObsidianGlassDialogFooter({
  className = "",
  stack,
  children,
  ...props
}: ComponentProps<typeof GlassDialogFooter>) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") {
    return (
      <GlassDialogFooter stack={stack} className={className} {...props}>
        {children}
      </GlassDialogFooter>
    );
  }
  return (
    <div className={`obs-frosted-dialog-footer ${className}`} {...props}>
      {children}
    </div>
  );
}

export function ObsidianGlassDialogClose({
  className = "",
  variant = "quiet",
  ...props
}: GlassDialogCloseProps) {
  const mode = useGlassMode();
  if (mode === "liquid_glass") return <GlassDialogClose variant={variant} className={className} {...props} />;
  return <DialogClose className={`obs-frosted-dialog-close obs-mode-${mode} ${className}`} {...props} />;
}
