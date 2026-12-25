use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, RwLock,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use url::Url;

use crate::{
    providers::{
        addon::AddonProvider, jiosaavn::JioSaavnProvider, monochrome::MonochromeProvider,
        youtube::YouTubeProvider,
    },
    AddonAuth, GlobalBotBreaker, MusicProvider, ProviderConfig, ProviderError, SourceKind,
};

fn generate_source_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    format!("src-{nanos:016x}-{seq:04x}")
}

/// Capabilities reported or inferred for a music source.
/// Mirrors `SourceCapabilities` in `SourceConfig.kt`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceCapabilities {
    #[serde(default)]
    pub lossless: bool,
    #[serde(default)]
    pub hi_res: bool,
    #[serde(default)]
    pub dolby_atmos: bool,
    #[serde(default = "default_true")]
    pub downloads: bool,
    #[serde(default)]
    pub verified: bool,
}

impl Default for SourceCapabilities {
    fn default() -> Self {
        Self {
            lossless: false,
            hi_res: false,
            dolby_atmos: false,
            downloads: true,
            verified: false,
        }
    }
}

fn default_true() -> bool {
    true
}

/// Per-source configuration record (multi-addon + built-in sources).
/// Mirrors `SourceConfig` in `SourceConfig.kt`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceConfig {
    #[serde(default = "generate_source_id")]
    pub id: String,
    pub kind: SourceKind,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub allow_downloads: bool,
    #[serde(default)]
    pub check_valid_lossless: bool,
    #[serde(default)]
    pub supports_lossless: bool,
    #[serde(default)]
    pub supports_hi_res: bool,
    #[serde(default)]
    pub supports_dolby_atmos: bool,
    #[serde(default)]
    pub custom_headers: HashMap<String, String>,
    #[serde(default)]
    pub auth: Option<AddonAuth>,
}

impl SourceConfig {
    pub fn new(kind: SourceKind) -> Self {
        Self {
            id: match kind {
                SourceKind::Monochrome => "monochrome".to_owned(),
                SourceKind::JioSaavn => "jiosaavn".to_owned(),
                SourceKind::YouTube => "youtube".to_owned(),
                SourceKind::Addon => generate_source_id(),
            },
            kind,
            label: match kind {
                SourceKind::Addon => String::new(),
                _ => kind.label().to_owned(),
            },
            base_url: String::new(),
            enabled: kind != SourceKind::JioSaavn,
            allow_downloads: true,
            check_valid_lossless: false,
            supports_lossless: kind == SourceKind::Monochrome,
            supports_hi_res: kind == SourceKind::Monochrome,
            supports_dolby_atmos: kind == SourceKind::Monochrome,
            custom_headers: HashMap::new(),
            auth: None,
        }
    }

    /// Mirrors `SourceConfig.displayName` in `SourceConfig.kt`.
    pub fn display_name(&self) -> String {
        let trimmed_label = self.label.trim();
        let lower_label = trimmed_label.to_ascii_lowercase();
        if !trimmed_label.is_empty()
            && !lower_label.starts_with("http://")
            && !lower_label.starts_with("https://")
        {
            return trimmed_label.to_owned();
        }
        let host = if !self.base_url.trim().is_empty() {
            Url::parse(self.base_url.trim())
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
        } else {
            None
        };
        if let Some(h) = host {
            let is_numeric_or_ip = !h.is_empty()
                && h.chars()
                    .all(|c| c.is_ascii_digit() || c == '.' || c == ':' || c == '[' || c == ']');
            if !h.is_empty() && !is_numeric_or_ip {
                let clean = h.strip_prefix("www.").unwrap_or(&h);
                let mut chars = clean.chars();
                if let Some(first) = chars.next() {
                    let mut out = String::with_capacity(clean.len());
                    out.extend(first.to_uppercase());
                    out.push_str(chars.as_str());
                    return out;
                }
            }
        }
        self.kind.label().to_owned()
    }

    /// Mirrors `SourceConfig.isComplete` in `SourceConfig.kt`.
    pub fn is_complete(&self) -> bool {
        !self.kind.needs_server() || !self.base_url.trim().is_empty()
    }
}

