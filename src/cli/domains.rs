use clap::{Parser, Subcommand};

#[derive(Parser)]
pub struct DomainsArgs {
    #[command(subcommand)]
    pub command: DomainsCommand,

    /// Project ID (skip auto-detection)
    #[arg(long, global = true)]
    pub project_id: Option<String>,
}

#[derive(Subcommand)]
pub enum DomainsCommand {
    /// List custom domains
    List,

    /// Show workspace DNS changes, deadlines and replacement records
    AddressChanges,

    /// List a page of DNS zones visible in the selected workspace
    Zones {
        /// Filter zones by a substring of the DNS name
        #[arg(long)]
        search: Option<String>,
        /// Continue from the previous page's next value
        #[arg(long)]
        cursor: Option<String>,
        /// Maximum results per page
        #[arg(long, value_parser=clap::value_parser!(u16).range(1..=200), default_value_t=100)]
        limit: u16,
    },

    /// Attach a custom domain hostname
    Add {
        /// Domain name (e.g. example.com)
        domain: String,

        /// Target Service (required for a multi-Service Product)
        #[arg(long)]
        service_id: Option<String>,

        /// Target environment (name or ID)
        #[arg(long)]
        environment: Option<String>,

        /// Redirect www to this hostname when attaching a connected zone apex
        #[arg(long)]
        redirect_from_www: bool,
    },

    /// Remove a custom domain hostname
    Remove {
        /// Hostname/domain binding ID to remove
        domain_id: String,
    },

    /// Verify the workspace domain zone for a hostname
    Verify {
        /// Hostname/domain binding ID to verify
        domain_id: String,
    },
}
