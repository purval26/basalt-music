import type { SVGProps } from "react";

type IconProps = SVGProps<SVGSVGElement> & { size?: number };

function Svg({ size = 18, children, ...props }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.85}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      {...props}
    >
      {children}
    </svg>
  );
}

export function IconHome(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="M3 10.5 12 3l9 7.5" />
      <path d="M5 9.5V20a1 1 0 0 0 1 1h4.5v-6h3v6H18a1 1 0 0 0 1-1V9.5" />
    </Svg>
  );
}

export function IconSearch(p: IconProps) {
  return (
    <Svg {...p}>
      <circle cx="11" cy="11" r="7" />
      <path d="m20 20-3.8-3.8" />
    </Svg>
  );
}

export function IconLibrary(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="M4 19V5a1 1 0 0 1 1-1h2a1 1 0 0 1 1 1v14" />
      <path d="M10 19V5a1 1 0 0 1 1-1h2a1 1 0 0 1 1 1v14" />
      <path d="m16.5 6.5 3.6 12.2" />
      <path d="M3 20h18" />
    </Svg>
  );
}

export function IconWaveform(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="M4 12v1" />
      <path d="M8 8v8" />
      <path d="M12 4v16" />
      <path d="M16 8v8" />
      <path d="M20 11v2" />
    </Svg>
  );
}

export function IconLayers(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="m12 3 9 4.5-9 4.5-9-4.5L12 3Z" />
      <path d="m3 12 9 4.5 9-4.5" />
      <path d="m3 16.5 9 4.5 9-4.5" />
    </Svg>
  );
}

export function IconPlay({ size = 18, ...p }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...p}>
      <path d="M7.5 4.8v14.4c0 .9 1 1.4 1.7.9l10.6-7.2a1.1 1.1 0 0 0 0-1.8L9.2 3.9c-.7-.5-1.7 0-1.7.9Z" />
    </svg>
  );
}

export function IconPause({ size = 18, ...p }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...p}>
      <rect x="6" y="4.5" width="4.2" height="15" rx="1.4" />
      <rect x="13.8" y="4.5" width="4.2" height="15" rx="1.4" />
    </svg>
  );
}

export function IconPrev({ size = 18, ...p }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...p}>
      <rect x="5" y="5" width="2.4" height="14" rx="1.2" />
      <path d="M18.6 5.6v12.8c0 .8-.9 1.3-1.6.8l-8.4-6.4a1 1 0 0 1 0-1.6l8.4-6.4c.7-.5 1.6 0 1.6.8Z" />
    </svg>
  );
}

export function IconNext({ size = 18, ...p }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...p}>
      <rect x="16.6" y="5" width="2.4" height="14" rx="1.2" />
      <path d="M5.4 5.6v12.8c0 .8.9 1.3 1.6.8l8.4-6.4a1 1 0 0 0 0-1.6L7 4.8c-.7-.5-1.6 0-1.6.8Z" />
    </svg>
  );
}

export function IconStop({ size = 16, ...p }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...p}>
      <rect x="6" y="6" width="12" height="12" rx="2.5" />
    </svg>
  );
}

export function IconShuffle(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="m18 4 3 3-3 3" />
      <path d="m18 14 3 3-3 3" />
      <path d="M3 7h3.5a5 5 0 0 1 4 2l3 6a5 5 0 0 0 4 2H21" />
      <path d="M3 17h3.5a5 5 0 0 0 2.5-.7" />
      <path d="M14.5 7.7A5 5 0 0 1 17 7h4" />
    </Svg>
  );
}

export function IconRepeat({ one = false, ...p }: IconProps & { one?: boolean }) {
  return (
    <Svg {...p}>
      <path d="m17 3 3 3-3 3" />
      <path d="M4 11V9a3 3 0 0 1 3-3h13" />
      <path d="m7 21-3-3 3-3" />
      <path d="M20 13v2a3 3 0 0 1-3 3H4" />
      {one && <path d="M12 9.5v5" strokeWidth={2.1} />}
    </Svg>
  );
}

export function IconVolume({ muted = false, ...p }: IconProps & { muted?: boolean }) {
  return (
    <Svg {...p}>
      <path d="M11 5 6.5 9H3.5a1 1 0 0 0-1 1v4a1 1 0 0 0 1 1h3l4.5 4V5Z" />
      {muted ? (
        <>
          <path d="m16 9.5 5 5" />
          <path d="m21 9.5-5 5" />
        </>
      ) : (
        <>
          <path d="M15.5 8.8a4.5 4.5 0 0 1 0 6.4" />
          <path d="M18.4 6a8.5 8.5 0 0 1 0 12" />
        </>
      )}
    </Svg>
  );
}

