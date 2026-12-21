import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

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

  const defaultDevice = devices.find((d) => d.isDefault) ?? devices[0] ?? null;
  const shortDeviceName = defaultDevice
    ? (defaultDevice.name.length > 26 ? defaultDevice.name.slice(0, 26) + "…" : defaultDevice.name)
    : "";

  return (
    <div className="jadoo-panel" aria-label="JadOO DSP and Output Engine">
      <div className="jadoo-header">
        <span className="eyebrow">JADOO DSP · OUTPUT ENGINE</span>
        <button
          className="secondary-button"
          onClick={() => {
            updateSettings(DEFAULT_JADOO);
            updateNormGain(1.0);
          }}
        >
          Reset DSP
        </button>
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
    </div>
  );
}
