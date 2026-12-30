use crate::safety::{is_protected_process, normalize_process_name, PriorityLevel};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Process '{0}' is protected by system safety guardrails")]
    ProtectedProcess(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProcessRule {
    pub process_name: String,
    #[serde(default)]
    pub affinity_mask: Option<u64>,
    #[serde(default)]
    pub priority: Option<PriorityLevel>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_true")]
    pub enforce_enabled: bool,
    #[serde(default = "default_interval_ms")]
    pub poll_interval_ms: u64,
    #[serde(default)]
    pub rules: Vec<ProcessRule>,
}

fn default_interval_ms() -> u64 {
    3000
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            enforce_enabled: true,
            poll_interval_ms: default_interval_ms(),
            rules: Vec::new(),
        }
    }
}

pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    /// Default config path in `%LOCALAPPDATA%\ProcessZenForge\config.json` (writable without admin privileges).
    pub fn default_service_path() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("ProcessZenForge").join("config.json")
    }

    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<AppConfig, ConfigError> {
        if !self.path.exists() {
            return Ok(AppConfig::default());
        }
        let raw = fs::read_to_string(&self.path)?;
        if raw.trim().is_empty() {
            return Ok(AppConfig::default());
        }
        let mut cfg: AppConfig = serde_json::from_str(&raw)?;
        // Strip any protected processes that might have been manually edited into the JSON.
        cfg.rules
            .retain(|r| !is_protected_process(None, &r.process_name, None));
        Ok(cfg)
    }

    pub fn save(&self, cfg: &AppConfig) -> Result<(), ConfigError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp_path = self.path.with_extension("json.tmp");
        let json = serde_json::to_string_pretty(cfg)?;
        fs::write(&tmp_path, json)?;
        fs::rename(&tmp_path, &self.path)?;
        Ok(())
    }

    pub fn upsert_rule(
        &self,
        process_name: &str,
        affinity_mask: Option<u64>,
        priority: Option<PriorityLevel>,
    ) -> Result<AppConfig, ConfigError> {
        let clean_name = normalize_process_name(process_name);
        if is_protected_process(None, &clean_name, None) {
            return Err(ConfigError::ProtectedProcess(clean_name));
        }

        let mut cfg = self.load()?;
        if let Some(existing) = cfg
            .rules
            .iter_mut()
            .find(|r| r.process_name.eq_ignore_ascii_case(&clean_name))
        {
            if let Some(mask) = affinity_mask {
                existing.affinity_mask = if mask > 0 { Some(mask) } else { None };
            }
            if let Some(prio) = priority {
                existing.priority = Some(prio);
            }
            existing.enabled = true;
        } else {
            cfg.rules.push(ProcessRule {
                process_name: clean_name,
                affinity_mask: affinity_mask.filter(|&m| m > 0),
                priority,
                enabled: true,
            });
        }

        self.save(&cfg)?;
        Ok(cfg)
    }

    pub fn remove_rule(&self, process_name: &str) -> Result<AppConfig, ConfigError> {
        let clean_name = normalize_process_name(process_name);
        let mut cfg = self.load()?;
        cfg.rules
            .retain(|r| !r.process_name.eq_ignore_ascii_case(&clean_name));
        self.save(&cfg)?;
        Ok(cfg)
    }
}