export function IconLyrics(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="M5 7h10" />
      <path d="M5 12h14" />
      <path d="M5 17h7" />
    </Svg>
  );
}

export function IconQueue(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="M4 7h11" />
      <path d="M4 12h11" />
      <path d="M4 17h7" />
      <path d="M18 14v6" />
      <path d="M15 17h6" />
    </Svg>
  );
}

export function IconSparkle(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="m12 3 1.7 5.3L19 10l-5.3 1.7L12 17l-1.7-5.3L5 10l5.3-1.7L12 3Z" />
    </Svg>
  );
}

export function IconMoon(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5Z" />
    </Svg>
  );
}

export function IconPlus(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="M12 5v14" />
      <path d="M5 12h14" />
    </Svg>
  );
}

export function IconClose(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="m6 6 12 12" />
      <path d="m18 6-12 12" />
    </Svg>
  );
}

export function IconChevronDown(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="m6 9 6 6 6-6" />
    </Svg>
  );
}

export function IconExpand(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="M14 4h6v6" />
      <path d="m20 4-6.5 6.5" />
      <path d="M10 20H4v-6" />
      <path d="m4 20 6.5-6.5" />
    </Svg>
  );
}

export function IconHeart({ filled = false, ...p }: IconProps & { filled?: boolean }) {
  return (
    <svg
      width={p.size ?? 16}
      height={p.size ?? 16}
      viewBox="0 0 24 24"
      fill={filled ? "currentColor" : "none"}
      stroke="currentColor"
      strokeWidth={1.85}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      {...p}
    >
      <path d="M12 20.3s-7.5-4.7-9.2-9.2A5.3 5.3 0 0 1 12 6.8a5.3 5.3 0 0 1 9.2 4.3c-1.7 4.5-9.2 9.2-9.2 9.2Z" />
    </svg>
  );
}

export function IconDownload(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="M12 4v11" />
      <path d="m7.5 10.5 4.5 4.5 4.5-4.5" />
      <path d="M4 19h16" />
    </Svg>
  );
}

export function IconMin(p: IconProps) {
  return (
    <Svg size={p.size ?? 14} {...p}>
      <path d="M5 12h14" />
    </Svg>
  );
}

export function IconMax(p: IconProps) {
  return (
    <Svg size={p.size ?? 13} {...p}>
      <rect x="5" y="5" width="14" height="14" rx="1.5" />
    </Svg>
  );
}

export function IconRestore(p: IconProps) {
  return (
    <Svg size={p.size ?? 13} {...p}>
      <rect x="4" y="8" width="12" height="12" rx="1.5" />
      <path d="M8 8V5.5A1.5 1.5 0 0 1 9.5 4H18.5A1.5 1.5 0 0 1 20 5.5v9A1.5 1.5 0 0 1 18.5 16H16" />
    </Svg>
  );
}

export function IconUser(p: IconProps) {
  return (
    <Svg {...p}>
      <circle cx="12" cy="8.5" r="3.8" />
      <path d="M5 19.8c0-3.3 3.1-5.6 7-5.6s7 2.3 7 5.6" />
    </Svg>
  );
}

/* Filled Material-style rounded icons matching reference-android BottomNavigationBar.kt */
export function IconHomeFilled({ size = 22, ...p }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...p}>
      <path d="M11.17 3.25a1.3 1.3 0 0 1 1.66 0l7.5 6.42c.42.36.67.89.67 1.45v8.28A1.6 1.6 0 0 1 19.4 21h-4.15a.9.9 0 0 1-.9-.9v-5.2a.85.85 0 0 0-.85-.85h-3a.85.85 0 0 0-.85.85v5.2a.9.9 0 0 1-.9.9H4.6A1.6 1.6 0 0 1 3 19.4v-8.28c0-.56.25-1.09.67-1.45l7.5-6.42Z" />
    </svg>
  );
}

export function IconSearchFilled({ size = 22, ...p }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={2.5} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" {...p}>
      <circle cx="11" cy="11" r="6.75" />
      <path d="m20 20-3.9-3.9" />
    </svg>
  );
}

export function IconLibraryFilled({ size = 22, ...p }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...p}>
      <path d="M4 7.5a1 1 0 0 0-2 0V19a3 3 0 0 0 3 3h11.5a1 1 0 1 0 0-2H5a1 1 0 0 1-1-1V7.5Z" />
      <path d="M8.5 2A2.5 2.5 0 0 0 6 4.5v11A2.5 2.5 0 0 0 8.5 18h11a2.5 2.5 0 0 0 2.5-2.5v-11A2.5 2.5 0 0 0 19.5 2h-11ZM10 7a1 1 0 0 1 1-1h6a1 1 0 1 1 0 2h-6a1 1 0 0 1-1-1Zm0 3.5a1 1 0 0 1 1-1h6a1 1 0 1 1 0 2h-6a1 1 0 0 1-1-1ZM11 13h3.5a1 1 0 1 1 0 2H11a1 1 0 1 1 0-2Z" />
    </svg>
  );
}

