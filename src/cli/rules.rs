use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
pub struct RulesArgs {
    #[command(subcommand)]
    pub command: RulesCommand,
}

#[derive(Subcommand)]
pub enum RulesCommand {
    /// Pull active user-authored Edge Rules into onreza.rules.toml
    Pull(RulesPullArgs),

    /// Publish onreza.rules.toml as a deployment from the current application snapshot
    Publish(RulesPublishArgs),

    /// Show active Edge Rules metadata for an environment
    Status(RulesStatusArgs),

    /// Validate local onreza.rules.toml
    Check(RulesCheckArgs),

    /// Explain how published or local Edge Rules evaluate a synthetic HTTP request
    Explain(RulesExplainArgs),
}

#[derive(Args)]
pub struct RulesScope {
    /// Project ID (skip auto-detection)
    #[arg(long)]
    pub project_id: Option<String>,

    /// Target Service ID
    #[arg(long)]
    pub service_id: Option<String>,

    /// Target environment (production, preview, development, custom name, or environment ID)
    #[arg(long)]
    pub environment: Option<String>,
}

#[derive(Parser)]
pub struct RulesPullArgs {
    /// Path to project directory
    #[arg(default_value = ".")]
    pub dir: String,

    #[command(flatten)]
    pub scope: RulesScope,

    /// Overwrite onreza.rules.toml without prompting
    #[arg(long)]
    pub force: bool,
}

#[derive(Parser)]
pub struct RulesPublishArgs {
    /// Path to project directory
    #[arg(default_value = ".")]
    pub dir: String,

    #[command(flatten)]
    pub scope: RulesScope,

    /// Replace dashboard-authored Edge Rules when their content differs from onreza.rules.toml
    #[arg(long)]
    pub force_rules: bool,

    /// Require this USER contribution ID from status or pull, or 'absent'
    #[arg(long)]
    pub expected_user_id: Option<String>,

    /// Wait for this deployment to go live
    #[arg(long)]
    pub wait: bool,

    /// Seconds to wait with --wait (default: 1800). Timing out does not cancel the deployment
    #[arg(long, value_name = "SECONDS", allow_negative_numbers = true)]
    pub wait_timeout: Option<String>,
}

#[derive(Parser)]
pub struct RulesStatusArgs {
    /// Path to project directory
    #[arg(default_value = ".")]
    pub dir: String,

    #[command(flatten)]
    pub scope: RulesScope,

    /// Read the ordered rules from the active release, including adapter rules
    #[arg(long)]
    pub effective: bool,
}

#[derive(Parser)]
pub struct RulesCheckArgs {
    /// Path to project directory
    #[arg(default_value = ".")]
    pub dir: String,
}

#[derive(Parser)]
pub struct RulesExplainArgs {
    /// Synthetic HTTP or HTTPS URL with no credentials or fragment
    pub url: String,

    /// Path to project directory
    #[arg(default_value = ".")]
    pub dir: String,

    #[command(flatten)]
    pub scope: RulesScope,

    /// Evaluate onreza.rules.toml alongside the active adapter rules
    #[arg(long)]
    pub local: bool,

    /// HTTP method (default: GET)
    #[arg(long)]
    pub method: Option<String>,

    /// Synthetic request header, repeatable ('Name: value')
    #[arg(long = "header")]
    pub headers: Vec<String>,

    /// Synthetic ISO country code
    #[arg(long)]
    pub country: Option<String>,

    /// Synthetic autonomous system number
    #[arg(long, allow_negative_numbers = true)]
    pub asn: Option<String>,

    /// Synthetic client IP address
    #[arg(long)]
    pub client_ip: Option<String>,
}
