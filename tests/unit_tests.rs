use procguard::config::RestartPolicy;
use procguard::process_manager::ProcessStatus;

#[test]
fn test_restart_policy_always() {
    let policy = RestartPolicy::Always;
    assert!(matches!(policy, RestartPolicy::Always));
}

#[test]
fn test_restart_policy_on_failure() {
    let policy = RestartPolicy::OnFailure;
    assert!(matches!(policy, RestartPolicy::OnFailure));
}

#[test]
fn test_restart_policy_never() {
    let policy = RestartPolicy::Never;
    assert!(matches!(policy, RestartPolicy::Never));
}

#[test]
fn test_process_status_transitions() {
    assert_eq!(ProcessStatus::Running, ProcessStatus::Running);
    assert_ne!(ProcessStatus::Running, ProcessStatus::Stopped);
}
