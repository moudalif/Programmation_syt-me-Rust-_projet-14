use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};
use crate::config::{Config, RestartPolicy};
use crate::process_manager::{ProcessManager, ProcessStatus};
use tracing::{info, warn, error};
#[cfg(unix)]
use nix::libc;

pub struct Supervisor {
    process_manager: Arc<ProcessManager>,
    restart_backoff: HashMap<String, (u32, Instant)>,
    // (fail_count, last_failure_time, restart_count_at_last_crash)
    // On utilise restart_count pour éviter de “sur-compter” un même crash
    // quand le process reste en état Crashed pendant le backoff.
    circuit_breakers: HashMap<String, (u32, Instant, u32)>,
    backoff_max: Duration,
    circuit_breaker_window: Duration,
    config: Config,
}

impl Supervisor {
    pub fn new(config: Config, process_manager: Arc<ProcessManager>) -> Self {
        let backoff_max = config.global.backoff_max
            .unwrap_or_else(|| Duration::from_secs(60));
        let circuit_breaker_window = config
            .global
            .circuit_breaker_window
            .unwrap_or_else(|| Duration::from_secs(30));
        Self {
            process_manager,
            restart_backoff: HashMap::new(),
            circuit_breakers: HashMap::new(),
            backoff_max,
            circuit_breaker_window,
            config,
        }
    }

    pub async fn start(&mut self) -> Result<(), anyhow::Error> {
        let processes = self.process_manager.list_processes().await;
        for proc in processes {
            let policy = &proc.config.restart;
            if matches!(policy, RestartPolicy::Always | RestartPolicy::OnFailure) {
                let _ = self.process_manager.start(&proc.name).await;
            }
        }
        Ok(())
    }

