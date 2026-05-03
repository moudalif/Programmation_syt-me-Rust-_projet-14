use clap::{CommandFactory, Parser, Subcommand};
use std::sync::Arc;
use tokio::sync::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
#[cfg(unix)]
use tokio::net::UnixStream;
#[cfg(windows)]
use tokio::net::TcpStream;

mod config;
mod logger;
mod process_manager;
mod supervisor;
mod api;
mod dashboard;

use config::Config;
use process_manager::ProcessManager;
use supervisor::Supervisor;
use api::ApiServer;
use dashboard::Dashboard;

#[derive(Parser)]
#[command(name = "procguard")]
#[command(about = "Superviseur de processus minimaliste", long_about = None)]
struct Cli {
    #[arg(short, long, default_value = "config.toml", help = "Chemin du fichier de configuration")]
    config: String,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Demarre le daemon superviseur
    Start,
    /// Affiche le dashboard interactif
    Dashboard,
    /// Envoie une commande au daemon en cours
    Control {
        /// Commande a executer
        #[arg(required = true)]
        command: Vec<String>,
    },
}

async fn run_supervisor(config_path: &str) -> Result<(), anyhow::Error> {
    tracing::info!("Chargement de la configuration depuis {}", config_path);
    let config = Config::from_file(config_path)?;

    let log_dir = config.global.log_dir.clone().unwrap_or_else(|| "logs".to_string());
    let max_log_size = config.global.max_log_size.unwrap_or(10 * 1024 * 1024);
    let max_log_files = config.global.max_log_files.unwrap_or(5);
    let process_manager = Arc::new(ProcessManager::new(log_dir.clone(), max_log_size, max_log_files)?);
    process_manager.load_config(&config).await;

    let sup_mutex = Arc::new(Mutex::new(Supervisor::new(config.clone(), process_manager.clone())));
    let sup_for_api = sup_mutex.clone();

    // Start supervisor
    {
        let mut supervisor = sup_mutex.lock().await;
        supervisor.start().await?;
    }

    // Start API server in background
    let socket_path = config.default_ipc_endpoint();
    let api_server = ApiServer::new(&socket_path, process_manager.clone(), sup_mutex, config_path.to_string()).await?;

    tokio::spawn(async move {
        if let Err(e) = api_server.run().await {
            tracing::error!("Erreur serveur API: {}", e);
        }
    });

    // Run supervisor monitor loop
    let mut supervisor = sup_for_api.lock().await;
    supervisor.monitor().await?;

    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), anyhow::Error> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let cli = Cli::parse();

    match cli.command {
        Some(Commands::Start) => {
            run_supervisor(&cli.config).await?;
        }
        Some(Commands::Dashboard) => {
            let config = Config::from_file(&cli.config)?;
            let endpoint = config.default_ipc_endpoint();
            let mut dashboard = Dashboard::new(endpoint);
            dashboard.run().await?;
        }
        Some(Commands::Control { command }) => {
            let config = Config::from_file(&cli.config)?;
            let socket_path = config.default_ipc_endpoint();
            let cmd_str = command.join(" ");

            #[cfg(unix)]
            {
                let mut stream = UnixStream::connect(&socket_path).await?;
                stream.write_all(cmd_str.as_bytes()).await?;
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await?;
                print!("{}", String::from_utf8_lossy(&buf[..n]));
            }

            #[cfg(windows)]
            {
                let mut stream = TcpStream::connect(&socket_path).await?;
                stream.write_all(cmd_str.as_bytes()).await?;
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await?;
                print!("{}", String::from_utf8_lossy(&buf[..n]));
            }
        }
        None => {
            // No subcommand, show help
            println!("{}", Cli::command().render_help());
        }
    }

    Ok(())
}
