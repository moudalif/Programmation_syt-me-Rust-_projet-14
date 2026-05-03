use std::sync::Arc;
use anyhow::Result;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use crate::process_manager::ProcessManager;
use crate::supervisor::Supervisor;

#[cfg(unix)]
use tokio::net::{UnixListener, UnixStream};
#[cfg(windows)]
use tokio::net::{TcpListener, TcpStream};

pub struct ApiServer {
    #[cfg(unix)]
    listener: UnixListener,
    #[cfg(windows)]
    listener: TcpListener,
    process_manager: Arc<ProcessManager>,
    supervisor: Arc<tokio::sync::Mutex<Supervisor>>,
    config_path: String,
}

impl ApiServer {
    pub async fn new(
        socket_path: &str,
        process_manager: Arc<ProcessManager>,
        supervisor: Arc<tokio::sync::Mutex<Supervisor>>,
        config_path: String,
    ) -> Result<Self> {
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(socket_path);
        }

        #[cfg(unix)]
        let listener = UnixListener::bind(socket_path)?;
        #[cfg(windows)]
        let listener = TcpListener::bind(socket_path).await?;

        tracing::info!("Serveur API en ecoute sur {}", socket_path);

        Ok(Self {
            listener,
            process_manager,
            supervisor,
            config_path,
        })
    }

    pub async fn run(&self) -> Result<()> {
        loop {
            let (mut stream, _) = self.listener.accept().await?;
            let pm = self.process_manager.clone();
            let supervisor = self.supervisor.clone();
            let config_path = self.config_path.clone();

            tokio::spawn(async move {
                let _ = handle_connection(&mut stream, pm, supervisor, &config_path).await;
            });
        }
    }
}

#[cfg(unix)]
async fn handle_connection(
    stream: &mut UnixStream,
    process_manager: Arc<ProcessManager>,
    supervisor: Arc<tokio::sync::Mutex<Supervisor>>,
    config_path: &str,
) -> Result<()> {
    handle_connection_impl(stream, process_manager, supervisor, config_path).await
}

#[cfg(windows)]
async fn handle_connection(
    stream: &mut TcpStream,
    process_manager: Arc<ProcessManager>,
    supervisor: Arc<tokio::sync::Mutex<Supervisor>>,
    config_path: &str,
) -> Result<()> {
    handle_connection_impl(stream, process_manager, supervisor, config_path).await
}

async fn handle_connection_impl<S>(
    stream: &mut S,
    process_manager: Arc<ProcessManager>,
    supervisor: Arc<tokio::sync::Mutex<Supervisor>>,
    config_path: &str,
) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut buf = [0u8; 1024];
    let n = stream.read(&mut buf).await?;

    if n == 0 {
        return Ok(());
    }

    let command = String::from_utf8_lossy(&buf[..n]).trim().to_string();
    let response = process_command(command, process_manager, supervisor, config_path).await;

    stream.write_all(response.as_bytes()).await?;
    stream.flush().await?;

    Ok(())
}