/// Reachability and health of a music source.
/// Mirrors `SourceHealth` in `MusicSource.kt`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SourceHealth {
    Ok { detail: Option<String> },
    Unreachable { reason: String },
    Rejected { reason: String },
}

impl SourceHealth {
    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Ok { .. })
    }
}

/// Audio quality requested for streaming or downloading.
/// Mirrors `StreamRequest` in `MusicSource.kt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StreamRequest {
    Lossless {
        #[serde(default)]
        wants_dolby_atmos: bool,
    },
    Capped {
        max_kbps: u32,
        #[serde(default)]
        wants_dolby_atmos: bool,
    },
    Best {
        #[serde(default)]
        wants_dolby_atmos: bool,
    },
}

impl StreamRequest {
    pub fn wants_dolby_atmos(&self) -> bool {
        match *self {
            Self::Lossless { wants_dolby_atmos }
            | Self::Capped { wants_dolby_atmos, .. }
            | Self::Best { wants_dolby_atmos } => wants_dolby_atmos,
        }
    }

    pub fn tier(&self) -> &'static str {
        match *self {
            Self::Lossless { .. } => "lossless",
            Self::Best { .. } => "high",
            Self::Capped { max_kbps, .. } => {
                if max_kbps <= 128 {
                    "low"
                } else {
                    "medium"
                }
            }
        }
    }
}

/// Multi-addon & built-in source registry mirroring Android `SourceRegistry.kt`.
pub struct SourceRegistry {
    configs: RwLock<Vec<SourceConfig>>,
    health_tick: AtomicU64,
    cached_addons: Mutex<HashMap<String, Arc<AddonProvider>>>,
}

impl Default for SourceRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl SourceRegistry {
    pub fn new() -> Self {
        let builtins = vec![
            SourceConfig::new(SourceKind::Monochrome),
            SourceConfig::new(SourceKind::JioSaavn),
            SourceConfig::new(SourceKind::YouTube),
        ];
        Self {
            configs: RwLock::new(builtins),
            health_tick: AtomicU64::new(0),
            cached_addons: Mutex::new(HashMap::new()),
        }
    }

    pub fn from_provider_config(config: &ProviderConfig) -> Self {
        let reg = Self::new();
        reg.sync_from_provider_config(config);
        reg
    }

    /// Synchronizes registry state from a `ProviderConfig` (supporting both the new `addons` array
    /// and legacy single `addon_url`/`addon_auth` fields). YouTube is always forced enabled.
    pub fn sync_from_provider_config(&self, config: &ProviderConfig) {
        let mut addons: Vec<SourceConfig> = Vec::new();
        let mut seen_urls: HashSet<String> = HashSet::new();

        for raw in &config.addons {
            if raw.kind != SourceKind::Addon {
                continue;
            }
            let normalized_url = Self::normalize_stored_url(&raw.base_url);
            if normalized_url.is_empty() {
                continue;
            }
            let canon = Self::canonical_url(&normalized_url);
            if !seen_urls.insert(canon) {
                continue;
            }
            let mut item = raw.clone();
            item.base_url = normalized_url;
            if item.id.trim().is_empty() {
                item.id = generate_source_id();
            }
            addons.push(item);
        }

        if let Some(legacy_url) = config.addon_url.as_deref() {
            let normalized_url = Self::normalize_stored_url(legacy_url);
            if !normalized_url.is_empty() {
                let canon = Self::canonical_url(&normalized_url);
                if seen_urls.insert(canon) {
                    let mut legacy_cfg = SourceConfig::new(SourceKind::Addon);
                    legacy_cfg.id = "legacy-addon".to_owned();
                    legacy_cfg.base_url = normalized_url;
                    legacy_cfg.auth = config.addon_auth.clone();
                    addons.push(legacy_cfg);
                }
            }
        }

        let mut monochrome = SourceConfig::new(SourceKind::Monochrome);
        monochrome.enabled = config.enable_monochrome;

        let mut jiosaavn = SourceConfig::new(SourceKind::JioSaavn);
        jiosaavn.enabled = config.enable_jiosaavn;

        // Mirrors SourceRegistry.kt: YouTube cannot be disabled.
        let mut youtube = SourceConfig::new(SourceKind::YouTube);
        youtube.enabled = true;

        let mut all = addons;
        all.push(monochrome);
        all.push(jiosaavn);
        all.push(youtube);

        self.retain_valid_addon_cache(&all);
        if let Ok(mut guard) = self.configs.write() {
            *guard = all;
        }
        self.health_tick.fetch_add(1, Ordering::Relaxed);
    }

