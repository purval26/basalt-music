import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ObsidianGlassButton,
  ObsidianGlassCard,
  ObsidianGlassDialog as GlassDialog,
  ObsidianGlassDialogClose as GlassDialogClose,
  ObsidianGlassDialogContent as GlassDialogContent,
  ObsidianGlassDialogDescription as GlassDialogDescription,
  ObsidianGlassDialogFooter as GlassDialogFooter,
  ObsidianGlassDialogTitle as GlassDialogTitle,
  ObsidianGlassInput,
  ObsidianGlassSlider,
  ObsidianGlassSwitch,
} from "@/components/liquid-glass/ObsidianGlass";

export type SurroundMode = "off" | "traditional" | "front" | "wide";
export type DbfbMode = "off" | "normal" | "high";
export type HdrMode = "pure" | "restoration";
export type AudioOutputMode = "shared" | "wasapiExclusive";

export interface JadooDspSettings {
  surroundMode: SurroundMode;
  loudnessContourEnabled: boolean;
  currentPhon: number;
  referencePhon: number;
  loudnessAmount: number;
  driverExtension: number;
  sbcEnabled: boolean;
  mbcEnabled: boolean;
  analogBassEnabled: boolean;
  pultecFreqIndex: number;
  pultecBoost: number;
  pultecCut: number;
  tubeDrive: number;
  tubeWarmth: number;
  tubeDrift: number;
  dbfbMode: DbfbMode;
  hdrMode: HdrMode;
}

type DspDeviceType = "general" | "iem" | "onEar" | "overEar" | "compactSpeaker" | "homeSpeaker";

interface SavedEqPreset {
  name: string;
  gains: number[];
  preGainDb: number;
  postGainDb: number;
}

interface DspSessionStateDto {
  masterEnabled: boolean;
  preGain: number;
  postGain: number;
  deviceType: DspDeviceType;
  deviceQualityTier: number;
  selectedPresetName: string;
  bandGains: number[];
}

interface DspBackup {
  formatVersion: number;
  sessionState: DspSessionStateDto;
  eqPresets: SavedEqPreset[];
}

type AudioRouteKind = "speaker" | "wired" | "usb" | "bluetooth" | "hdmi" | "other";
type PcmEncoding = "pcm16Bit" | "pcm24BitPacked" | "pcm32Bit" | "pcmFloat";

interface AudioOutputPolicyStatus {
  activeEndpointName: string;
  routeKind: AudioRouteKind;
  outputMode: AudioOutputMode;
  allowFloatOutput: boolean;
  recommendedEncoding: PcmEncoding;
  outputExact: boolean;
  outputExactDetail: string;
  hardwareBitPerfect: boolean;
  hardwareBitPerfectDetail: string;
  dolbyAtmosDecoderAvailable: boolean;
  bluetoothCodecHint: string | null;
  dspFormat: string;
}

interface NerdStatsSnapshot {
  sourceName: string | null;
  codec: string | null;
  bitrateKbps: number | null;
  sampleRateHz: number | null;
  channels: number | null;
  bitDepth: number | null;
  qualityBadge: string;
}

interface AudioOutputDeviceInfo {
  name: string;
  isDefault: boolean;
  minSampleRate: number;
  maxSampleRate: number;
  channels: number;
  supportsExclusive: boolean;
  routeKind: AudioRouteKind;
}

interface SpatialSoundCapabilities {
  windowsSpatialAvailable: boolean;
  dolbyAtmosAvailable: boolean;
  dtsHeadphoneXAvailable: boolean;
  windowsSonicAvailable: boolean;
  activeEndpointName: string;
  maxDynamicObjects: number;
}

const EQ_BAND_LABELS = [
  "25",
  "40",
  "63",
  "100",
  "160",
  "250",
  "400",
  "630",
  "1k",
  "1.6k",
  "2.5k",
  "4k",
  "6.3k",
  "10k",
  "16k",
] as const;

const FLAT_BANDS = Array<number>(15).fill(0);