async fn process_command(
    command: String,
    process_manager: Arc<ProcessManager>,
    supervisor: Arc<tokio::sync::Mutex<Supervisor>>,
    config_path: &str,
) -> String {
    let parts: Vec<&str> = command.split_whitespace().collect();
    if parts.is_empty() {
        return "erreur: commande vide\n".to_string();
    }

    match parts[0] {
        "list" => {
            let processes = process_manager.list_processes().await;
            let metrics = process_manager.all_metrics().await;
            let mut output = String::new();
            for proc in processes {
                let uptime = proc.uptime()
                    .map(|d| format!("{:?}", d))
                    .unwrap_or_else(|| "N/D".to_string());
                let (cpu, mem) = metrics
                    .get(&proc.name)
                    .copied()
                    .unwrap_or((0.0, 0));
                output.push_str(&format!(
                    "{}: {:?} (redemarrages: {}, uptime: {}, cpu: {:.1}%, memoire: {})\n",
                    proc.name,
                    proc.status,
                    proc.restart_count,
                    uptime,
                    cpu,
                    format_memory(mem)
                ));
            }
            output
        }
        "start" => {
            if parts.len() < 2 {
                return "erreur: start requiert un nom de processus\n".to_string();
            }
            match process_manager.start(parts[1]).await {
                Ok(_) => format!("demarre: {}\n", parts[1]),
                Err(e) => format!("erreur: {}\n", e),
            }
        }
        "stop" => {
            if parts.len() < 2 {
                return "erreur: stop requiert un nom de processus\n".to_string();
            }
            match process_manager.stop(parts[1]).await {
                Ok(_) => format!("arrete: {}\n", parts[1]),
                Err(e) => format!("erreur: {}\n", e),
            }
        }
        "restart" => {
            if parts.len() < 2 {
                return "erreur: restart requiert un nom de processus\n".to_string();
            }
            match process_manager.restart(parts[1]).await {
                Ok(_) => format!("redemarre: {}\n", parts[1]),
                Err(e) => format!("erreur: {}\n", e),
            }
        }
        "logs" => {
            if parts.len() < 2 {
                return "erreur: logs requiert un nom de processus\n".to_string();
            }
            // logs <name> [lines] [contains]
            let log_dir = process_manager.log_dir().to_string();
            let name = parts[1];
            let lines_to_show = parts.get(2).and_then(|s| s.parse().ok()).unwrap_or(50);
            let contains = parts.get(3).map(|s| s.to_lowercase());
            let stdout_path = format!("{}/{}.stdout.log", log_dir, name);
            let stderr_path = format!("{}/{}.stderr.log", log_dir, name);

            let mut output = String::new();
            output.push_str(&format!("=== {} sortie standard ===\n", name));

            if let Ok(content) = std::fs::read_to_string(&stdout_path) {
                let lines: Vec<&str> = content.lines().collect();
                let start = lines.len().saturating_sub(lines_to_show);
                for line in &lines[start..] {
                    if let Some(filter) = &contains {
                        if !line.to_lowercase().contains(filter) {
                            continue;
                        }
                    }
                    output.push_str(line);
                    output.push('\n');
                }
            }

            output.push_str(&format!("=== {} sortie erreur ===\n", name));
            if let Ok(content) = std::fs::read_to_string(&stderr_path) {
                let lines: Vec<&str> = content.lines().collect();
                let start = lines.len().saturating_sub(lines_to_show);
                for line in &lines[start..] {
                    if let Some(filter) = &contains {
                        if !line.to_lowercase().contains(filter) {
                            continue;
                        }
                    }
                    output.push_str(line);
                    output.push('\n');
                }
            }

            output
        }
        "status" => {
            if parts.len() < 2 {
                return "erreur: status requiert un nom de processus\n".to_string();
            }
            let status = process_manager.get_status(parts[1]).await;
            match status {
                Some(s) => {
                    let (cpu, mem) = process_manager.metrics_for(parts[1]).await.unwrap_or((0.0, 0));
                    format!("{}: {:?} (cpu: {:.1}%, memoire: {})\n", parts[1], s, cpu, format_memory(mem))
                }
                None => format!("processus {} introuvable\n", parts[1]),
            }
        }
        "snapshot" => {
            let processes = process_manager.list_processes().await;
            let metrics = process_manager.all_metrics().await;
            let mut out = String::new();
            for proc in processes {
                let (cpu, mem) = metrics.get(&proc.name).copied().unwrap_or((0.0, 0));
                let uptime_secs = proc.uptime().map(|d| d.as_secs()).unwrap_or(0);
                out.push_str(&format!(
                    "{}\t{:?}\t{}\t{}\t{:.1}\t{}\n",
                    proc.name, proc.status, proc.restart_count, uptime_secs, cpu, mem
                ));
            }
            out
        }
        "reload" => {
            match crate::config::Config::from_file(config_path) {
                Ok(config) => {
                    process_manager.load_config(&config).await;
                    match tokio::time::timeout(
                        std::time::Duration::from_millis(300),
                        supervisor.lock(),
                    )
                    .await
                    {
                        Ok(mut sup) => {
                            sup.reload_config(config).await;
                            "configuration rechargee\n".to_string()
                        }
                        Err(_) => {
                            "configuration rechargee (definitions seulement, superviseur occupe)\n"
                                .to_string()
                        }
                    }
                }
                Err(e) => format!("erreur: echec du rechargement de config: {}\n", e),
            }
        }
        "help" => {
            "Commandes disponibles:\n\
            list - liste tous les processus\n\
            start <name> - demarre un processus\n\
            stop <name> - arrete un processus\n\
            restart <name> - redemarre un processus\n\
            status <name> - affiche l'etat d'un processus\n\
            logs <name> [lines] [contains] - affiche et filtre les logs\n\
            snapshot - export machine-readable de l'etat\n\
            reload - recharge la configuration depuis le fichier\n\
            help - affiche cette aide\n\n".to_string()
        }
        _ => format!("erreur: commande inconnue '{}'\n", parts[0]),
    }
}

fn format_memory(bytes: u64) -> String {
    let mib = bytes as f64 / (1024.0 * 1024.0);
    format!("{:.2} MiB", mib)
}
