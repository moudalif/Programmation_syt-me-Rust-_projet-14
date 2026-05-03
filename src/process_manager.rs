use std::collections::{HashMap, HashSet};
use std::process::Stdio;
use std::sync::Arc;
use anyhow::Result;
use sysinfo::{Pid, System};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{RwLock, Mutex};
use crate::logger::LogCollector;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessStatus {
    Running,
    Stopped,
    Crashed,
}

#[derive(Debug, Clone)]
pub struct ManagedProcess {
    pub name: String,
    pub config: crate::config::ProcessConfig,
    pub status: ProcessStatus,
    pub pid: Option<u32>,
    pub start_time: Option<std::time::Instant>,
    pub restart_count: u32,
    pub last_exit_code: Option<i32>,
}

impl ManagedProcess {
    pub fn new(config: crate::config::ProcessConfig) -> Self {
        Self {
            name: config.name.clone(),
            config,
            status: ProcessStatus::Stopped,
            pid: None,
            start_time: None,
            restart_count: 0,
            last_exit_code: None,
        }
    }

    pub fn uptime(&self) -> Option<std::time::Duration> {
        self.start_time.map(|t| t.elapsed())
    }
}

pub struct ProcessManager {
    processes: Arc<RwLock<HashMap<String, ManagedProcess>>>,
    log_collector: Arc<Mutex<LogCollector>>,
    log_dir: String,
    system: Arc<Mutex<System>>,
}

impl ProcessManager {
    pub fn new(log_dir: String, max_log_size: u64, max_log_files: usize) -> Result<Self, anyhow::Error> {
        let log_collector = Arc::new(Mutex::new(LogCollector::new(&log_dir, max_log_size, max_log_files)));
        Ok(Self {
            processes: Arc::new(RwLock::new(HashMap::new())),
            log_collector,
            log_dir,
            system: Arc::new(Mutex::new(System::new_all())),
        })
    }

    pub async fn load_config(&self, config: &crate::config::Config) {
        let new_names: HashSet<String> = config.processes.iter().map(|p| p.name.clone()).collect();

        let mut processes = self.processes.write().await;
        // Supprime les définitions retirées de la configuration.
        // La coupe “propre” est gérée côté Supervisor::reload_config (il stoppe d’abord les process supprimés).
        processes.retain(|name, _| new_names.contains(name));

        for proc_config in &config.processes {
            if let Some(existing) = processes.get_mut(&proc_config.name) {
                existing.config = proc_config.clone();
            } else {
                let managed = ManagedProcess::new(proc_config.clone());
                processes.insert(proc_config.name.clone(), managed);
            }
        }
    }

    pub async fn start(&self, name: &str) -> Result<(), anyhow::Error> {
        let mut processes = self.processes.write().await;
        if let Some(proc) = processes.get_mut(name) {
            if proc.status == ProcessStatus::Running {
                return Ok(());
            }

            let mut cmd = Command::new(&proc.config.cmd);
            if let Some(args) = &proc.config.args {
                cmd.args(args);
            }
            if let Some(cwd) = &proc.config.cwd {
                cmd.current_dir(cwd);
            }
            if let Some(env_vars) = &proc.config.env {
                for (k, v) in env_vars {
                    cmd.env(k, v);
                }
            }

            let mut child = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;

            let pid = child.id();
            proc.pid = pid;
            proc.status = ProcessStatus::Running;
            proc.start_time = Some(std::time::Instant::now());
            proc.restart_count += 1;

            let stdout = child.stdout.take().unwrap();
            let stderr = child.stderr.take().unwrap();
            let logger = self.log_collector.clone();
            let name_stdout = proc.name.clone();
            let name_stderr = proc.name.clone();

            let logger_stdout = logger.clone();
            let logger_stderr = logger;

            tokio::spawn(async move {
                Self::read_output(stdout, false, name_stdout, logger_stdout).await;
            });
            tokio::spawn(async move {
                Self::read_output(stderr, true, name_stderr, logger_stderr).await;
            });

            let processes_clone = self.processes.clone();
            let name_for_wait = name.to_string();
            tokio::spawn(async move {
                let status = child.wait().await;
                let mut procs = processes_clone.write().await;
                if let Some(proc) = procs.get_mut(&name_for_wait) {
                    match status {
                        Ok(exit_status) => {
                            proc.last_exit_code = exit_status.code();
                            proc.status = if exit_status.success() {
                                ProcessStatus::Stopped
                            } else {
                                ProcessStatus::Crashed
                            };
                            proc.pid = None;
                            proc.start_time = None;
                        }
                        Err(_) => {
                            proc.status = ProcessStatus::Crashed;
                            proc.pid = None;
                            proc.start_time = None;
                        }
                    }
                }
            });

            Ok(())
        } else {
            Err(anyhow::anyhow!("process {} not found", name))
        }
    }

