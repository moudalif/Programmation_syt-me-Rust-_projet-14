use procguard::process_manager::ProcessManager;
use procguard::config::{Config, ProcessConfig, RestartPolicy};

#[tokio::test]
async fn test_process_manager_new() {
    let pm = ProcessManager::new("logs".to_string(), 1024 * 1024, 3).unwrap();
    let processes = pm.list_processes().await;
    assert_eq!(processes.len(), 0);
}

#[tokio::test]
async fn test_process_manager_add_and_start() {
    let pm = ProcessManager::new("logs".to_string(), 1024 * 1024, 3).unwrap();

    let proc_config = ProcessConfig {
        name: "test".to_string(),
        cmd: "echo".to_string(),
        args: Some(vec!["hello".to_string()]),
        cwd: None,
        env: None,
        restart: RestartPolicy::Always,
        start_retries: None,
        stop_timeout: None,
        stdout_logfile: None,
        stderr_logfile: None,
        max_memory_kb: None,
        max_cpu_percent: None,
    };

    let config = Config {
        processes: vec![proc_config],
        global: Default::default(),
    };
    pm.load_config(&config).await;
    let _ = pm.start("test").await;
    let status = pm.get_status("test").await;
    assert!(status.is_some());
}
