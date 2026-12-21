use cpal::traits::{DeviceTrait, HostTrait};
use serde::{Deserialize, Serialize};

use crate::output_policy::{classify_route_kind, AudioRouteKind};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AudioOutputMode {
    #[default]
    Shared,
    WasapiExclusive,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioOutputDeviceInfo {
    pub name: String,
    pub is_default: bool,
    pub min_sample_rate: u32,
    pub max_sample_rate: u32,
    pub channels: u16,
    pub supports_exclusive: bool,
    pub route_kind: AudioRouteKind,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpatialSoundCapabilities {
    pub windows_spatial_available: bool,
    pub dolby_atmos_available: bool,
    pub dts_headphone_x_available: bool,
    pub windows_sonic_available: bool,
    pub active_endpoint_name: String,
    pub max_dynamic_objects: u32,
}

/// Enumerate available audio output devices via CPAL/WASAPI.
pub fn list_output_devices() -> Vec<AudioOutputDeviceInfo> {
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|d| d.name().ok())
        .unwrap_or_default();

    let Ok(devices) = host.output_devices() else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for device in devices {
        let name = device.name().unwrap_or_else(|_| "Audio Output".to_owned());
        let is_default = !default_name.is_empty() && name == default_name;
        let (mut min_sr, mut max_sr, mut channels) = (44_100u32, 48_000u32, 2u16);
        if let Ok(configs) = device.supported_output_configs() {
            let mut first = true;
            for cfg in configs {
                let lo = cfg.min_sample_rate().0;
                let hi = cfg.max_sample_rate().0;
                if first {
                    min_sr = lo;
                    max_sr = hi;
                    channels = cfg.channels();
                    first = false;
                } else {
                    min_sr = min_sr.min(lo);
                    max_sr = max_sr.max(hi);
                    channels = channels.max(cfg.channels());
                }
            }
        } else if let Ok(cfg) = device.default_output_config() {
            min_sr = cfg.sample_rate().0;
            max_sr = cfg.sample_rate().0;
            channels = cfg.channels();
        }
        let route_kind = classify_route_kind(&name);
        out.push(AudioOutputDeviceInfo {
            name,
            is_default,
            min_sample_rate: min_sr,
            max_sample_rate: max_sr,
            channels,
            supports_exclusive: cfg!(target_os = "windows"),
            route_kind,
        });
    }
    out
}

/// Probe Windows Spatial Sound / Dolby Atmos / DTS Headphone:X capabilities on the
/// active default render endpoint via `ISpatialAudioClient`.
pub fn detect_spatial_capabilities() -> SpatialSoundCapabilities {
    let active_endpoint_name = cpal::default_host()
        .default_output_device()
        .and_then(|d| d.name().ok())
        .unwrap_or_else(|| "Default Output".to_owned());

    #[cfg(target_os = "windows")]
    {
        return detect_spatial_windows(active_endpoint_name);
    }

    #[cfg(not(target_os = "windows"))]
    {
        SpatialSoundCapabilities {
            active_endpoint_name,
            ..SpatialSoundCapabilities::default()
        }
    }
}

#[cfg(target_os = "windows")]
fn detect_spatial_windows(active_endpoint_name: String) -> SpatialSoundCapabilities {
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IMMDeviceEnumerator, ISpatialAudioClient, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    let mut caps = SpatialSoundCapabilities {
        active_endpoint_name: active_endpoint_name.clone(),
        ..SpatialSoundCapabilities::default()
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return caps;
        };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return caps;
        };
        if let Ok(spatial) = device.Activate::<ISpatialAudioClient>(CLSCTX_ALL, None) {
            if let Ok(max_objects) = spatial.GetMaxDynamicObjectCount() {
                caps.max_dynamic_objects = max_objects;
                caps.windows_spatial_available = max_objects > 0;
                // Windows Spatial Sound endpoints expose dynamic object capacity when
                // Windows Sonic, Dolby Atmos for Headphones, or DTS Headphone:X is active.
                if max_objects > 0 {
                    caps.windows_sonic_available = true;
                }
            }
        }
    }

    let lower = active_endpoint_name.to_ascii_lowercase();
    if lower.contains("dolby") || lower.contains("atmos") {
        caps.dolby_atmos_available = true;
        caps.windows_spatial_available = true;
    }
    if lower.contains("dts") {
        caps.dts_headphone_x_available = true;
        caps.windows_spatial_available = true;
    }
    caps
}

