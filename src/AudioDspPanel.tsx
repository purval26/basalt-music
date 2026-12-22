import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ObsidianGlassButton, ObsidianGlassCard } from "@/components/liquid-glass/ObsidianGlass";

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

interface DspBackup {
  formatVersion: number;
  sessionState: {
    deviceType: DspDeviceType;
    deviceQualityTier: number;
    selectedPresetName: string;
    bandGains: number[];
  };
  eqPresets: SavedEqPreset[];
}

const DEVICE_TYPE_LABELS: Record<DspDeviceType, string> = {
  general: "General (Flat)",
  iem: "In-Ear Monitor",
  onEar: "On-Ear Headphones",
  overEar: "Over-Ear Headphones",
  compactSpeaker: "Compact Speaker",
  homeSpeaker: "Home Speaker",
};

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

interface NerdStatsSnapshot {
  sourceName: string | null;
  mimeType: string | null;
  container: string | null;
  codec: string | null;
  bitrateKbps: number | null;
  sampleRateHz: number | null;
  channels: number | null;
  bitDepth: number | null;
  pcmDataRateKbps: number | null;
  decoderName: string | null;
  qualityBadge: string;
  isLossless: boolean;
  isHiRes: boolean;
  isDolbyAtmos: boolean;
  playbackLabel: string;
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

export function AudioDspPanel({
  onSpatialModeChange,
}: {
  onSpatialModeChange?: (enabled: boolean) => void;
}) {
  const [settings, setSettings] = useState<JadooDspSettings>(DEFAULT_JADOO);
  const [outputMode, setOutputMode] = useState<AudioOutputMode>("shared");
  const [devices, setDevices] = useState<AudioOutputDeviceInfo[]>([]);
  const [spatialCaps, setSpatialCaps] = useState<SpatialSoundCapabilities | null>(null);
  const [opusSupported, setOpusSupported] = useState<boolean | null>(null);
  const [normGain, setNormGain] = useState<number>(1.0);
  const [policy, setPolicy] = useState<AudioOutputPolicyStatus | null>(null);
  const [profiles, setProfiles] = useState<DspBackup | null>(null);
  const [presetName, setPresetName] = useState<string>("");
  const [backupJson, setBackupJson] = useState<string>("");
  const [showImport, setShowImport] = useState<boolean>(false);
  const [profileStatus, setProfileStatus] = useState<string | null>(null);
  const [nerdStats, setNerdStats] = useState<NerdStatsSnapshot | null>(null);
  const [modeError, setModeError] = useState<string | null>(null);

  useEffect(() => {
    void invoke<JadooDspSettings>("get_jadoo_dsp_settings")
      .then((loaded) => {
        setSettings(loaded);
        onSpatialModeChange?.(loaded.surroundMode !== "off");
      })
      .catch(() => {});

    void invoke<AudioOutputMode>("get_audio_output_mode")
      .then(setOutputMode)
      .catch(() => {});

    void invoke<AudioOutputDeviceInfo[]>("get_audio_output_devices")
      .then(setDevices)
      .catch(() => {});

    void invoke<SpatialSoundCapabilities>("get_spatial_sound_capabilities")
      .then(setSpatialCaps)
      .catch(() => {});

    void invoke<boolean>("is_opus_supported")
      .then(setOpusSupported)
      .catch(() => {});

    void invoke<AudioOutputPolicyStatus>("get_audio_output_policy_status")
      .then(setPolicy)
      .catch(() => {});

    void invoke<DspBackup>("get_dsp_profiles")
      .then(setProfiles)
      .catch(() => {});

    const pollNerd = () => {
      void invoke<NerdStatsSnapshot>("get_nerd_stats").then(setNerdStats).catch(() => {});
    };
    pollNerd();
    const id = window.setInterval(pollNerd, 2000);
    return () => window.clearInterval(id);
  }, []);

  const updateSettings = (patch: Partial<JadooDspSettings>) => {
    setSettings((prev) => {
      const next = { ...prev, ...patch };
      void invoke("set_jadoo_dsp_settings", { settings: next }).catch(() => {});
      if ("surroundMode" in patch) {
        onSpatialModeChange?.(next.surroundMode !== "off");
      }
      return next;
    });
  };

  const switchOutputMode = async (mode: AudioOutputMode) => {
    setModeError(null);
    try {
      const active = await invoke<AudioOutputMode>("set_audio_output_mode", { mode });
      setOutputMode(active);
      void invoke<AudioOutputPolicyStatus>("get_audio_output_policy_status").then(setPolicy).catch(() => {});
    } catch (error) {
      setModeError(String(error));
      void invoke<AudioOutputMode>("get_audio_output_mode")
        .then(setOutputMode)
        .catch(() => {});
    }
  };

  const updateNormGain = (value: number) => {
    setNormGain(value);
    void invoke("set_normalization_gain", { gain: value }).catch(() => {});
  };


  const updateDeviceProfile = async (deviceType: DspDeviceType, qualityTier: number) => {
    try {
      const next = await invoke<DspBackup>("set_dsp_device_profile", { deviceType, qualityTier });
      setProfiles(next);
      setProfileStatus(`Saved profile: ${DEVICE_TYPE_LABELS[deviceType]}`);
    } catch (e) {
      setProfileStatus(String(e));
    }
  };

  const handleSavePreset = async () => {
    const name = presetName.trim();
    if (!name) return;
    try {
      const next = await invoke<DspBackup>("save_eq_preset", {
        name,
        gains: profiles?.sessionState.bandGains ?? Array(15).fill(0),
      });
      setProfiles(next);
      setPresetName("");
      setProfileStatus(`Saved preset "${name}"`);
    } catch (e) {
      setProfileStatus(String(e));
    }
  };

  const handleDeletePreset = async (name: string) => {
    try {
      const next = await invoke<DspBackup>("delete_eq_preset", { name });
      setProfiles(next);
      setProfileStatus(`Deleted preset "${name}"`);
    } catch (e) {
      setProfileStatus(String(e));
    }
  };

  const handleExportBackup = async () => {
    try {
      const json = await invoke<string>("export_dsp_backup_json");
      setBackupJson(json);
      await navigator.clipboard?.writeText(json).catch(() => {});
      setProfileStatus("Exported DSP backup JSON (copied to clipboard).");
      setShowImport(true);
    } catch (e) {
      setProfileStatus(String(e));
    }
  };

  const handleImportBackup = async () => {
    if (!backupJson.trim()) return;
    try {
      const next = await invoke<DspBackup>("import_dsp_backup_json", { raw: backupJson });
      setProfiles(next);
      setShowImport(false);
      setProfileStatus(`Imported backup (${next.eqPresets.length} preset(s)).`);
    } catch (e) {
      setProfileStatus(String(e));
    }
  };

  const defaultDevice = devices.find((d) => d.isDefault) ?? devices[0] ?? null;
  const shortDeviceName = defaultDevice
    ? (defaultDevice.name.length > 26 ? defaultDevice.name.slice(0, 26) + "…" : defaultDevice.name)
    : "";

  return (
    <ObsidianGlassCard className="p-4">
      <div className="jadoo-panel" aria-label="JadOO DSP and Output Engine" style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}>
        <div className="jadoo-header">
          <span className="eyebrow">JADOO DSP · OUTPUT ENGINE</span>
          <ObsidianGlassButton
            onClick={() => {
              updateSettings(DEFAULT_JADOO);
              updateNormGain(1.0);
            }}
          >
            Reset DSP
          </ObsidianGlassButton>
        </div>

      <div className="jadoo-status-row">
        <span className="status-chip">
          Output: {outputMode === "wasapiExclusive" ? "WASAPI Exclusive" : "Shared"}
        </span>
        {defaultDevice && (
          <span className="status-chip" title={defaultDevice.name}>
            {shortDeviceName} ({Math.round(defaultDevice.maxSampleRate / 1000)} kHz)
          </span>
        )}
        {policy && (
          <span className="status-chip" title={policy.hardwareBitPerfectDetail}>
            Route: {ROUTE_LABELS[policy.routeKind]} · {ENCODING_LABELS[policy.recommendedEncoding]}
          </span>
        )}
        {policy?.bluetoothCodecHint && (
          <span className="status-chip">{policy.bluetoothCodecHint}</span>
        )}
        {policy && (
          <span
            className={policy.hardwareBitPerfect ? "status-chip active" : "status-chip"}
            title={policy.outputExactDetail}
          >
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
        {!spatialCaps?.dolbyAtmosAvailable &&
          !spatialCaps?.dtsHeadphoneXAvailable &&
          spatialCaps?.windowsSonicAvailable && (
            <span className="status-chip active">Windows Spatial</span>
          )}
      </div>

      <div className="jadoo-grid">
        <label className="jadoo-select">
          Output mode
          <select
            value={outputMode}
            onChange={(e) => void switchOutputMode(e.target.value as AudioOutputMode)}
          >
            <option value="shared">Shared (CPAL)</option>
            <option value="wasapiExclusive">WASAPI Exclusive</option>
          </select>
        </label>

        <label className="jadoo-select">
          Surround
          <select
            value={settings.surroundMode}
            onChange={(e) =>
              updateSettings({ surroundMode: e.target.value as SurroundMode })
            }
          >
            <option value="off">Off</option>
            <option value="traditional">Traditional</option>
            <option value="front">Front</option>
            <option value="wide">Wide</option>
          </select>
        </label>

        <label className="jadoo-select">
          DBFB Bass
          <select
            value={settings.dbfbMode}
            onChange={(e) => updateSettings({ dbfbMode: e.target.value as DbfbMode })}
          >
            <option value="off">Off</option>
            <option value="normal">Normal (+3.5 dB)</option>
            <option value="high">High (+6.5 dB)</option>
          </select>
        </label>

        <label className="jadoo-select">
          HDR Mode
          <select
            value={settings.hdrMode}
            onChange={(e) => updateSettings({ hdrMode: e.target.value as HdrMode })}
          >
            <option value="pure">Pure</option>
            <option value="restoration">Restoration</option>
          </select>
        </label>
      </div>

      {modeError && <p className="error-message">{modeError}</p>}

      <div className="jadoo-toggles">
        <label className="toggle-control">
          <input
            type="checkbox"
            checked={settings.loudnessContourEnabled}
            onChange={(e) =>
              updateSettings({ loudnessContourEnabled: e.target.checked })
            }
          />
          ISO 226 Loudness
        </label>
        <label className="toggle-control">
          <input
            type="checkbox"
            checked={settings.sbcEnabled}
            onChange={(e) => updateSettings({ sbcEnabled: e.target.checked })}
          />
          SBC Conditioning
        </label>
        <label className="toggle-control">
          <input
            type="checkbox"
            checked={settings.mbcEnabled}
            onChange={(e) => updateSettings({ mbcEnabled: e.target.checked })}
          />
          4-Band MBC
        </label>
        <label className="toggle-control">
          <input
            type="checkbox"
            checked={settings.analogBassEnabled}
            onChange={(e) =>
              updateSettings({ analogBassEnabled: e.target.checked })
            }
          />
          AnalogBass / Tube
        </label>
      </div>

      <div className="jadoo-sliders">
        <label>
          Norm Gain {normGain.toFixed(2)}×
          <input
            type="range"
            min={0.25}
            max={3.0}
            step={0.05}
            value={normGain}
            onChange={(e) => updateNormGain(Number(e.target.value))}
          />
        </label>
        {settings.loudnessContourEnabled && (
          <>
            <label>
              Current {Math.round(settings.currentPhon)} phon
              <input
                type="range"
                min={20}
                max={90}
                step={1}
                value={settings.currentPhon}
                onChange={(e) =>
                  updateSettings({ currentPhon: Number(e.target.value) })
                }
              />
            </label>
            <label>
              Ref {Math.round(settings.referencePhon)} phon
              <input
                type="range"
                min={20}
                max={90}
                step={1}
                value={settings.referencePhon}
                onChange={(e) =>
                  updateSettings({ referencePhon: Number(e.target.value) })
                }
              />
            </label>
            <label>
              Contour {Math.round(settings.loudnessAmount * 100)}%
              <input
                type="range"
                min={0}
                max={1}
                step={0.05}
                value={settings.loudnessAmount}
                onChange={(e) =>
                  updateSettings({ loudnessAmount: Number(e.target.value) })
                }
              />
            </label>
            <label>
              Driver ext {Math.round(settings.driverExtension * 100)}%
              <input
                type="range"
                min={0}
                max={1}
                step={0.05}
                value={settings.driverExtension}
                onChange={(e) =>
                  updateSettings({ driverExtension: Number(e.target.value) })
                }
              />
            </label>
          </>
        )}
      </div>

      {settings.analogBassEnabled && (
        <div className="jadoo-sliders analog-rack">
          <label className="jadoo-select">
            Pultec Hz
            <select
              value={settings.pultecFreqIndex}
              onChange={(e) =>
                updateSettings({ pultecFreqIndex: Number(e.target.value) })
              }
            >
              {PULTEC_LABELS.map((label, idx) => (
                <option key={label} value={idx}>
                  {label}
                </option>
              ))}
            </select>
          </label>
          <label>
            Boost {(settings.pultecBoost * 8).toFixed(1)} dB
            <input
              type="range"
              min={0}
              max={1}
              step={0.05}
              value={settings.pultecBoost}
              onChange={(e) =>
                updateSettings({ pultecBoost: Number(e.target.value) })
              }
            />
          </label>
          <label>
            Cut {(settings.pultecCut * 4).toFixed(1)} dB
            <input
              type="range"
              min={0}
              max={1}
              step={0.05}
              value={settings.pultecCut}
              onChange={(e) =>
                updateSettings({ pultecCut: Number(e.target.value) })
              }
            />
          </label>
          <label>
            Drive {Math.round(settings.tubeDrive * 100)}%
            <input
              type="range"
              min={0}
              max={1}
              step={0.05}
              value={settings.tubeDrive}
              onChange={(e) =>
                updateSettings({ tubeDrive: Number(e.target.value) })
              }
            />
          </label>
          <label>
            Warmth {Math.round(settings.tubeWarmth * 100)}%
            <input
              type="range"
              min={0}
              max={1}
              step={0.05}
              value={settings.tubeWarmth}
              onChange={(e) =>
                updateSettings({ tubeWarmth: Number(e.target.value) })
              }
            />
          </label>
          <label>
            Drift {Math.round(settings.tubeDrift * 100)}%
            <input
              type="range"
              min={0}
              max={1}
              step={0.05}
              value={settings.tubeDrift}
              onChange={(e) =>
                updateSettings({ tubeDrift: Number(e.target.value) })
              }
            />
          </label>
        </div>
      )}

      <div className="jadoo-rack">
        <div className="jadoo-header">
          <span className="eyebrow">DEVICE PROFILE · EQ PRESETS · BACKUP</span>
          <div style={{ display: "flex", gap: 6 }}>
            <button className="secondary-button" onClick={() => void handleExportBackup()}>Export JSON</button>
            <button className="secondary-button" onClick={() => setShowImport((v) => !v)}>
              {showImport ? "Hide Import" : "Import JSON"}
            </button>
          </div>
        </div>
        <div className="jadoo-grid">
          <label className="jadoo-select">
            Device type
            <select
              value={profiles?.sessionState.deviceType ?? "general"}
              onChange={(e) =>
                void updateDeviceProfile(
                  e.target.value as DspDeviceType,
                  profiles?.sessionState.deviceQualityTier ?? 0.5
                )
              }
            >
              {(Object.keys(DEVICE_TYPE_LABELS) as DspDeviceType[]).map((k) => (
                <option key={k} value={k}>{DEVICE_TYPE_LABELS[k]}</option>
              ))}
            </select>
          </label>
          <label>
            Driver quality {Math.round((profiles?.sessionState.deviceQualityTier ?? 0.5) * 100)}%
            <input
              type="range"
              min={0}
              max={1}
              step={0.05}
              value={profiles?.sessionState.deviceQualityTier ?? 0.5}
              onChange={(e) =>
                void updateDeviceProfile(
                  profiles?.sessionState.deviceType ?? "general",
                  Number(e.target.value)
                )
              }
            />
          </label>
        </div>
        <div style={{ display: "flex", gap: 6, marginTop: 8 }}>
          <input
            placeholder="Preset name (e.g. Warm Bass)"
            value={presetName}
            onChange={(e) => setPresetName(e.target.value)}
            onKeyDown={(e) => { if (e.key === "Enter") void handleSavePreset(); }}
            style={{ flex: 1 }}
          />
          <button className="secondary-button" onClick={() => void handleSavePreset()} disabled={!presetName.trim()}>
            Save Preset
          </button>
        </div>
        {profiles && profiles.eqPresets.length > 0 && (
          <div className="jadoo-status-row" style={{ marginTop: 8 }}>
            {profiles.eqPresets.map((p) => (
              <span key={p.name} className="status-chip">
                {p.name}{" "}
                <button
                  onClick={() => void handleDeletePreset(p.name)}
                  style={{ background: "none", border: "none", color: "inherit", cursor: "pointer", padding: 0 }}
                  aria-label={`Delete ${p.name}`}
                >
                  ×
                </button>
              </span>
            ))}
          </div>
        )}
        {showImport && (
          <div style={{ marginTop: 8, display: "flex", flexDirection: "column", gap: 6 }}>
            <textarea
              rows={4}
              value={backupJson}
              onChange={(e) => setBackupJson(e.target.value)}
              placeholder="Paste Android/Desktop DSP backup JSON here…"
              style={{ width: "100%", fontFamily: "monospace", fontSize: 11 }}
            />
            <button className="secondary-button" onClick={() => void handleImportBackup()} disabled={!backupJson.trim()}>
              Apply Backup
            </button>
          </div>
        )}
        {profileStatus && (
          <small style={{ display: "block", marginTop: 6, opacity: 0.8 }}>{profileStatus}</small>
        )}
      </div>

      {nerdStats && (
        <div className="jadoo-status-row" style={{ marginTop: 8 }}>
          <span className={nerdStats.isLossless || nerdStats.isDolbyAtmos ? "status-chip active" : "status-chip"}>
            NerdStats: {nerdStats.qualityBadge}
          </span>
          {nerdStats.sampleRateHz && (
            <span className="status-chip">
              {(nerdStats.sampleRateHz / 1000).toFixed(nerdStats.sampleRateHz % 1000 === 0 ? 0 : 1)} kHz
              {nerdStats.bitDepth ? ` / ${nerdStats.bitDepth}-bit` : ""}
              {nerdStats.channels ? ` / ${nerdStats.channels}ch` : ""}
            </span>
          )}
          {nerdStats.pcmDataRateKbps && (
            <span className="status-chip">{nerdStats.pcmDataRateKbps} kbps PCM</span>
          )}
          {nerdStats.decoderName && (
            <span className="status-chip">{nerdStats.decoderName}</span>
          )}
        </div>
      )}
      </div>
    </ObsidianGlassCard>
  );
}