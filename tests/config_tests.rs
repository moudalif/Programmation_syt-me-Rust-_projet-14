use procguard::config::{Config, RestartPolicy};

#[test]
fn test_config_parsing() {
    let toml_str = r#"
[[processes]]
name = "test"
cmd = "echo"
restart = "always"

[processes.env]
KEY = "value"
"#;

    let config: Config = toml::from_str(toml_str).unwrap();
    assert_eq!(config.processes.len(), 1);
    assert_eq!(config.processes[0].name, "test");
    assert_eq!(config.processes[0].cmd, "echo");
    assert_eq!(config.processes[0].restart, RestartPolicy::Always);
    assert_eq!(
        config.processes[0].env.as_ref().and_then(|env| env.get("KEY")),
        Some(&"value".to_string())
    );
}

#[test]
fn test_restart_policy_serde() {
    for policy in &["always", "on-failure", "never"] {
        let toml = format!("[[processes]]\nname = 'p'\ncmd = 'c'\nrestart = '{}'", policy);
        let config: Config = toml::from_str(&toml).unwrap();
        let parsed = match config.processes[0].restart {
            RestartPolicy::Always => "always",
            RestartPolicy::OnFailure => "on-failure",
            RestartPolicy::Never => "never",
        };
        assert_eq!(parsed, *policy);
    }
}