// Exact 8 built-in presets from reference Android JadooDspManager.kt
const BUILT_IN_PRESETS: SavedEqPreset[] = [
  { name: "Flat", gains: [...FLAT_BANDS], preGainDb: 0, postGainDb: 0 },
  {
    name: "Bass Boost",
    gains: [5.5, 5.0, 4.0, 3.0, 1.5, 0.5, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    preGainDb: 0,
    postGainDb: 0,
  },
  {
    name: "Treble Boost",
    gains: [0, 0, 0, 0, 0, 0, 0, 0.5, 1.0, 2.0, 3.0, 4.0, 4.5, 5.0, 5.5],
    preGainDb: 0,
    postGainDb: 0,
  },
  {
    name: "Rock",
    gains: [4.5, 3.5, 2.5, 1.0, -0.5, -1.0, 0.5, 1.5, 2.5, 3.0, 3.5, 4.0, 4.0, 4.5, 5.0],
    preGainDb: 0,
    postGainDb: 0,
  },
  {
    name: "Electronic",
    gains: [5.0, 4.5, 3.5, 1.5, 0, -1.0, 0.5, 1.0, 1.5, 2.5, 3.5, 4.0, 4.5, 5.0, 5.0],
    preGainDb: 0,
    postGainDb: 0,
  },
  {
    name: "Vocal",
    gains: [-1.5, -1.0, -0.5, 0, 1.0, 2.0, 2.5, 3.0, 2.5, 1.5, 1.0, 0, -0.5, -1.0, -1.5],
    preGainDb: 0,
    postGainDb: 0,
  },
  {
    name: "Classical",
    gains: [3.0, 2.5, 2.0, 1.5, 1.0, 0.5, 0, 0, 0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0],
    preGainDb: 0,
    postGainDb: 0,
  },
  {
    name: "Pop",
    gains: [1.5, 2.0, 3.0, 3.5, 2.0, 0.5, 0, 0.5, 1.0, 2.0, 3.0, 3.5, 3.0, 2.5, 2.0],
    preGainDb: 0,
    postGainDb: 0,
  },
];

const DEVICE_TYPE_OPTIONS: Array<{ value: DspDeviceType; label: string }> = [
  { value: "general", label: "General" },
  { value: "iem", label: "In-Ear (IEM)" },
  { value: "onEar", label: "On-Ear" },
  { value: "overEar", label: "Over-Ear" },
  { value: "compactSpeaker", label: "Compact Speaker" },
  { value: "homeSpeaker", label: "Home Speaker" },
];

const SURROUND_TAGLINES: Record<SurroundMode, string> = {
  off: "Pure stereo pass-through",
  traditional: "Natural studio crossfeed & room presence",
  front: "Forward vocal stage and focused center image",
  wide: "Expanded panoramic stereo soundstage",
};

const ROUTE_LABELS: Record<AudioRouteKind, string> = {
  speaker: "Built-in Speaker",
  wired: "Wired Headphones",
  usb: "USB DAC",
  bluetooth: "Bluetooth",
  hdmi: "HDMI / Display",
  other: "Audio Output",
};

const ENCODING_LABELS: Record<PcmEncoding, string> = {
  pcm16Bit: "PCM16",
  pcm24BitPacked: "PCM24",
  pcm32Bit: "PCM32",
  pcmFloat: "Float32",
};

const DEFAULT_JADOO: JadooDspSettings = {
  surroundMode: "off",
  loudnessContourEnabled: false,
  currentPhon: 65,
  referencePhon: 80,
  loudnessAmount: 0.7,
  driverExtension: 0.85,
  sbcEnabled: false,
  mbcEnabled: false,
  analogBassEnabled: false,
  pultecFreqIndex: 2,
  pultecBoost: 0,
  pultecCut: 0,
  tubeDrive: 0.4,
  tubeWarmth: 0.7,
  tubeDrift: 0.2,
  dbfbMode: "off",
  hdrMode: "pure",
};

const PULTEC_LABELS = ["20 Hz", "30 Hz", "60 Hz", "100 Hz"] as const;

function sanitize15(gains?: number[] | null): number[] {
  const out = [...FLAT_BANDS];
  if (!Array.isArray(gains)) return out;
  for (let i = 0; i < 15; i += 1) {
    const v = gains[i];
    if (typeof v === "number" && Number.isFinite(v)) {
      out[i] = Math.max(-12, Math.min(12, Math.round(v * 2) / 2));
    }
  }
  return out;
}

export function AudioDspPanel({
  onSpatialModeChange,
}: {
  onSpatialModeChange?: (enabled: boolean) => void;
}) {
  const [masterEnabled, setMasterEnabled] = useState(false);
  const [bandGains, setBandGains] = useState<number[]>(() => [...FLAT_BANDS]);
  const [selectedPresetName, setSelectedPresetName] = useState<string>("Flat");
  const [preGainDb, setPreGainDb] = useState<number>(0);
  const [postGainDb, setPostGainDb] = useState<number>(0);
  const [normGain, setNormGain] = useState<number>(1.0);
  const [deviceType, setDeviceType] = useState<DspDeviceType>("general");
  const [deviceQualityTier, setDeviceQualityTier] = useState<number>(0.5);
  const [settings, setSettings] = useState<JadooDspSettings>(DEFAULT_JADOO);

  const [outputMode, setOutputMode] = useState<AudioOutputMode>("shared");
  const [devices, setDevices] = useState<AudioOutputDeviceInfo[]>([]);
  const [spatialCaps, setSpatialCaps] = useState<SpatialSoundCapabilities | null>(null);
  const [opusSupported, setOpusSupported] = useState<boolean | null>(null);
  const [policy, setPolicy] = useState<AudioOutputPolicyStatus | null>(null);
  const [customPresets, setCustomPresets] = useState<SavedEqPreset[]>([]);
  const [nerdStats, setNerdStats] = useState<NerdStatsSnapshot | null>(null);

  const [showAdvanced, setShowAdvanced] = useState(false);
  const [saveDialogOpen, setSaveDialogOpen] = useState(false);
  const [importDialogOpen, setImportDialogOpen] = useState(false);
  const [resetDialogOpen, setResetDialogOpen] = useState(false);
  const [presetNameDraft, setPresetNameDraft] = useState("");
  const [backupJsonDraft, setBackupJsonDraft] = useState("");
  const [statusToast, setStatusToast] = useState<string | null>(null);
  const [modeError, setModeError] = useState<string | null>(null);

  const saveTimerRef = useRef<number | null>(null);
  const hydratedRef = useRef(false);

  const notify = (msg: string) => {
    setStatusToast(msg);
    window.setTimeout(() => setStatusToast((prev) => (prev === msg ? null : prev)), 3000);
  };

  const persistSession = (
    override: Partial<{
      masterEnabled: boolean;
      bandGains: number[];
      selectedPresetName: string;
      preGainDb: number;
      postGainDb: number;
      normGain: number;
      deviceType: DspDeviceType;
      deviceQualityTier: number;
      jadoo: JadooDspSettings;
    }>,
    immediate = false,
  ) => {
    const payload = {
      masterEnabled: override.masterEnabled ?? masterEnabled,
      bandGains: override.bandGains ?? bandGains,
      selectedPresetName: override.selectedPresetName ?? selectedPresetName,
      preGain: override.preGainDb ?? preGainDb,
      postGain: override.postGainDb ?? postGainDb,
      deviceType: override.deviceType ?? deviceType,
      deviceQualityTier: override.deviceQualityTier ?? deviceQualityTier,
      jadoo: override.jadoo ?? settings,
      normGain: override.normGain ?? normGain,
    };

    const run = () => {
      void invoke<DspBackup>("save_dsp_session_state", { payload })
        .then((res) => {
          setCustomPresets(res.eqPresets ?? []);
        })
        .catch(() => {});
    };

    if (saveTimerRef.current !== null) {
      window.clearTimeout(saveTimerRef.current);
      saveTimerRef.current = null;
    }
    if (immediate) {
      run();
    } else {
      saveTimerRef.current = window.setTimeout(run, 120);
    }
  };

  useEffect(() => {
    void Promise.all([
      invoke<JadooDspSettings>("get_jadoo_dsp_settings").catch(() => null),
      invoke<DspBackup>("get_dsp_profiles").catch(() => null),
    ]).then(([jadoo, backup]) => {
      if (jadoo) {
        setSettings(jadoo);
        onSpatialModeChange?.(jadoo.surroundMode !== "off");
      }
      if (backup) {
        setMasterEnabled(Boolean(backup.sessionState.masterEnabled));
        setBandGains(sanitize15(backup.sessionState.bandGains));
        setSelectedPresetName(backup.sessionState.selectedPresetName || "Flat");
        setPreGainDb(backup.sessionState.preGain ?? 0);
        setPostGainDb(backup.sessionState.postGain ?? 0);
        setDeviceType(backup.sessionState.deviceType ?? "general");
        setDeviceQualityTier(backup.sessionState.deviceQualityTier ?? 0.5);
        setCustomPresets(backup.eqPresets ?? []);
      }
      hydratedRef.current = true;
    });

    void invoke<AudioOutputMode>("get_audio_output_mode").then(setOutputMode).catch(() => {});
    void invoke<AudioOutputDeviceInfo[]>("get_audio_output_devices").then(setDevices).catch(() => {});
    void invoke<SpatialSoundCapabilities>("get_spatial_sound_capabilities").then(setSpatialCaps).catch(() => {});
    void invoke<boolean>("is_opus_supported").then(setOpusSupported).catch(() => {});
    void invoke<AudioOutputPolicyStatus>("get_audio_output_policy_status").then(setPolicy).catch(() => {});

    const pollNerd = () => {
      void invoke<NerdStatsSnapshot>("get_nerd_stats").then(setNerdStats).catch(() => {});
    };
    pollNerd();
    const id = window.setInterval(pollNerd, 2200);
    return () => {
      window.clearInterval(id);
      if (saveTimerRef.current !== null) window.clearTimeout(saveTimerRef.current);
    };
  }, []);

  const bitPerfectActive = outputMode === "wasapiExclusive";
  const controlsInteractive = masterEnabled && !bitPerfectActive;

  const updateJadoo = (patch: Partial<JadooDspSettings>, immediate = true) => {
    const next = { ...settings, ...patch };
    setSettings(next);
    if ("surroundMode" in patch) {
      onSpatialModeChange?.(next.surroundMode !== "off");
    }
    persistSession({ jadoo: next }, immediate);
  };

  const handleToggleMaster = (checked: boolean) => {
    setMasterEnabled(checked);
    persistSession({ masterEnabled: checked }, true);
  };

  const handleBandChange = (index: number, gainDb: number) => {
    const snapped = Math.max(-12, Math.min(12, Math.round(gainDb * 2) / 2));
    const next = bandGains.map((v, i) => (i === index ? snapped : v));
    setBandGains(next);
    setSelectedPresetName("Custom");
    persistSession({ bandGains: next, selectedPresetName: "Custom" }, false);
  };

  const handleSelectPreset = (preset: SavedEqPreset) => {
    const nextGains = sanitize15(preset.gains);
    setBandGains(nextGains);
    setSelectedPresetName(preset.name);
    setPreGainDb(preset.preGainDb ?? 0);
    setPostGainDb(preset.postGainDb ?? 0);
    persistSession(
      {
        bandGains: nextGains,
        selectedPresetName: preset.name,
        preGainDb: preset.preGainDb ?? 0,
        postGainDb: preset.postGainDb ?? 0,
      },
      true,
    );
    notify(`Applied preset "${preset.name}"`);
  };

  const handleResetBands = () => {
    const flat = [...FLAT_BANDS];
    setBandGains(flat);
    setSelectedPresetName("Flat");
    persistSession({ bandGains: flat, selectedPresetName: "Flat" }, true);
    notify("15-band EQ reset to Flat");
  };

  const switchOutputMode = async (mode: AudioOutputMode) => {
    setModeError(null);
    try {
      const active = await invoke<AudioOutputMode>("set_audio_output_mode", { mode });
      setOutputMode(active);
      void invoke<AudioOutputPolicyStatus>("get_audio_output_policy_status").then(setPolicy).catch(() => {});
      notify(active === "wasapiExclusive" ? "Switched to WASAPI Exclusive" : "Switched to Shared output");
    } catch (error) {
      setModeError(String(error));
      void invoke<AudioOutputMode>("get_audio_output_mode").then(setOutputMode).catch(() => {});
    }
  };

  const handleSavePreset = async () => {
    const name = presetNameDraft.trim();
    if (!name) return;
    try {
      const res = await invoke<DspBackup>("save_eq_preset", { name, gains: bandGains });
      setCustomPresets(res.eqPresets ?? []);
      setSelectedPresetName(name);
      setPresetNameDraft("");
      setSaveDialogOpen(false);
      notify(`Saved preset "${name}"`);
    } catch (e) {
      notify(String(e));
    }
  };

  const handleDeletePreset = async (name: string) => {
    try {
      const res = await invoke<DspBackup>("delete_eq_preset", { name });
      setCustomPresets(res.eqPresets ?? []);
      if (selectedPresetName.toLowerCase() === name.toLowerCase()) {
        setSelectedPresetName("Custom");
      }
      notify(`Deleted preset "${name}"`);
    } catch (e) {
      notify(String(e));
    }
  };

  const handleExportBackup = async () => {
    try {
      const json = await invoke<string>("export_dsp_backup_json");
      setBackupJsonDraft(json);
      await navigator.clipboard?.writeText(json).catch(() => {});
      notify("Exported DSP backup JSON (copied to clipboard)");
    } catch (e) {
      notify(String(e));
    }
  };

  const handleImportBackup = async () => {
    if (!backupJsonDraft.trim()) return;
    try {
      const res = await invoke<DspBackup>("import_dsp_backup_json", { raw: backupJsonDraft });
      setMasterEnabled(Boolean(res.sessionState.masterEnabled));
      setBandGains(sanitize15(res.sessionState.bandGains));
      setSelectedPresetName(res.sessionState.selectedPresetName || "Custom");
      setPreGainDb(res.sessionState.preGain ?? 0);
      setPostGainDb(res.sessionState.postGain ?? 0);
      setDeviceType(res.sessionState.deviceType ?? "general");
      setDeviceQualityTier(res.sessionState.deviceQualityTier ?? 0.5);
      setCustomPresets(res.eqPresets ?? []);
      const liveJadoo = await invoke<JadooDspSettings>("get_jadoo_dsp_settings").catch(() => null);
      if (liveJadoo) {
        setSettings(liveJadoo);
        onSpatialModeChange?.(liveJadoo.surroundMode !== "off");
      }
      setImportDialogOpen(false);
      notify(`Imported DSP backup (${res.eqPresets.length} presets)`);
    } catch (e) {
      notify(String(e));
    }
  };

  const handleResetAll = () => {
    const flat = [...FLAT_BANDS];
    setMasterEnabled(false);
    setBandGains(flat);
    setSelectedPresetName("Flat");
    setPreGainDb(0);
    setPostGainDb(0);
    setNormGain(1.0);
    setDeviceType("general");
    setDeviceQualityTier(0.5);
    setSettings(DEFAULT_JADOO);
    onSpatialModeChange?.(false);
    persistSession(
      {
        masterEnabled: false,
        bandGains: flat,
        selectedPresetName: "Flat",
        preGainDb: 0,
        postGainDb: 0,
        normGain: 1.0,
        deviceType: "general",
        deviceQualityTier: 0.5,
        jadoo: DEFAULT_JADOO,
      },
      true,
    );
    setResetDialogOpen(false);
    notify("All equalizer & DSP settings reset");
  };

  const defaultDevice = devices.find((d) => d.isDefault) ?? devices[0] ?? null;
  const activeEndpointName = policy?.activeEndpointName || defaultDevice?.name || "Windows Default Audio";

  const masterStatusText = bitPerfectActive
    ? "Bit-Perfect active · Equalizer bypassed"
    : !masterEnabled
      ? `Disabled · Pass-through audio (${activeEndpointName})`
      : `Active · ${activeEndpointName}`;

  const masterStatusTone = bitPerfectActive ? "warn" : masterEnabled ? "ok" : "muted";

  return (
    <div className="eq-stack" aria-label="Equalizer and JadOO DSP">
      {statusToast && <div className="eq-toast">{statusToast}</div>}

      {/* 1. MASTER EQUALIZER TOGGLE CARD (mirrors EqMasterToggleCard) */}
      <ObsidianGlassCard className="p-5">
        <div className="eq-card-header">
          <div className="eq-card-copy">
            <h2 className="eq-card-title">Equalizer</h2>
            <p className={`eq-status-line eq-status-${masterStatusTone}`}>{masterStatusText}</p>
          </div>
          <ObsidianGlassSwitch
            checked={masterEnabled}
            label="Master Equalizer"
            onChange={handleToggleMaster}
          />
        </div>

        {bitPerfectActive && (
          <button
            type="button"
            className="eq-bitperfect-banner"
            onClick={() => void switchOutputMode("shared")}
          >
            Disable Bit-Perfect Mode (WASAPI Exclusive) to use Equalizer
          </button>
        )}
      </ObsidianGlassCard>

      {/* 2. PRESET CHIPS ROW (mirrors EqPresetChipsRow) */}
      <div className={`eq-interactive-group${controlsInteractive ? "" : " is-dimmed"}`}>
        <div className="eq-preset-row" role="list" aria-label="Equalizer presets">
          {BUILT_IN_PRESETS.map((preset) => {
            const active = selectedPresetName === preset.name;
            return (
              <ObsidianGlassButton
                key={preset.name}
                size="sm"
                variant={active ? "tinted" : "clear"}
                active={active}
                disabled={!controlsInteractive}
                onClick={() => handleSelectPreset(preset)}
              >
                {preset.name}
              </ObsidianGlassButton>
            );
          })}
          {customPresets.map((preset) => {
            const active = selectedPresetName === preset.name;
            return (
              <div
                key={preset.name}
                className={`eq-preset-chip eq-preset-custom${active ? " is-selected" : ""}`}
              >
                <button
                  type="button"
                  disabled={!controlsInteractive}
                  className="eq-preset-label-btn"
                  onClick={() => handleSelectPreset(preset)}
                >
                  {preset.name}
                </button>
                <button
                  type="button"
                  disabled={!controlsInteractive}
                  className="eq-preset-del-btn"
                  aria-label={`Delete ${preset.name}`}
                  onClick={() => void handleDeletePreset(preset.name)}
                >
                  ×
                </button>
              </div>
            );
          })}
          <ObsidianGlassButton
            size="sm"
            disabled={!controlsInteractive}
            onClick={() => setSaveDialogOpen(true)}
          >
            + Save
          </ObsidianGlassButton>
        </div>

        {/* 3. 15-BAND GRAPHIC EQ CARD (mirrors EqBandSlidersCard) */}
        <ObsidianGlassCard className="p-5">
          <div className="eq-card-header">
            <div className="eq-card-copy">
              <h3 className="eq-card-subtitle-title">Frequency Bands (15-Band)</h3>
              <p className="eq-card-sub">Drag or click any bar · double-click to snap to 0 dB</p>
            </div>
            <ObsidianGlassButton size="sm" disabled={!controlsInteractive} onClick={handleResetBands}>
              Reset
            </ObsidianGlassButton>
          </div>

          <div className="eq-bands-grid">
            {EQ_BAND_LABELS.map((label, idx) => {
              const gain = bandGains[idx] ?? 0;
              const fillPct = Math.max(0, Math.min(100, ((gain + 12) / 24) * 100));
              const handlePointer = (e: React.PointerEvent<HTMLDivElement>) => {
                if (!controlsInteractive) return;
                const rect = e.currentTarget.getBoundingClientRect();
                const frac = 1 - Math.max(0, Math.min(1, (e.clientY - rect.top) / Math.max(1, rect.height)));
                const snapped = Math.round((-12 + frac * 24) * 2) / 2;
                handleBandChange(idx, snapped);
              };
              return (
                <div key={label} className="eq-band-col">
                  <span className={`eq-band-val${gain !== 0 ? " is-nonzero" : ""}`}>
                    {gain > 0 ? `+${gain.toFixed(1)}` : gain.toFixed(1)}
                  </span>
                  <div
                    className="eq-band-track"
                    role="slider"
                    tabIndex={controlsInteractive ? 0 : -1}
                    aria-label={`${label} Hz`}
                    aria-valuemin={-12}
                    aria-valuemax={12}
                    aria-valuenow={gain}
                    onDoubleClick={() => controlsInteractive && handleBandChange(idx, 0)}
                    onPointerDown={(e) => {
                      if (!controlsInteractive) return;
                      e.currentTarget.setPointerCapture(e.pointerId);
                      handlePointer(e);
                    }}
                    onPointerMove={(e) => {
                      if (e.buttons !== 1) return;
                      handlePointer(e);
                    }}
                    onKeyDown={(e) => {
                      if (!controlsInteractive) return;
                      if (e.key === "ArrowUp") {
                        e.preventDefault();
                        handleBandChange(idx, gain + 0.5);
                      } else if (e.key === "ArrowDown") {
                        e.preventDefault();
                        handleBandChange(idx, gain - 0.5);
                      } else if (e.key === "0" || e.key === "Backspace") {
                        e.preventDefault();
                        handleBandChange(idx, 0);
                      }
                    }}
                  >
                    <div className="eq-band-zero-line" />
                    <div className="eq-band-fill" style={{ height: `${fillPct}%` }} />
                  </div>
                  <span className="eq-band-label">{label}</span>
                </div>
              );
            })}
          </div>
        </ObsidianGlassCard>

        {/* 4. CORE JADOO DSP CARDS (DBFB, HDR, Surround+, Analog Bass & Tube, Gain Headroom) */}
        <div className="eq-two-col">
          <ObsidianGlassCard className="p-5">
            <h3 className="eq-card-subtitle-title">Dynamic Bass (DBFB)</h3>
            <p className="eq-card-sub">Frequency-dependent bass reinforcement</p>
            <div className="eq-pill-row">
              {(
                [
                  { value: "off", label: "Off" },
                  { value: "normal", label: "Normal (+3.5 dB)" },
                  { value: "high", label: "High (+6.5 dB)" },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.value}
                  type="button"
                  disabled={!controlsInteractive}
                  className={`eq-mode-pill${settings.dbfbMode === opt.value ? " is-active" : ""}`}
                  onClick={() => updateJadoo({ dbfbMode: opt.value })}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </ObsidianGlassCard>

          <ObsidianGlassCard className="p-5">
            <div className="eq-card-header">
              <div className="eq-card-copy">
                <h3 className="eq-card-subtitle-title">HDR Dynamics & 4-Band MBC</h3>
                <p className="eq-card-sub">Multi-band dynamic range expansion & clarity</p>
              </div>
              <ObsidianGlassSwitch
                checked={settings.mbcEnabled}
                label="HDR Dynamics"
                onChange={(checked) => updateJadoo({ mbcEnabled: checked })}
              />
            </div>
            <div className="eq-pill-row">
              {(
                [
                  { value: "pure", label: "Pure" },
                  { value: "restoration", label: "Restoration" },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.value}
                  type="button"
                  disabled={!controlsInteractive}
                  className={`eq-mode-pill${settings.hdrMode === opt.value ? " is-active" : ""}`}
                  onClick={() => updateJadoo({ hdrMode: opt.value })}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </ObsidianGlassCard>
        </div>

        <ObsidianGlassCard className="p-5">
          <h3 className="eq-card-subtitle-title">Surround+</h3>
          <p className="eq-card-sub">{SURROUND_TAGLINES[settings.surroundMode]}</p>
          <div className="eq-pill-row">
            {(
              [
                { value: "off", label: "Off" },
                { value: "traditional", label: "Traditional" },
                { value: "front", label: "Front" },
                { value: "wide", label: "Wide" },
              ] as const
            ).map((opt) => (
              <button
                key={opt.value}
                type="button"
                disabled={!controlsInteractive}
                className={`eq-mode-pill${settings.surroundMode === opt.value ? " is-active" : ""}`}
                onClick={() => updateJadoo({ surroundMode: opt.value })}
              >
                {opt.label}
              </button>
            ))}
          </div>
        </ObsidianGlassCard>

        <ObsidianGlassCard className="p-5">
          <div className="eq-card-header">
            <div className="eq-card-copy">
              <h3 className="eq-card-subtitle-title">Analog Bass & Tube Warmth</h3>
              <p className="eq-card-sub">Pultec low-end shelving + soft-knee analog tube saturation</p>
            </div>
            <ObsidianGlassSwitch
              checked={settings.analogBassEnabled}
              label="Analog Bass & Tube Warmth"
              onChange={(checked) => updateJadoo({ analogBassEnabled: checked })}
            />
          </div>

          {settings.analogBassEnabled && (
            <div className="eq-sub-section">
              <div className="eq-field-label">Pultec Low Frequency</div>
              <div className="eq-pill-row">
                {PULTEC_LABELS.map((label, idx) => (
                  <button
                    key={label}
                    type="button"
                    disabled={!controlsInteractive}
                    className={`eq-mode-pill${settings.pultecFreqIndex === idx ? " is-active" : ""}`}
                    onClick={() => updateJadoo({ pultecFreqIndex: idx })}
                  >
                    {label}
                  </button>
                ))}
              </div>
              <div className="jadoo-sliders">
                <ObsidianGlassSlider
                  label={`Boost ${(settings.pultecBoost * 8).toFixed(1)} dB`}
                  min={0}
                  max={1}
                  step={0.05}
                  value={settings.pultecBoost}
                  onChange={(v) => updateJadoo({ pultecBoost: v }, false)}
                />
                <ObsidianGlassSlider
                  label={`Cut ${(settings.pultecCut * 4).toFixed(1)} dB`}
                  min={0}
                  max={1}
                  step={0.05}
                  value={settings.pultecCut}
                  onChange={(v) => updateJadoo({ pultecCut: v }, false)}
                />
                <ObsidianGlassSlider
                  label={`Tube Drive ${Math.round(settings.tubeDrive * 100)}%`}
                  min={0}
                  max={1}
                  step={0.05}
                  value={settings.tubeDrive}
                  onChange={(v) => updateJadoo({ tubeDrive: v }, false)}
                />
                <ObsidianGlassSlider
                  label={`Warmth ${Math.round(settings.tubeWarmth * 100)}%`}
                  min={0}
                  max={1}
                  step={0.05}
                  value={settings.tubeWarmth}
                  onChange={(v) => updateJadoo({ tubeWarmth: v }, false)}
                />
                <ObsidianGlassSlider
                  label={`Analog Drift ${Math.round(settings.tubeDrift * 100)}%`}
                  min={0}
                  max={1}
                  step={0.05}
                  value={settings.tubeDrift}
                  onChange={(v) => updateJadoo({ tubeDrift: v }, false)}
                />
              </div>
            </div>
          )}
        </ObsidianGlassCard>

        <ObsidianGlassCard className="p-5">
          <h3 className="eq-card-subtitle-title">Gain & Headroom</h3>
          <p className="eq-card-sub">Pre-EQ headroom trim, post-EQ makeup, and normalization gain</p>
          <div className="jadoo-sliders" style={{ marginTop: 12 }}>
            <ObsidianGlassSlider
              label={`Pre-Gain ${preGainDb > 0 ? "+" : ""}${preGainDb.toFixed(1)} dB`}
              min={-12}
              max={12}
              step={0.5}
              value={preGainDb}
              onChange={(v) => {
                setPreGainDb(v);
                persistSession({ preGainDb: v }, false);
              }}
            />
            <ObsidianGlassSlider
              label={`Post-Gain ${postGainDb > 0 ? "+" : ""}${postGainDb.toFixed(1)} dB`}
              min={-12}
              max={12}
              step={0.5}
              value={postGainDb}
              onChange={(v) => {
                setPostGainDb(v);
                persistSession({ postGainDb: v }, false);
              }}
            />
            <ObsidianGlassSlider
              label={`Norm Gain ${normGain.toFixed(2)}×`}
              min={0.25}
              max={3.0}
              step={0.05}
              value={normGain}
              onChange={(v) => {
                setNormGain(v);
                persistSession({ normGain: v }, false);
              }}
            />
          </div>
        </ObsidianGlassCard>

        {/* 5. COLLAPSIBLE ADVANCED SETTINGS (mirrors EqAdvancedSettingsButton) */}
        <button
          type="button"
          className="eq-advanced-toggle"
          onClick={() => setShowAdvanced((v) => !v)}
        >
          <span>Advanced Settings (Windows Output, Device Profile & ISO 226 Loudness)</span>
          <span>{showAdvanced ? "▲" : "▼"}</span>
        </button>

        {showAdvanced && (
          <div className="eq-stack">
            <ObsidianGlassCard className="p-5">
              <h3 className="eq-card-subtitle-title">Windows Output & Device Profile</h3>
              <p className="eq-card-sub">
                Tailor tonal compensation to your headphones or speakers and inspect WASAPI routing
              </p>

              <div className="jadoo-status-row" style={{ marginTop: 12 }}>
                <span className="status-chip">
                  {outputMode === "wasapiExclusive" ? "WASAPI Exclusive" : "WASAPI Shared"}
                </span>
                {policy && (
                  <span className="status-chip" title={policy.hardwareBitPerfectDetail}>
                    {ROUTE_LABELS[policy.routeKind]} · {ENCODING_LABELS[policy.recommendedEncoding]}
                  </span>
                )}
                {policy && (
                  <span className={policy.hardwareBitPerfect ? "status-chip active" : "status-chip"}>
                    {policy.hardwareBitPerfect
                      ? "Bit-Perfect"
                      : policy.outputExact
                        ? "Rate Exact"
                        : "Shared Mixer"}
                  </span>
                )}
                <span className={opusSupported ? "status-chip active" : "status-chip"}>
                  Opus: {opusSupported === null ? "…" : opusSupported ? "Ready" : "AAC only"}
                </span>
                {spatialCaps?.dolbyAtmosAvailable && (
                  <span className="status-chip active">Dolby Atmos</span>
                )}
                {!spatialCaps?.dolbyAtmosAvailable && spatialCaps?.dtsHeadphoneXAvailable && (
                  <span className="status-chip active">DTS Headphone:X</span>
                )}
                {nerdStats?.codec && (
                  <span className="status-chip">
                    {nerdStats.codec.toUpperCase()}
                    {nerdStats.sampleRateHz ? ` · ${(nerdStats.sampleRateHz / 1000).toFixed(1)} kHz` : ""}
                    {nerdStats.bitDepth ? ` · ${nerdStats.bitDepth}-bit` : ""}
                  </span>
                )}
              </div>

              <div className="eq-field-label" style={{ marginTop: 14 }}>
                Windows Output Mode
              </div>
              <div className="eq-pill-row">
                <button
                  type="button"
                  className={`eq-mode-pill${outputMode === "shared" ? " is-active" : ""}`}
                  onClick={() => void switchOutputMode("shared")}
                >
                  Shared (CPAL Mixer)
                </button>
                <button
                  type="button"
                  className={`eq-mode-pill${outputMode === "wasapiExclusive" ? " is-active" : ""}`}
                  onClick={() => void switchOutputMode("wasapiExclusive")}
                >
                  WASAPI Exclusive (Bit-Perfect)
                </button>
              </div>
              {modeError && <p className="error-message">{modeError}</p>}

              <div className="eq-field-label" style={{ marginTop: 14 }}>
                Output Device Profile
              </div>
              <div className="eq-pill-row">
                {DEVICE_TYPE_OPTIONS.map((opt) => (
                  <button
                    key={opt.value}
                    type="button"
                    disabled={!controlsInteractive}
                    className={`eq-mode-pill${deviceType === opt.value ? " is-active" : ""}`}
                    onClick={() => {
                      setDeviceType(opt.value);
                      persistSession({ deviceType: opt.value }, true);
                      notify(`Device profile: ${opt.label}`);
                    }}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>

              <div className="jadoo-sliders" style={{ marginTop: 12 }}>
                <ObsidianGlassSlider
                  label={`Driver Quality ${Math.round(deviceQualityTier * 100)}%`}
                  min={0}
                  max={1}
                  step={0.05}
                  value={deviceQualityTier}
                  onChange={(v) => {
                    setDeviceQualityTier(v);
                    persistSession({ deviceQualityTier: v }, false);
                  }}
                />
              </div>

              <div className="eq-card-header" style={{ marginTop: 12 }}>
                <div className="eq-card-copy">
                  <strong style={{ fontSize: 14 }}>Bluetooth SBC Conditioning</strong>
                  <p className="eq-card-sub">Crest control & high-frequency pre-emphasis for SBC headphones</p>
                </div>
                <ObsidianGlassSwitch
                  checked={settings.sbcEnabled}
                  label="SBC Conditioning"
                  onChange={(checked) => updateJadoo({ sbcEnabled: checked })}
                />
              </div>
            </ObsidianGlassCard>

            <ObsidianGlassCard className="p-5">
              <div className="eq-card-header">
                <div className="eq-card-copy">
                  <h3 className="eq-card-subtitle-title">ISO 226 Loudness Contour</h3>
                  <p className="eq-card-sub">
                    Equal-loudness Fletcher-Munson compensation for low-volume listening
                  </p>
                </div>
                <ObsidianGlassSwitch
                  checked={settings.loudnessContourEnabled}
                  label="ISO 226 Loudness Contour"
                  onChange={(checked) => updateJadoo({ loudnessContourEnabled: checked })}
                />
              </div>
              {settings.loudnessContourEnabled && (
                <div className="jadoo-sliders" style={{ marginTop: 12 }}>
                  <ObsidianGlassSlider
                    label={`Current ${Math.round(settings.currentPhon)} phon`}
                    min={20}
                    max={90}
                    step={1}
                    value={settings.currentPhon}
                    onChange={(v) => updateJadoo({ currentPhon: v }, false)}
                  />
                  <ObsidianGlassSlider
                    label={`Reference ${Math.round(settings.referencePhon)} phon`}
                    min={20}
                    max={90}
                    step={1}
                    value={settings.referencePhon}
                    onChange={(v) => updateJadoo({ referencePhon: v }, false)}
                  />
                  <ObsidianGlassSlider
                    label={`Contour Amount ${Math.round(settings.loudnessAmount * 100)}%`}
                    min={0}
                    max={1}
                    step={0.05}
                    value={settings.loudnessAmount}
                    onChange={(v) => updateJadoo({ loudnessAmount: v }, false)}
                  />
                  <ObsidianGlassSlider
                    label={`Driver Extension ${Math.round(settings.driverExtension * 100)}%`}
                    min={0}
                    max={1}
                    step={0.05}
                    value={settings.driverExtension}
                    onChange={(v) => updateJadoo({ driverExtension: v }, false)}
                  />
                </div>
              )}
            </ObsidianGlassCard>
          </div>
        )}
      </div>

      {/* 6. BACKUP & RESTORE CARD (always interactive, mirrors EqBackupRestoreCard) */}
      <ObsidianGlassCard className="p-5">
        <div className="eq-card-header">
          <div className="eq-card-copy">
            <h3 className="eq-card-subtitle-title">Backup & Restore DSP</h3>
            <p className="eq-card-sub">Compatible with Basalt Music &amp; Android JadOO DSP JSON backups</p>
          </div>
          <div className="flex items-center gap-2">
            <ObsidianGlassButton size="sm" onClick={() => void handleExportBackup()}>
              Export (Copy)
            </ObsidianGlassButton>
            <ObsidianGlassButton size="sm" onClick={() => setImportDialogOpen(true)}>
              Import JSON
            </ObsidianGlassButton>
          </div>
        </div>
      </ObsidianGlassCard>

      {/* 7. RESET ALL BUTTON & FOOTER (mirrors EqualizerScreen.kt bottom) */}
      <button type="button" className="eq-reset-all-btn" onClick={() => setResetDialogOpen(true)}>
        Reset All Equalizer Settings
      </button>
      <div className="eq-footer-credit">Powered by JadOO DSP</div>

      {/* SAVE PRESET DIALOG */}
      <GlassDialog open={saveDialogOpen} onOpenChange={setSaveDialogOpen}>
        <GlassDialogContent className="max-w-sm">
          <GlassDialogTitle>Save Custom Preset</GlassDialogTitle>
          <GlassDialogDescription>
            Save your current 15-band EQ curve so you can switch back anytime.
          </GlassDialogDescription>
          <div className="mt-3">
            <ObsidianGlassInput
              value={presetNameDraft}
              onValueChange={setPresetNameDraft}
              placeholder="Preset name (e.g. Warm Studio)"
              onKeyDown={(e) => {
                if (e.key === "Enter") void handleSavePreset();
              }}
            />
          </div>
          <GlassDialogFooter>
            <GlassDialogClose>Cancel</GlassDialogClose>
            <ObsidianGlassButton
              size="sm"
              disabled={!presetNameDraft.trim()}
              onClick={() => void handleSavePreset()}
            >
              Save Preset
            </ObsidianGlassButton>
          </GlassDialogFooter>
        </GlassDialogContent>
      </GlassDialog>

      {/* IMPORT BACKUP DIALOG */}
      <GlassDialog open={importDialogOpen} onOpenChange={setImportDialogOpen}>
        <GlassDialogContent className="max-w-md">
          <GlassDialogTitle>Import DSP Backup JSON</GlassDialogTitle>
          <GlassDialogDescription>
            Paste a JadOO DSP backup JSON exported from Basalt Music or Android.
          </GlassDialogDescription>
          <textarea
            className="eq-import-textarea"
            rows={6}
            value={backupJsonDraft}
            onChange={(e) => setBackupJsonDraft(e.target.value)}
            placeholder='{"formatVersion":1,"sessionState":{...},"eqPresets":[...]}'
          />
          <GlassDialogFooter>
            <GlassDialogClose>Cancel</GlassDialogClose>
            <ObsidianGlassButton
              size="sm"
              disabled={!backupJsonDraft.trim()}
              onClick={() => void handleImportBackup()}
            >
              Apply Backup
            </ObsidianGlassButton>
          </GlassDialogFooter>
        </GlassDialogContent>
      </GlassDialog>

      {/* RESET CONFIRM DIALOG */}
      <GlassDialog open={resetDialogOpen} onOpenChange={setResetDialogOpen}>
        <GlassDialogContent className="max-w-sm">
          <GlassDialogTitle>Reset All Equalizer Settings?</GlassDialogTitle>
          <GlassDialogDescription>
            This resets all 15 frequency bands, JadOO DSP effects, gain trim, and device profile back to Flat defaults. Your saved custom presets are kept.
          </GlassDialogDescription>
          <GlassDialogFooter>
            <GlassDialogClose>Cancel</GlassDialogClose>
            <ObsidianGlassButton size="sm" className="!text-red-400" onClick={handleResetAll}>
              Reset All
            </ObsidianGlassButton>
          </GlassDialogFooter>
        </GlassDialogContent>
      </GlassDialog>
    </div>
  );
}