    pub fn to_provider_config(&self, monochrome_session: Option<String>) -> ProviderConfig {
        let all = self.configs();
        let addons: Vec<SourceConfig> = all
            .iter()
            .filter(|c| c.kind == SourceKind::Addon)
            .cloned()
            .collect();
        let first_enabled_addon = addons
            .iter()
            .find(|c| c.enabled && !c.base_url.trim().is_empty());
        let enable_monochrome = all
            .iter()
            .find(|c| c.kind == SourceKind::Monochrome)
            .map(|c| c.enabled)
            .unwrap_or(true);
        let enable_jiosaavn = all
            .iter()
            .find(|c| c.kind == SourceKind::JioSaavn)
            .map(|c| c.enabled)
            .unwrap_or(false);
        ProviderConfig {
            enable_jiosaavn,
            enable_monochrome,
            enable_youtube: true,
            addon_url: first_enabled_addon.map(|c| c.base_url.clone()),
            addon_auth: first_enabled_addon.and_then(|c| c.auth.clone()),
            monochrome_session,
            addons,
        }
    }

    pub fn configs(&self) -> Vec<SourceConfig> {
        self.configs
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn config(&self, id: &str) -> Option<SourceConfig> {
        self.configs
            .read()
            .ok()
            .and_then(|g| g.iter().find(|c| c.id == id).cloned())
    }

    pub fn health_tick(&self) -> u64 {
        self.health_tick.load(Ordering::Relaxed)
    }

    pub fn load_addons_json(json_str: &str) -> Vec<SourceConfig> {
        serde_json::from_str::<Vec<SourceConfig>>(json_str)
            .unwrap_or_default()
            .into_iter()
            .map(|mut cfg| {
                cfg.kind = SourceKind::Addon;
                if cfg.id.trim().is_empty() {
                    cfg.id = generate_source_id();
                }
                cfg.base_url = Self::normalize_stored_url(&cfg.base_url);
                cfg.custom_headers = cfg
                    .custom_headers
                    .into_iter()
                    .filter_map(|(k, v)| {
                        let tk = k.trim().to_owned();
                        let tv = v.trim().to_owned();
                        (!tk.is_empty() && !tv.is_empty()).then_some((tk, tv))
                    })
                    .collect();
                cfg
            })
            .collect()
    }

    pub fn save_addons_json(&self) -> String {
        let addons: Vec<SourceConfig> = self
            .configs()
            .into_iter()
            .filter(|c| c.kind == SourceKind::Addon)
            .collect();
        serde_json::to_string(&addons).unwrap_or_else(|_| "[]".to_owned())
    }

    fn addon_cache_key(cfg: &SourceConfig) -> String {
        let mut hdrs: Vec<(&String, &String)> = cfg.custom_headers.iter().collect();
        hdrs.sort_by(|a, b| a.0.cmp(b.0));
        let hdr_str: String = hdrs
            .into_iter()
            .map(|(k, v)| format!("{k}={v};"))
            .collect();
        let auth_str = serde_json::to_string(&cfg.auth).unwrap_or_default();
        format!(
            "{}|{}|{}|{}|{}|{}|{}",
            cfg.id,
            cfg.base_url,
            cfg.label,
            cfg.allow_downloads,
            cfg.check_valid_lossless,
            hdr_str,
            auth_str
        )
    }

    fn retain_valid_addon_cache(&self, all: &[SourceConfig]) {
        let valid_keys: HashSet<String> = all
            .iter()
            .filter(|c| c.kind == SourceKind::Addon && !c.base_url.trim().is_empty())
            .map(Self::addon_cache_key)
            .collect();
        if let Ok(mut map) = self.cached_addons.lock() {
            map.retain(|k, _| valid_keys.contains(k));
        }
    }

    fn addon_provider_for(&self, cfg: &SourceConfig) -> Arc<AddonProvider> {
        let key = Self::addon_cache_key(cfg);
        if let Ok(mut map) = self.cached_addons.lock() {
            if let Some(existing) = map.get(&key) {
                return Arc::clone(existing);
            }
            let created = Arc::new(AddonProvider::with_config(cfg));
            map.insert(key, Arc::clone(&created));
            return created;
        }
        Arc::new(AddonProvider::with_config(cfg))
    }

    pub fn normalize_stored_url(raw: &str) -> String {
        let trimmed = raw.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            return String::new();
        }
        let lower = trimmed.to_ascii_lowercase();
        if let Some(stripped) = lower
            .strip_suffix("/manifest.json")
            .map(|_| &trimmed[..trimmed.len() - "/manifest.json".len()])
        {
            stripped.trim_end_matches('/').to_owned()
        } else {
            trimmed.to_owned()
        }
    }