/// Active WASAPI Exclusive mode output stream handle. Dropping stops the render thread cleanly.
pub struct WasapiExclusiveStream {
    #[cfg(target_os = "windows")]
    stop_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
    #[cfg(target_os = "windows")]
    join_handle: Option<std::thread::JoinHandle<()>>,
    pub sample_rate: u32,
    pub channels: usize,
}

impl WasapiExclusiveStream {
    #[cfg(target_os = "windows")]
    pub fn start<F>(mut render_fn: F) -> Result<Self, String>
    where
        F: FnMut(&mut [f32]) + Send + 'static,
    {
        use std::ffi::c_void;
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            mpsc, Arc,
        };
        use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
        use windows::Win32::Media::Audio::{
            eConsole, eRender, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator,
            MMDeviceEnumerator, AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            WAVEFORMATEX,
        };
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
        };
        use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

        const WAVE_FORMAT_PCM_TAG: u16 = 1;
        const WAVE_FORMAT_IEEE_FLOAT_TAG: u16 = 3;
        const WAVE_FORMAT_EXTENSIBLE_TAG: u16 = 0xFFFE;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop_flag);
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(u32, usize), String>>(1);

        let handle = std::thread::Builder::new()
            .name("obsidian-wasapi-exclusive".into())
            .spawn(move || {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

                    let setup: Result<
                        (IAudioClient, IAudioRenderClient, windows::Win32::Foundation::HANDLE, u32, u32, usize, bool),
                        String,
                    > = (|| {
                        let enumerator: IMMDeviceEnumerator =
                            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                                .map_err(|e| format!("WASAPI enumerator failed: {e}"))?;
                        let device = enumerator
                            .GetDefaultAudioEndpoint(eRender, eConsole)
                            .map_err(|e| format!("WASAPI default endpoint failed: {e}"))?;
                        let client: IAudioClient = device
                            .Activate(CLSCTX_ALL, None)
                            .map_err(|e| format!("WASAPI IAudioClient activation failed: {e}"))?;

                        let mix_ptr = client
                            .GetMixFormat()
                            .map_err(|e| format!("WASAPI GetMixFormat failed: {e}"))?;
                        let mix = *mix_ptr;

                        // Prefer native mix format if exclusive supports it; otherwise fall back to 16-bit PCM.
                        let mut use_float = (mix.wFormatTag == WAVE_FORMAT_IEEE_FLOAT_TAG
                            || mix.wFormatTag == WAVE_FORMAT_EXTENSIBLE_TAG)
                            && mix.wBitsPerSample == 32;
                        let sample_rate = mix.nSamplesPerSec;
                        let channels = usize::from(mix.nChannels.max(1));

                        let pcm16 = WAVEFORMATEX {
                            wFormatTag: WAVE_FORMAT_PCM_TAG,
                            nChannels: mix.nChannels.max(1),
                            nSamplesPerSec: sample_rate,
                            wBitsPerSample: 16,
                            nBlockAlign: mix.nChannels.max(1) * 2,
                            nAvgBytesPerSec: sample_rate * u32::from(mix.nChannels.max(1)) * 2,
                            cbSize: 0,
                        };

                        let chosen_ptr: *const WAVEFORMATEX = if client
                            .IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, mix_ptr, None)
                            .0
                            == 0
                        {
                            mix_ptr
                        } else if client
                            .IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &pcm16, None)
                            .0
                            == 0
                        {
                            use_float = false;
                            &pcm16
                        } else {
                            CoTaskMemFree(Some(mix_ptr as *const c_void));
                            return Err(
                                "Audio endpoint does not support WASAPI Exclusive format"
                                    .to_owned(),
                            );
                        };

                        let mut default_period = 0i64;
                        let mut min_period = 0i64;
                        let _ = client.GetDevicePeriod(
                            Some(&mut default_period),
                            Some(&mut min_period),
                        );
                        let period = if default_period > 0 {
                            default_period
                        } else {
                            100_000 // 10 ms in 100-ns units
                        };

                        let init_res = client.Initialize(
                            AUDCLNT_SHAREMODE_EXCLUSIVE,
                            AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                            period,
                            period,
                            chosen_ptr,
                            None,
                        );
                        CoTaskMemFree(Some(mix_ptr as *const c_void));
                        init_res.map_err(|e| format!("WASAPI Exclusive Initialize failed: {e}"))?;

                        let event = CreateEventW(None, false, false, None)
                            .map_err(|e| format!("WASAPI CreateEventW failed: {e}"))?;
                        if let Err(e) = client.SetEventHandle(event) {
                            let _ = CloseHandle(event);
                            return Err(format!("WASAPI SetEventHandle failed: {e}"));
                        }
                        let buffer_frames = client
                            .GetBufferSize()
                            .map_err(|e| format!("WASAPI GetBufferSize failed: {e}"))?;
                        let render: IAudioRenderClient = client
                            .GetService()
                            .map_err(|e| format!("WASAPI GetService failed: {e}"))?;
                        client
                            .Start()
                            .map_err(|e| format!("WASAPI Exclusive Start failed: {e}"))?;

                        Ok((client, render, event, buffer_frames, sample_rate, channels, use_float))
                    })();

                    let (client, render, event, buffer_frames, _sample_rate, channels, use_float) =
                        match setup {
                            Ok(v) => {
                                let _ = ready_tx.send(Ok((v.4, v.5)));
                                v
                            }
                            Err(e) => {
                                let _ = ready_tx.send(Err(e));
                                return;
                            }
                        };

                    let mut scratch = vec![0.0f32; buffer_frames as usize * channels];

                    while !thread_stop.load(Ordering::Acquire) {
                        let wait = WaitForSingleObject(event, 100);
                        if wait != WAIT_OBJECT_0 {
                            continue;
                        }
                        if thread_stop.load(Ordering::Acquire) {
                            break;
                        }
                        let Ok(buf_ptr) = render.GetBuffer(buffer_frames) else {
                            continue;
                        };
                        let total_samples = buffer_frames as usize * channels;
                        if scratch.len() != total_samples {
                            scratch.resize(total_samples, 0.0);
                        }
                        render_fn(&mut scratch);

                        if use_float {
                            let out = std::slice::from_raw_parts_mut(
                                buf_ptr as *mut f32,
                                total_samples,
                            );
                            out.copy_from_slice(&scratch);
                        } else {
                            let out = std::slice::from_raw_parts_mut(
                                buf_ptr as *mut i16,
                                total_samples,
                            );
                            for (dst, &src) in out.iter_mut().zip(scratch.iter()) {
                                let clamped = src.clamp(-1.0, 1.0);
                                *dst = (clamped * 32_767.0).round() as i16;
                            }
                        }
                        let _ = render.ReleaseBuffer(buffer_frames, 0);
                    }

                    let _ = client.Stop();
                    let _ = CloseHandle(event);
                }
            })
            .map_err(|e| format!("Unable to spawn WASAPI Exclusive thread: {e}"))?;

        let (sample_rate, channels) = ready_rx
            .recv()
            .map_err(|_| "WASAPI Exclusive thread terminated during startup".to_owned())??;

        Ok(Self {
            stop_flag,
            join_handle: Some(handle),
            sample_rate,
            channels,
        })
    }

    #[cfg(not(target_os = "windows"))]
    pub fn start<F>(_render_fn: F) -> Result<Self, String>
    where
        F: FnMut(&mut [f32]) + Send + 'static,
    {
        Err("WASAPI Exclusive mode is only available on Windows".to_owned())
    }
}

#[cfg(target_os = "windows")]
impl Drop for WasapiExclusiveStream {
    fn drop(&mut self) {
        self.stop_flag
            .store(true, std::sync::atomic::Ordering::Release);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_devices_and_spatial_capabilities_do_not_panic() {
        let _devices = list_output_devices();
        let caps = detect_spatial_capabilities();
        assert!(!caps.active_endpoint_name.is_empty());
    }
}
