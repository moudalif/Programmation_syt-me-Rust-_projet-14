use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct ProcessConfig {
    pub name: String,
    pub cmd: String,
    pub args: Option<Vec<String>>,
    pub cwd: Option<PathBuf>,
    pub env: Option<HashMap<String, String>>,
    pub restart: RestartPolicy,
    pub start_retries: Option<u32>,
    pub stop_timeout: Option<u64>,
    pub stdout_logfile: Option<String>,
    pub stderr_logfile: Option<String>,
    pub max_memory_kb: Option<u64>,
    pub max_cpu_percent: Option<f32>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub enum RestartPolicy {
    #[serde(rename = "always")]
    Always,
    #[serde(rename = "on-failure")]
    OnFailure,
    #[serde(rename = "never")]
    Never,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct Config {
    #[serde(default)]
    pub processes: Vec<ProcessConfig>,
    #[serde(default)]
    pub global: GlobalConfig,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct GlobalConfig {
    pub log_dir: Option<String>,
    pub socket_path: Option<String>,
    pub tcp_address: Option<String>,
    pub max_log_size: Option<u64>,
    pub max_log_files: Option<usize>,
    #[serde(with = "humantime_serde")]
    pub backoff_max: Option<Duration>,
    /// Fenêtre (M) utilisée par le circuit breaker pour décider de “ne plus insister”.
    /// Ex: si un process échoue N fois dans cette fenêtre, on bloque les redémarrages pendant un temps.
    #[serde(with = "humantime_serde")]
    pub circuit_breaker_window: Option<Duration>,
    #[serde(with = "humantime_serde")]
    pub health_check_interval: Option<Duration>,
}

impl Config {
    pub fn from_file(path: &str) -> anyhow::Result<Self> {
        let content = std::fs::read_to_string(path)?;
        let config: Config = toml::from_str(&content)?;
        Ok(config)
    }

    pub fn default_ipc_endpoint(&self) -> String {
        #[cfg(unix)]
        {
            self.global
                .socket_path
                .clone()
                .unwrap_or_else(|| "/tmp/procguard.sock".to_string())
        }
        #[cfg(windows)]
        {
            self.global
                .tcp_address
                .clone()
                .unwrap_or_else(|| "127.0.0.1:7878".to_string())
        }
    }
}

mod humantime_serde {
    use super::Duration;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(duration: &Option<Duration>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match duration {
            Some(d) => {
                let s = humantime::format_duration(*d).to_string();
                serializer.serialize_some(&s)
            }
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<Duration>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let opt: Option<String> = Option::deserialize(deserializer)?;
        match opt {
            Some(s) => {
                let d = humantime::parse_duration(&s).map_err(serde::de::Error::custom)?;
                Ok(Some(d))
            }
            None => Ok(None),
        }
    }
}