    /// Mirrors `SourceRegistry.canonicalUrl` in `SourceRegistry.kt`.
    pub fn canonical_url(raw: &str) -> String {
        let trimmed = Self::normalize_stored_url(raw);
        let Ok(parsed) = Url::parse(&trimmed) else {
            return trimmed.to_ascii_lowercase();
        };
        let scheme = parsed.scheme().to_ascii_lowercase();
        let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
        let default_port = if scheme == "https" { 443 } else { 80 };
        let port_part = match parsed.port() {
            Some(p) if p != default_port => format!(":{p}"),
            _ => String::new(),
        };
        let path = parsed.path().trim_end_matches('/');
        let query = parsed
            .query()
            .map(|q| format!("?{q}"))
            .unwrap_or_default();
        format!("{scheme}://{host}{port_part}{path}{query}").to_ascii_lowercase()
    }

    pub fn duplicate_of(&self, url: &str, except_id: Option<&str>) -> Option<SourceConfig> {
        let wanted = Self::canonical_url(url);
        if wanted.is_empty() {
            return None;
        }
        self.configs()
            .into_iter()
            .find(|c| except_id != Some(c.id.as_str()) && Self::canonical_url(&c.base_url) == wanted)
    }

    /// Adds a new addon at index 0 (highest priority) if its canonical URL is not already present.
    pub fn add(&self, mut config: SourceConfig) -> bool {
        config.kind = SourceKind::Addon;
        config.base_url = Self::normalize_stored_url(&config.base_url);
        if config.base_url.is_empty() {
            return false;
        }
        if config.id.trim().is_empty() {
            config.id = generate_source_id();
        }
        let target_canon = Self::canonical_url(&config.base_url);
        let Ok(mut guard) = self.configs.write() else {
            return false;
        };
        if guard
            .iter()
            .any(|c| c.kind == SourceKind::Addon && Self::canonical_url(&c.base_url) == target_canon)
        {
            return false;
        }
        guard.insert(0, config);
        let snapshot = guard.clone();
        drop(guard);
        self.retain_valid_addon_cache(&snapshot);
        self.health_tick.fetch_add(1, Ordering::Relaxed);
        true
    }

    pub fn add_addon(&self, base_url: &str, label: &str) -> bool {
        let mut cfg = SourceConfig::new(SourceKind::Addon);
        cfg.base_url = Self::normalize_stored_url(base_url);
        cfg.label = label.trim().to_owned();
        self.add(cfg)
    }

    pub fn update(&self, mut config: SourceConfig) -> bool {
        if config.kind == SourceKind::Addon {
            config.base_url = Self::normalize_stored_url(&config.base_url);
        }
        if config.kind == SourceKind::YouTube {
            config.enabled = true;
        }
        let Ok(mut guard) = self.configs.write() else {
            return false;
        };
        let Some(slot) = guard.iter_mut().find(|c| c.id == config.id) else {
            return false;
        };
        *slot = config;
        let snapshot = guard.clone();
        drop(guard);
        self.retain_valid_addon_cache(&snapshot);
        self.health_tick.fetch_add(1, Ordering::Relaxed);
        true
    }

    pub fn remove_addon(&self, id: &str) -> bool {
        let Ok(mut guard) = self.configs.write() else {
            return false;
        };
        let before = guard.len();
        guard.retain(|c| !(c.kind == SourceKind::Addon && c.id == id));
        if guard.len() == before {
            return false;
        }
        let snapshot = guard.clone();
        drop(guard);
        self.retain_valid_addon_cache(&snapshot);
        self.health_tick.fetch_add(1, Ordering::Relaxed);
        true
    }