export function IconUserFilled({ size = 22, ...p }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...p}>
      <circle cx="12" cy="8" r="4.15" />
      <path d="M12 13.75c-4.35 0-7.75 2.2-7.75 4.85 0 .98.8 1.65 1.85 1.65h11.8c1.05 0 1.85-.67 1.85-1.65 0-2.65-3.4-4.85-7.75-4.85Z" />
    </svg>
  );
}

export function IconFastForward({ size = 22, ...p }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...p}>
      <path d="M3.5 6.8c0-.95 1.07-1.5 1.85-.96l6.75 4.7a1.15 1.15 0 0 1 0 1.9l-6.75 4.7a1.15 1.15 0 0 1-1.85-.95V6.8Z" />
      <path d="M12.5 6.8c0-.95 1.07-1.5 1.85-.96l6.75 4.7a1.15 1.15 0 0 1 0 1.9l-6.75 4.7a1.15 1.15 0 0 1-1.85-.95V6.8Z" />
    </svg>
  );
}

export function IconRewind({ size = 22, ...p }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...p}>
      <path d="M20.5 6.8c0-.95-1.07-1.5-1.85-.96l-6.75 4.7a1.15 1.15 0 0 0 0 1.9l6.75 4.7c.78.54 1.85-.01 1.85-.95V6.8Z" />
      <path d="M11.5 6.8c0-.95-1.07-1.5-1.85-.96l-6.75 4.7a1.15 1.15 0 0 0 0 1.9l6.75 4.7c.78.54 1.85-.01 1.85-.95V6.8Z" />
    </svg>
  );
}

export function IconMoreVert({ size = 20, ...p }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...p}>
      <circle cx="12" cy="5.5" r="1.8" />
      <circle cx="12" cy="12" r="1.8" />
      <circle cx="12" cy="18.5" r="1.8" />
    </svg>
  );
}

export function IconChevronRight(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="m9 6 6 6-6 6" />
    </Svg>
  );
}

export function IconArrowLeft(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="M19 12H5" />
      <path d="m11 18-6-6 6-6" />
    </Svg>
  );
}

export function IconLogOut(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4" />
      <path d="m16 17 5-5-5-5" />
      <path d="M21 12H9" />
    </Svg>
  );
}

export function IconSliders(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="M4 7h6" />
      <path d="M14 7h6" />
      <circle cx="12" cy="7" r="2" />
      <path d="M4 17h10" />
      <path d="M18 17h2" />
      <circle cx="16" cy="17" r="2" />
      <path d="M4 12h3" />
      <path d="M11 12h9" />
      <circle cx="9" cy="12" r="2" />
    </Svg>
  );
}

export function IconVolumeOff(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="M11 5 6.5 9H3.5a1 1 0 0 0-1 1v4a1 1 0 0 0 1 1h3l4.5 4V5Z" />
      <path d="m22 9-6 6" />
      <path d="m16 9 6 6" />
    </Svg>
  );
}

export function IconSpatial(p: IconProps) {
  return (
    <Svg {...p}>
      <rect x="3" y="6" width="18" height="12" rx="3" />
      <circle cx="12" cy="12" r="2.6" />
      <path d="M7.8 9.2a4.8 4.8 0 0 0 0 5.6" />
      <path d="M16.2 9.2a4.8 4.8 0 0 1 0 5.6" />
    </Svg>
  );
}

export function IconGauge(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="M5.6 17.4a8.5 8.5 0 1 1 12.8 0" />
      <path d="M12 13l4-3.5" />
      <circle cx="12" cy="13" r="1.4" fill="currentColor" stroke="none" />
    </Svg>
  );
}

export function IconUpload(p: IconProps) {
  return (
    <Svg {...p}>
      <path d="M12 16V5" />
      <path d="m7.5 9.5 4.5-4.5 4.5 4.5" />
      <path d="M4 19h16" />
    </Svg>
  );
}

export function IconSmartphone(p: IconProps) {
  return (
    <Svg {...p}>
      <rect x="6.5" y="2.5" width="11" height="19" rx="2.2" />
      <path d="M12 14V9" />
      <path d="m9.5 11.5 2.5 2.5 2.5-2.5" />
    </Svg>
  );
}

export function IconInfo(p: IconProps) {
  return (
    <Svg {...p}>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 11v5" />
      <circle cx="12" cy="7.5" r="0.8" fill="currentColor" stroke="none" />
    </Svg>
  );
}