    async fn read_output(
        mut reader: impl tokio::io::AsyncRead + Unpin + Send,
        is_stderr: bool,
        name: String,
        logger: Arc<Mutex<LogCollector>>,
    ) {
        let mut buf_reader = BufReader::new(&mut reader);
        let mut line = String::new();
        while let Ok(n) = buf_reader.read_line(&mut line).await {
            if n == 0 {
                break;
            }
            let log_line = line.clone();
            let logger_guard = logger.lock().await;
            if is_stderr {
                let _ = logger_guard.log_stderr(&name, log_line.as_bytes());
            } else {
                let _ = logger_guard.log_stdout(&name, log_line.as_bytes());
            }
            line.clear();
        }
    }

    pub async fn stop(&self, name: &str) -> Result<(), anyhow::Error> {
        let (pid, stop_timeout_ms) = {
            let processes = self.processes.read().await;
            if let Some(proc) = processes.get(name) {
                (proc.pid, proc.config.stop_timeout.unwrap_or(5000))
            } else {
                return Err(anyhow::anyhow!("process {} not found", name));
            }
        };

        if let Some(pid) = pid {
            #[cfg(unix)]
            {
                use nix::sys::signal::{kill, Signal};
                use nix::unistd::Pid as UnixPid;
                let _ = kill(UnixPid::from_raw(pid as i32), Signal::SIGTERM);
                tokio::time::sleep(std::time::Duration::from_millis(stop_timeout_ms)).await;
                if self.is_pid_running(pid).await {
                    let _ = kill(UnixPid::from_raw(pid as i32), Signal::SIGKILL);
                }
            }

            #[cfg(windows)]
            {
                let _ = stop_timeout_ms;
                let _ = Command::new("taskkill")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .spawn()?
                    .wait()
                    .await;
            }
        }

        let mut processes = self.processes.write().await;
        if let Some(proc) = processes.get_mut(name) {
            proc.status = ProcessStatus::Stopped;
            proc.pid = None;
            proc.start_time = None;
        }

        Ok(())
    }

    /// Marque un processus comme crashé (sans tenter de le tuer).
    /// Utile quand on détecte qu'il n'est plus vivant via un check externe.
    pub async fn mark_crashed(&self, name: &str) -> Result<(), anyhow::Error> {
        let mut processes = self.processes.write().await;
        if let Some(proc) = processes.get_mut(name) {
            proc.status = ProcessStatus::Crashed;
            proc.pid = None;
            proc.start_time = None;
            Ok(())
        } else {
            Err(anyhow::anyhow!("process {} not found", name))
        }
    }

    #[cfg(unix)]
    pub async fn is_pid_running(&self, pid: u32) -> bool {
        let mut system = self.system.lock().await;
        system.refresh_processes();
        system.process(Pid::from_u32(pid)).is_some()
    }

    pub async fn metrics_for(&self, name: &str) -> Option<(f32, u64)> {
        let pid = {
            let processes = self.processes.read().await;
            processes.get(name)?.pid
        }?;

        let mut system = self.system.lock().await;
        system.refresh_processes();
        let process = system.process(Pid::from_u32(pid))?;
        Some((process.cpu_usage(), process.memory()))
    }

    pub async fn all_metrics(&self) -> HashMap<String, (f32, u64)> {
        let process_names: Vec<String> = {
            let processes = self.processes.read().await;
            processes.keys().cloned().collect()
        };

        let mut out = HashMap::new();
        for name in process_names {
            if let Some(metrics) = self.metrics_for(&name).await {
                out.insert(name, metrics);
            }
        }
        out
    }

    pub async fn restart(&self, name: &str) -> Result<(), anyhow::Error> {
        self.stop(name).await?;
        self.start(name).await
    }

    pub async fn get_status(&self, name: &str) -> Option<ProcessStatus> {
        let processes = self.processes.read().await;
        processes.get(name).map(|p| p.status)
    }

    pub async fn list_processes(&self) -> Vec<ManagedProcess> {
        let processes = self.processes.read().await;
        processes.values().cloned().collect()
    }

    pub fn log_dir(&self) -> &str {
        &self.log_dir
    }
}