    pub async fn monitor(&mut self) -> Result<(), anyhow::Error> {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let processes = self.process_manager.list_processes().await;
            for proc in processes {
                self.check_process(proc).await?;
            }
        }
    }

    fn record_crash(&mut self, name: &str, restart_count: u32) {
        match self.circuit_breakers.get_mut(name) {
            Some((fail_count, last_failure, last_restart_count_at_crash)) => {
                // Ne compte qu'une fois par “instance” de démarrage.
                if *last_restart_count_at_crash != restart_count {
                    *fail_count += 1;
                    *last_failure = Instant::now();
                    *last_restart_count_at_crash = restart_count;
                }
            }
            None => {
                self.circuit_breakers.insert(
                    name.to_string(),
                    (1, Instant::now(), restart_count),
                );
            }
        }
    }

    async fn check_process(
        &mut self,
        proc: crate::process_manager::ManagedProcess,
    ) -> Result<(), anyhow::Error> {
        let name = &proc.name;
        match proc.status {
            ProcessStatus::Running => {
                let still_alive = self.check_if_alive(proc.pid);
                if !still_alive {
                    self.handle_crash(name, proc.restart_count).await?;
                    return Ok(()); // le processus est marqué Crashed, le restart se fera via la branche Crashed
                }

                if let Some((cpu, mem_kb)) = self.process_manager.metrics_for(name).await {
                    if let Some(max_mem) = proc.config.max_memory_kb {
                        if mem_kb > max_mem {
                            warn!(
                                "process {} exceeds memory limit: {} KB > {} KB",
                                name, mem_kb, max_mem
                            );
                            self.handle_crash(name, proc.restart_count).await?;
                            return Ok(());
                        }
                    }

                    if let Some(max_cpu) = proc.config.max_cpu_percent {
                        if cpu > max_cpu {
                            warn!(
                                "process {} exceeds cpu limit: {:.1}% > {:.1}%",
                                name, cpu, max_cpu
                            );
                            self.handle_crash(name, proc.restart_count).await?;
                            return Ok(());
                        }
                    }
                }
            }
            ProcessStatus::Crashed => {
                self.record_crash(name, proc.restart_count);
                if self.should_restart(name, &proc.config.restart) {
                    self.attempt_restart(name).await?;
                }
            }
            ProcessStatus::Stopped => {
                // “on-failure” ne redémarre que sur crash.
                // “always” redémarre même si arrêté volontairement.
                if matches!(proc.config.restart, RestartPolicy::Always) {
                    self.attempt_restart(name).await?;
                }
            }
        }
        Ok(())
    }

    fn should_restart(&self, name: &str, policy: &RestartPolicy) -> bool {
        match policy {
            RestartPolicy::Always => true,
            RestartPolicy::OnFailure => {
                let breaker = self.circuit_breakers.get(name);
                if let Some((fail_count, last_failure, _)) = breaker {
                    let retries = self
                        .config
                        .processes
                        .iter()
                        .find(|p| p.name == name)
                        .and_then(|p| p.start_retries)
                        .unwrap_or(5);

                    if *fail_count >= retries
                        && last_failure.elapsed() < self.circuit_breaker_window
                    {
                        warn!(
                            "circuit breaker open for {} ({} failures in window)",
                            name, fail_count
                        );
                        return false;
                    }

                    if last_failure.elapsed() > self.circuit_breaker_window {
                        return true;
                    }
                    false
                } else {
                    true
                }
            }
            RestartPolicy::Never => false,
        }
    }

    async fn attempt_restart(&mut self, name: &str) -> Result<(), anyhow::Error> {
        let now = Instant::now();
        
        // Check backoff without holding mutable borrow
        let (should_wait, backoff_duration) = {
            if let Some((attempt, last_attempt)) = self.restart_backoff.get(name) {
                if *attempt > 0 {
                    let elapsed = now.duration_since(*last_attempt);
                    let backoff = self.calculate_backoff(*attempt);
                    if elapsed < backoff {
                        (true, backoff - elapsed)
                    } else {
                        (false, Duration::ZERO)
                    }
                } else {
                    (false, Duration::ZERO)
                }
            } else {
                (false, Duration::ZERO)
            }
        };

        if should_wait {
            info!("process {} in backoff, waiting {:?}", name, backoff_duration);
            return Ok(());
        }

        // Now update the backoff state with mutable borrow
        let attempt_num = {
            let entry = self.restart_backoff.entry(name.to_string()).or_insert((0, now));
            entry.0 += 1;
            entry.1 = now;
            entry.0
        };

        info!("attempting restart {} (attempt #{})", name, attempt_num);
        match self.process_manager.start(name).await {
            Ok(_) => {
                self.circuit_breakers.remove(name);
                // Un redémarrage réussi “réinitialise” la progression backoff.
                self.restart_backoff.remove(name);
                Ok(())
            }
            Err(e) => {
                error!("failed to restart {}: {}", name, e);
                Err(e)
            }
        }
    }

    fn calculate_backoff(&self, attempt: u32) -> Duration {
        let base = 1000;
        let exponential = base * 2u64.pow(attempt.min(10));
        let jitter = rand::random::<u64>() % 1000;
        let backoff = exponential + jitter;
        Duration::from_millis(backoff.min(self.backoff_max.as_millis() as u64))
    }

    fn check_if_alive(&self, pid: Option<u32>) -> bool {
        if let Some(pid) = pid {
            #[cfg(unix)]
            {
                unsafe { libc::kill(pid as i32, 0) == 0 }
            }
            #[cfg(windows)]
            {
                let _ = pid;
                true
            }
        } else {
            false
        }
    }

    pub async fn handle_crash(&mut self, name: &str, restart_count: u32) -> Result<(), anyhow::Error> {
        warn!("process {} crashed", name);
        self.record_crash(name, restart_count);
        // Important : on marque “Crashed” au lieu de “Stopped” pour que le restart
        // dépende bien de la politique (on-failure => uniquement sur crash).
        let _ = self.process_manager.mark_crashed(name).await;
        Ok(())
    }

    pub async fn reload_config(&mut self, new_config: Config) {
        let current_names: HashSet<String> = self
            .process_manager
            .list_processes()
            .await
            .into_iter()
            .map(|p| p.name)
            .collect();

        let new_names: HashSet<String> = new_config
            .processes
            .iter()
            .map(|p| p.name.clone())
            .collect();

        let removed: Vec<String> = current_names
            .difference(&new_names)
            .cloned()
            .collect();

        // Stoppe d'abord les process retirés afin d'éviter qu'ils tournent encore pendant le reload.
        for name in removed {
            let _ = self.process_manager.stop(&name).await;
            self.restart_backoff.remove(&name);
            self.circuit_breakers.remove(&name);
        }

        self.config = new_config;
        self.process_manager.load_config(&self.config).await;

        // (Re)démarre uniquement ce qui doit l'être (restart=always) et n'est pas déjà Running.
        for proc in self.process_manager.list_processes().await {
            if matches!(proc.config.restart, RestartPolicy::Always)
                && proc.status != ProcessStatus::Running
            {
                let _ = self.process_manager.start(&proc.name).await;
            }
        }
    }
}
