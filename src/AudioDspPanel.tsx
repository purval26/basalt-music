import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ObsidianGlassButton,
  ObsidianGlassCard,
  ObsidianGlassInput,
  ObsidianGlassSelect,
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
    <>
    <ObsidianGlassCard className="p-5">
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
          <ObsidianGlassSelect
            ariaLabel="Output mode"
            value={outputMode}
            options={[
              { value: "shared", label: "Shared (CPAL)" },
              { value: "wasapiExclusive", label: "WASAPI Exclusive" },
            ]}
            onChange={(val) => void switchOutputMode(val as AudioOutputMode)}
            className="!w-full"
          />
        </label>

        <label className="jadoo-select">
          Surround
          <ObsidianGlassSelect
            ariaLabel="Surround"
            value={settings.surroundMode}
            options={[
              { value: "off", label: "Off" },
              { value: "traditional", label: "Traditional" },
              { value: "front", label: "Front" },
              { value: "wide", label: "Wide" },
            ]}
            onChange={(val) => updateSettings({ surroundMode: val as SurroundMode })}
            className="!w-full"
          />
        </label>

        <label className="jadoo-select">
          DBFB Bass
          <ObsidianGlassSelect
            ariaLabel="DBFB Bass"
            value={settings.dbfbMode}
            options={[
              { value: "off", label: "Off" },
              { value: "normal", label: "Normal (+3.5 dB)" },
              { value: "high", label: "High (+6.5 dB)" },
            ]}
            onChange={(val) => updateSettings({ dbfbMode: val as DbfbMode })}
            className="!w-full"
          />
        </label>

        <label className="jadoo-select">
          HDR Mode
          <ObsidianGlassSelect
            ariaLabel="HDR Mode"
            value={settings.hdrMode}
            options={[
              { value: "pure", label: "Pure" },
              { value: "restoration", label: "Restoration" },
            ]}
            onChange={(val) => updateSettings({ hdrMode: val as HdrMode })}
            className="!w-full"
          />
        </label>
      </div>

      {modeError && <p className="error-message">{modeError}</p>}

      <div className="jadoo-toggles">
        <div className="toggle-control" style={{ gap: 10 }}>
          <ObsidianGlassSwitch
            checked={settings.loudnessContourEnabled}
            label="ISO 226 Loudness"
            onChange={(checked) => updateSettings({ loudnessContourEnabled: checked })}
          />
          <span>ISO 226 Loudness</span>
        </div>
        <div className="toggle-control" style={{ gap: 10 }}>
          <ObsidianGlassSwitch
            checked={settings.sbcEnabled}
            label="SBC Conditioning"
            onChange={(checked) => updateSettings({ sbcEnabled: checked })}
          />
          <span>SBC Conditioning</span>
        </div>
        <div className="toggle-control" style={{ gap: 10 }}>
          <ObsidianGlassSwitch
            checked={settings.mbcEnabled}
            label="4-Band MBC"
            onChange={(checked) => updateSettings({ mbcEnabled: checked })}
          />
          <span>4-Band MBC</span>
        </div>
        <div className="toggle-control" style={{ gap: 10 }}>
          <ObsidianGlassSwitch
            checked={settings.analogBassEnabled}
            label="AnalogBass / Tube"
            onChange={(checked) => updateSettings({ analogBassEnabled: checked })}
          />
          <span>AnalogBass / Tube</span>
        </div>
      </div>

      <div className="jadoo-sliders">
        <ObsidianGlassSlider
          label={`Norm Gain ${normGain.toFixed(2)}×`}
          min={0.25}
          max={3.0}
          step={0.05}
          value={normGain}
          onChange={updateNormGain}
        />
        {settings.loudnessContourEnabled && (
          <>
            <ObsidianGlassSlider
              label={`Current ${Math.round(settings.currentPhon)} phon`}
              min={20}
              max={90}
              step={1}
              value={settings.currentPhon}
              onChange={(v) => updateSettings({ currentPhon: v })}
            />
            <ObsidianGlassSlider
              label={`Ref ${Math.round(settings.referencePhon)} phon`}
              min={20}
              max={90}
              step={1}
              value={settings.referencePhon}
              onChange={(v) => updateSettings({ referencePhon: v })}
            />
            <ObsidianGlassSlider
              label={`Contour ${Math.round(settings.loudnessAmount * 100)}%`}
              min={0}
              max={1}
              step={0.05}
              value={settings.loudnessAmount}
              onChange={(v) => updateSettings({ loudnessAmount: v })}
            />
            <ObsidianGlassSlider
              label={`Driver ext ${Math.round(settings.driverExtension * 100)}%`}
              min={0}
              max={1}
              step={0.05}
              value={settings.driverExtension}
              onChange={(v) => updateSettings({ driverExtension: v })}
            />
          </>
        )}
      </div>

      {settings.analogBassEnabled && (
        <div className="jadoo-sliders analog-rack">
          <label className="jadoo-select">
            Pultec Hz
            <ObsidianGlassSelect
              ariaLabel="Pultec Hz"
              value={String(settings.pultecFreqIndex)}
              options={PULTEC_LABELS.map((label, idx) => ({ value: String(idx), label }))}
              onChange={(val) => updateSettings({ pultecFreqIndex: Number(val) })}
              className="!w-full"
            />
          </label>
          <ObsidianGlassSlider
            label={`Boost ${(settings.pultecBoost * 8).toFixed(1)} dB`}
            min={0}
            max={1}
            step={0.05}
            value={settings.pultecBoost}
            onChange={(v) => updateSettings({ pultecBoost: v })}
          />
          <ObsidianGlassSlider
            label={`Cut ${(settings.pultecCut * 4).toFixed(1)} dB`}
            min={0}
            max={1}
            step={0.05}
            value={settings.pultecCut}
            onChange={(v) => updateSettings({ pultecCut: v })}
          />
          <ObsidianGlassSlider
            label={`Drive ${Math.round(settings.tubeDrive * 100)}%`}
            min={0}
            max={1}
            step={0.05}
            value={settings.tubeDrive}
            onChange={(v) => updateSettings({ tubeDrive: v })}
          />
          <ObsidianGlassSlider
            label={`Warmth ${Math.round(settings.tubeWarmth * 100)}%`}
            min={0}
            max={1}
            step={0.05}
            value={settings.tubeWarmth}
            onChange={(v) => updateSettings({ tubeWarmth: v })}
          />
          <ObsidianGlassSlider
            label={`Drift ${Math.round(settings.tubeDrift * 100)}%`}
            min={0}
            max={1}
            step={0.05}
            value={settings.tubeDrift}
            onChange={(v) => updateSettings({ tubeDrift: v })}
          />
        </div>
      )}
      </div>
    </ObsidianGlassCard>

    <ObsidianGlassCard className="p-5">
      <div className="jadoo-panel" style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}>
        <div className="jadoo-header">
          <span className="eyebrow">DEVICE PROFILE · EQ PRESETS · BACKUP</span>
          <div style={{ display: "flex", gap: 8 }}>
            <ObsidianGlassButton onClick={() => void handleExportBackup()}>Export JSON</ObsidianGlassButton>
            <ObsidianGlassButton onClick={() => setShowImport((v) => !v)}>
              {showImport ? "Hide Import" : "Import JSON"}
            </ObsidianGlassButton>
          </div>
        </div>
        <div className="jadoo-grid">
          <label className="jadoo-select">
            Device type
            <ObsidianGlassSelect
              ariaLabel="Device type"
              value={profiles?.sessionState.deviceType ?? "general"}
              options={(Object.keys(DEVICE_TYPE_LABELS) as DspDeviceType[]).map((k) => ({
                value: k,
                label: DEVICE_TYPE_LABELS[k],
              }))}
              onChange={(val) =>
                void updateDeviceProfile(
                  val as DspDeviceType,
                  profiles?.sessionState.deviceQualityTier ?? 0.5
                )
              }
              className="!w-full"
            />
          </label>
          <ObsidianGlassSlider
            label={`Driver quality ${Math.round((profiles?.sessionState.deviceQualityTier ?? 0.5) * 100)}%`}
            min={0}
            max={1}
            step={0.05}
            value={profiles?.sessionState.deviceQualityTier ?? 0.5}
            onChange={(v) =>
              void updateDeviceProfile(
                profiles?.sessionState.deviceType ?? "general",
                v
              )
            }
          />
        </div>
        <div className="path-row">
          <ObsidianGlassInput
            className="flex-1"
            aria-label="Preset name"
            placeholder="Preset name (e.g. Warm Bass)"
            value={presetName}
            onValueChange={setPresetName}
            onKeyDown={(e) => { if (e.key === "Enter") void handleSavePreset(); }}
          />
          <ObsidianGlassButton onClick={() => void handleSavePreset()} disabled={!presetName.trim()}>
            Save Preset
          </ObsidianGlassButton>
        </div>
        {profiles && profiles.eqPresets.length > 0 && (
          <div className="jadoo-status-row">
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
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            <textarea
              rows={4}
              value={backupJson}
              onChange={(e) => setBackupJson(e.target.value)}
              placeholder="Paste Android/Desktop DSP backup JSON here…"
              style={{ width: "100%", fontFamily: "monospace", fontSize: 11 }}
            />
            <ObsidianGlassButton onClick={() => void handleImportBackup()} disabled={!backupJson.trim()}>
              Apply Backup
            </ObsidianGlassButton>
          </div>
        )}
        {profileStatus && (
          <small style={{ display: "block", opacity: 0.8 }}>{profileStatus}</small>
        )}

        {nerdStats && (
          <div className="jadoo-status-row">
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
    </>
  );
}