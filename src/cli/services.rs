use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
pub struct ServicesArgs {
    #[command(subcommand)]
    pub command: ServicesCommand,
}

#[derive(Subcommand)]
pub enum ServicesCommand {
    /// List Services and available Sources within a Product
    List {
        #[arg(long)]
        project_id: uuid::Uuid,
    },
    /// Read or change whether instances of one Service may overlap during replacement
    Concurrency {
        service_id: uuid::Uuid,
        #[arg(long)]
        project_id: uuid::Uuid,
        /// Explicitly allow or forbid overlap in every environment, including background jobs.
        /// Omit this option to read the current setting.
        #[arg(long, action = clap::ArgAction::Set)]
        allow: Option<bool>,
    },
    /// Create an independent Source for a Service (CLI by default, Git with --git-url)
    CreateSource {
        #[arg(long)]
        project_id: uuid::Uuid,
        #[arg(long)]
        git_url: Option<String>,
        #[arg(long, requires = "git_url")]
        git_connection_id: Option<uuid::Uuid>,
    },
    /// Create a Service using an explicit Source
    Create(ServiceCreateConfiguration),
    /// Update one Service without changing neighboring Services
    Update {
        service_id: uuid::Uuid,
        #[command(flatten)]
        configuration: ServicePatch,
    },
    /// Remove a Service while preserving Product databases and KV data
    Delete {
        /// Explicit Service ID
        #[arg(value_parser = clap::builder::NonEmptyStringValueParser::new())]
        service_id: String,
        /// Product ID that owns this Service
        #[arg(long, value_parser = clap::builder::NonEmptyStringValueParser::new())]
        project_id: String,
        /// Skip confirmation prompt
        #[arg(long)]
        force: bool,
    },
}

#[derive(Args)]
pub struct ServiceConfiguration {
    #[arg(long)]
    pub project_id: uuid::Uuid,
    #[arg(long)]
    pub name: String,
    #[arg(long)]
    pub source_id: uuid::Uuid,
    /// Source ref (create: Git default branch; update: keep the current ref)
    #[arg(long)]
    pub source_ref: Option<String>,
    /// Source root (create: repository root; update: keep the current root)
    #[arg(long)]
    pub root_directory: Option<String>,
}

#[derive(Args)]
pub struct ServiceCreateConfiguration {
    #[command(flatten)]
    pub configuration: ServiceConfiguration,
    /// Framework preset for build defaults
    #[arg(long)]
    pub framework: Option<String>,
    #[command(flatten)]
    pub build: super::projects::ProjectBuildOptions,
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("fields").required(true).multiple(true).args(["name","source_id","source_ref","root_directory"])))]
pub struct ServicePatch {
    #[arg(long)]
    pub project_id: uuid::Uuid,
    #[arg(long)]
    pub name: Option<String>,
    #[arg(long)]
    pub source_id: Option<uuid::Uuid>,
    #[arg(long)]
    pub source_ref: Option<String>,
    #[arg(long)]
    pub root_directory: Option<String>,
}