    /// Mirrors `SourceRegistry.toggleSource` in `SourceRegistry.kt`: YouTube cannot be disabled.
    pub fn toggle_source(&self, id: &str, enabled: bool) {
        if id == "youtube" {
            return;
        }
        let Ok(mut guard) = self.configs.write() else {
            return;
        };
        if let Some(item) = guard.iter_mut().find(|c| c.id == id) {
            if item.kind == SourceKind::YouTube {
                return;
            }
            item.enabled = enabled;
            self.health_tick.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Mirrors `SourceRegistry.reorderAddons` in `SourceRegistry.kt`.
    pub fn reorder_addons(&self, ordered_ids: &[String]) {
        let Ok(mut guard) = self.configs.write() else {
            return;
        };
        let addons: Vec<SourceConfig> = guard
            .iter()
            .filter(|c| c.kind == SourceKind::Addon)
            .cloned()
            .collect();
        if addons.len() < 2 {
            return;
        }
        let builtins: Vec<SourceConfig> = guard
            .iter()
            .filter(|c| c.kind != SourceKind::Addon)
            .cloned()
            .collect();
        let by_id: HashMap<&str, &SourceConfig> =
            addons.iter().map(|c| (c.id.as_str(), c)).collect();
        let mut moved: Vec<SourceConfig> = ordered_ids
            .iter()
            .filter_map(|id| by_id.get(id.as_str()).map(|c| (*c).clone()))
            .collect();
        let moved_ids: HashSet<String> = moved.iter().map(|c| c.id.clone()).collect();
        for cfg in &addons {
            if !moved_ids.contains(&cfg.id) {
                moved.push(cfg.clone());
            }
        }
        let old_order: Vec<&str> = addons.iter().map(|c| c.id.as_str()).collect();
        let new_order: Vec<&str> = moved.iter().map(|c| c.id.as_str()).collect();
        if old_order == new_order {
            return;
        }
        moved.extend(builtins);
        *guard = moved;
        self.health_tick.fetch_add(1, Ordering::Relaxed);
    }

    pub fn current_runtime_health(&self, config: &SourceConfig) -> Option<SourceHealth> {
        if config.kind != SourceKind::Addon || config.base_url.trim().is_empty() || !config.enabled {
            return None;
        }
        let key = Self::addon_cache_key(config);
        self.cached_addons
            .lock()
            .ok()
            .and_then(|map| map.get(&key).and_then(|p| p.current_runtime_health()))
    }

    /// Mirrors `SourceRegistry.diagnoseConnectionError` in `SourceRegistry.kt`.
    pub fn diagnose_connection_error(error: &ProviderError) -> SourceHealth {
        let msg = error.to_string();
        let lower = msg.to_ascii_lowercase();
        let is_rejected = lower.contains("401")
            || lower.contains("403")
            || lower.contains("404")
            || lower.contains("rejected")
            || lower.contains("unauthorized")
            || lower.contains("forbidden")
            || lower.contains("https required")
            || lower.contains("invalid addon url");
        if is_rejected {
            SourceHealth::Rejected { reason: msg }
        } else {
            SourceHealth::Unreachable { reason: msg }
        }
    }

    /// Mirrors `SourceRegistry.capabilitiesFor` in `SourceRegistry.kt`.
    pub fn capabilities_for(
        &self,
        config: &SourceConfig,
        health: Option<&SourceHealth>,
        has_monochrome_session: bool,
    ) -> SourceCapabilities {
        match config.kind {
            SourceKind::YouTube | SourceKind::JioSaavn => SourceCapabilities {
                lossless: false,
                hi_res: false,
                dolby_atmos: false,
                downloads: config.allow_downloads,
                verified: true,
            },
            SourceKind::Monochrome => SourceCapabilities {
                lossless: true,
                hi_res: true,
                dolby_atmos: true,
                downloads: config.allow_downloads,
                verified: has_monochrome_session,
            },
            SourceKind::Addon => {
                let effective_health = health.cloned().or_else(|| self.current_runtime_health(config));
                let cached = if config.enabled && !config.base_url.trim().is_empty() {
                    let key = Self::addon_cache_key(config);
                    self.cached_addons
                        .lock()
                        .ok()
                        .and_then(|map| map.get(&key).cloned())
                } else {
                    None
                };
                if let Some(provider) = cached {
                    if provider.has_cached_manifest()
                        || effective_health.as_ref().is_some_and(SourceHealth::is_ok)
                    {
                        return provider.capabilities(effective_health.as_ref());
                    }
                }
                SourceCapabilities {
                    lossless: config.supports_lossless
                        || config.supports_hi_res
                        || config.check_valid_lossless,
                    hi_res: config.supports_hi_res,
                    dolby_atmos: config.supports_dolby_atmos,
                    downloads: config.allow_downloads,
                    verified: effective_health.as_ref().is_some_and(SourceHealth::is_ok),
                }
            }
        }
    }

    /// Mirrors `SourceRegistry.identify(url, existing)` in `SourceRegistry.kt`.
    pub async fn identify(
        url: &str,
        existing: Option<&SourceConfig>,
    ) -> Result<SourceConfig, String> {
        let normalized = Self::normalize_stored_url(url);
        if normalized.is_empty() {
            return Err("Addon URL cannot be empty".to_owned());
        }
        let mut cfg = existing
            .cloned()
            .unwrap_or_else(|| SourceConfig::new(SourceKind::Addon));
        cfg.kind = SourceKind::Addon;
        cfg.base_url = normalized.clone();

        let provider = AddonProvider::with_config(&cfg);
        provider.detect().await.map_err(|e| e.to_string())?;
        if let Some(manifest) = provider.latest_manifest().await {
            if cfg.label.trim().is_empty() {
                cfg.label = manifest.display_name().to_owned();
            }
            cfg.allow_downloads = manifest.downloads_allowed;
            cfg.check_valid_lossless = manifest.requires_lossless_output;
            cfg.supports_lossless = manifest.supports_lossless();
            cfg.supports_hi_res = manifest.supports_hi_res();
            cfg.supports_dolby_atmos = manifest.supports_dolby_atmos();
        }
        Ok(cfg)
    }

    /// Mirrors `SourceRegistry.probeCandidateWithCapabilities` in `SourceRegistry.kt`.
    pub async fn probe_candidate_with_capabilities(
        &self,
        config: &SourceConfig,
        deep_verify_stream: bool,
        has_monochrome_session: bool,
    ) -> (SourceHealth, SourceCapabilities) {
        if config.kind != SourceKind::Addon {
            let ok = SourceHealth::Ok {
                detail: Some(config.kind.label().to_owned()),
            };
            let caps = self.capabilities_for(config, Some(&ok), has_monochrome_session);
            return (ok, caps);
        }
        let is_saved = self
            .configs()
            .iter()
            .any(|c| c.id == config.id && Self::addon_cache_key(c) == Self::addon_cache_key(config));
        let provider = if is_saved && !config.base_url.trim().is_empty() {
            self.addon_provider_for(config)
        } else {
            Arc::new(AddonProvider::with_config(config))
        };
        let health = if deep_verify_stream {
            provider.verify_deep().await
        } else {
            <AddonProvider as MusicProvider>::health(provider.as_ref()).await
        };
        let caps = provider.capabilities(Some(&health));
        if is_saved && health.is_ok() {
            let manifest = provider.latest_manifest().await;
            if let Some(current_saved) = self.config(&config.id) {
                let mut updated = current_saved.clone();
                if updated.label.trim().is_empty() {
                    if let Some(ref m) = manifest {
                        updated.label = m.display_name().to_owned();
                    }
                }
                updated.allow_downloads = manifest
                    .as_ref()
                    .map(|m| m.downloads_allowed)
                    .unwrap_or(caps.downloads);
                updated.check_valid_lossless = manifest
                    .as_ref()
                    .map(|m| m.requires_lossless_output)
                    .unwrap_or(updated.check_valid_lossless);
                updated.supports_lossless = caps.lossless;
                updated.supports_hi_res = caps.hi_res;
                updated.supports_dolby_atmos = caps.dolby_atmos;
                if updated != current_saved {
                    self.update(updated);
                }
            }
        }
        (health, caps)
    }

    pub async fn probe_candidate(
        &self,
        config: &SourceConfig,
        deep_verify_stream: bool,
        has_monochrome_session: bool,
    ) -> SourceHealth {
        self.probe_candidate_with_capabilities(config, deep_verify_stream, has_monochrome_session)
            .await
            .0
    }

    /// Mirrors `SourceRegistry.probeCandidate(url: String)` in `SourceRegistry.kt`.
    pub async fn probe_candidate_url(
        &self,
        url: &str,
        has_monochrome_session: bool,
    ) -> (bool, String) {
        let detected = match Self::identify(url, None).await {
            Ok(cfg) => cfg,
            Err(err) => return (false, err),
        };
        let health = self
            .probe_candidate(&detected, true, has_monochrome_session)
            .await;
        match health {
            SourceHealth::Ok { detail } => match detail.filter(|d| !d.trim().is_empty()) {
                Some(d) => (true, format!("Connected · {d}")),
                None => (true, "Connected".to_owned()),
            },
            SourceHealth::Unreachable { reason } => (false, format!("Unreachable: {reason}")),
            SourceHealth::Rejected { reason } => (false, format!("Rejected: {reason}")),
        }
    }

    pub fn is_download_eligible(cfg: &SourceConfig) -> bool {
        cfg.enabled && cfg.allow_downloads
    }

    /// Active providers ordered Addon(s) > Monochrome > JioSaavn > YouTube (YouTube guaranteed).
    pub fn active_for_playback(
        &self,
        breaker: Arc<GlobalBotBreaker>,
        monochrome_session: Option<String>,
    ) -> Vec<Arc<dyn MusicProvider>> {
        self.active_sources(false, breaker, monochrome_session, true)
    }

    /// Active providers eligible for downloads (respecting `allow_downloads` & Monochrome download policy,
    /// with guaranteed YouTube fallback).
    pub fn active_for_downloads(
        &self,
        breaker: Arc<GlobalBotBreaker>,
        monochrome_session: Option<String>,
        allow_monochrome_downloads: bool,
    ) -> Vec<Arc<dyn MusicProvider>> {
        self.active_sources(true, breaker, monochrome_session, allow_monochrome_downloads)
    }

    fn active_sources(
        &self,
        for_downloads: bool,
        breaker: Arc<GlobalBotBreaker>,
        monochrome_session: Option<String>,
        allow_monochrome_downloads: bool,
    ) -> Vec<Arc<dyn MusicProvider>> {
        let all = self.configs();
        let mut sources: Vec<Arc<dyn MusicProvider>> = Vec::new();
        for cfg in &all {
            if !cfg.enabled {
                continue;
            }
            if for_downloads && !Self::is_download_eligible(cfg) {
                continue;
            }
            match cfg.kind {
                SourceKind::Addon => {
                    if !cfg.base_url.trim().is_empty() {
                        sources.push(self.addon_provider_for(cfg));
                    }
                }
                SourceKind::Monochrome => {
                    if !for_downloads || allow_monochrome_downloads {
                        sources.push(Arc::new(MonochromeProvider::new(
                            monochrome_session.clone(),
                        )));
                    }
                }
                SourceKind::JioSaavn => {
                    sources.push(Arc::new(JioSaavnProvider::default()));
                }
                SourceKind::YouTube => {
                    sources.push(Arc::new(YouTubeProvider::new(Arc::clone(&breaker))));
                }
            }
        }
        if !sources.iter().any(|s| s.kind() == SourceKind::YouTube) {
            sources.push(Arc::new(YouTubeProvider::new(breaker)));
        }
        sources
    }

    /// Mirrors `SourceRegistry.trackUri` in `SourceRegistry.kt`.
    pub fn track_uri(config_id: &str, track_id: &str) -> String {
        format!("obsidian://source?s={config_id}&t={track_id}")
    }

    /// Mirrors `SourceRegistry.trackKey` in `SourceRegistry.kt`.
    pub fn track_key(config_id: &str, track_id: &str) -> String {
        format!("{config_id}:{track_id}")
    }

    /// Mirrors `SourceRegistry.parseTrackKey` in `SourceRegistry.kt`.
    pub fn parse_track_key(key: &str) -> Option<(String, String)> {
        let colon = key.find(':')?;
        if colon == 0 || colon >= key.len() - 1 {
            return None;
        }
        Some((key[..colon].to_owned(), key[colon + 1..].to_owned()))
    }
}
