use super::should_report_activity;

#[test]
fn interactive_workspace_commands_report_activity() {
    assert!(should_report_activity("team-a", false, true, |_| false));
}

#[test]
fn explicit_tokens_and_machine_commands_do_not_report_activity() {
    assert!(!should_report_activity("", false, true, |_| false));
    assert!(!should_report_activity("team-a", true, true, |_| false));
    assert!(!should_report_activity("team-a", false, false, |_| false));
}

#[test]
fn runners_do_not_report_even_with_a_terminal_and_saved_credentials() {
    for marker in [
        "NRZ_RUNNER",
        "CI",
        "GITHUB_ACTIONS",
        "GITLAB_CI",
        "JENKINS_URL",
    ] {
        assert!(
            !should_report_activity("team-a", false, true, |key| key == marker),
            "{marker}"
        );
    }
}
