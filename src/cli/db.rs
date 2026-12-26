use clap::{Parser, Subcommand};

#[derive(Clone, Copy, Debug, Eq, PartialEq, clap::ValueEnum)]
pub enum ConnectionMode {
    Direct,
    Pooled,
}

/// Managed PostgreSQL databases (kaiki)
#[derive(Parser)]
pub struct DbArgs {
    #[command(subcommand)]
    pub command: DbCommand,

    /// Project ID (skip auto-detection)
    #[arg(long, global = true)]
    pub project_id: Option<String>,
}

#[derive(Subcommand)]
pub enum DbCommand {
    /// List workspace databases (or filter by the selected Product)
    List,

    /// Create a standalone managed database; attach explicitly with db config
    Create {
        /// Database name
        #[arg(long)]
        name: Option<String>,

        /// Compute unit size (see db list for available sizes)
        #[arg(long)]
        cu_size: Option<f64>,

        /// PostgreSQL major version (defaults to the workspace's selected version)
        #[arg(long, value_parser = clap::value_parser!(i64).range(1..))]
        pg_version: Option<i64>,

        /// Wait for the creation operation to finish
        #[arg(long)]
        wait: bool,

        /// UUIDv7 to reuse when retrying this same creation attempt
        #[arg(long, value_parser = parse_idempotency_key)]
        idempotency_key: Option<uuid::Uuid>,
    },

    /// Read a durable database operation, including after database or branch deletion
    Operation {
        /// Operation ID returned by the original command
        operation_id: uuid::Uuid,
        /// Exact database ID (or configured database); use the ID after deletion
        #[arg(long)]
        database: Option<String>,
        /// Poll this receipt until the operation finishes
        #[arg(long)]
        wait: bool,
    },

    /// Show database details
    Info {
        /// Database ID or name (default: auto-resolved from config)
        database: Option<String>,
    },

    /// Delete a database
    Delete {
        /// Database ID or name
        database: String,

        /// Skip confirmation prompt
        #[arg(long)]
        force: bool,
    },

    /// Start a stopped database
    Start {
        /// Database ID or name (default: auto-resolved from config)
        database: Option<String>,
    },

    /// Stop a running database
    Stop {
        /// Database ID or name (default: auto-resolved from config)
        database: Option<String>,
    },

    /// Show connection string
    Connection {
        /// Select the direct session or transaction pool (default: provider recommendation)
        #[arg(long, value_enum)]
        mode: Option<ConnectionMode>,

        /// Database ID or name (default: auto-resolved from config)
        database: Option<String>,

        /// Branch name
        #[arg(long)]
        branch: Option<String>,
    },

    /// Execute SQL query
    Query {
        /// Database ID or name (default: auto-resolved from config)
        #[arg(long)]
        database: Option<String>,

        /// SQL to execute
        #[arg(conflicts_with = "file")]
        sql: Option<String>,

        /// Read SQL from file
        #[arg(long)]
        file: Option<String>,

        /// Target branch name
        #[arg(long)]
        branch: Option<String>,
    },

    /// Manage database branches
    Branches(BranchesArgs),

    /// List available SQL binding targets for this application without changing bindings
    Targets {
        /// Database ID or name
        database: String,
    },

    /// Show bindings or explicitly bind a Service and ProductEnvironment
    Config(ConfigArgs),

    /// Show database schema (tables, columns, types)
    Schema {
        /// Database ID or name (default: auto-resolved from config)
        database: Option<String>,

        /// Target branch name
        #[arg(long)]
        branch: Option<String>,
    },
}

#[derive(Parser)]
pub struct BranchesArgs {
    #[command(subcommand)]
    pub command: Option<BranchesCommand>,

    /// Database ID or name (default: auto-resolved from config)
    #[arg(long, global = true)]
    pub database: Option<String>,
}

#[derive(Subcommand)]
pub enum BranchesCommand {
    /// List branches
    List,

    /// Create a new branch
    Create {
        /// Branch name
        name: String,
        /// UUIDv7 to reuse when retrying this same branch creation attempt
        #[arg(long, value_parser = parse_idempotency_key)]
        idempotency_key: Option<uuid::Uuid>,
    },

    /// Delete a branch
    Delete {
        /// Branch ID or name
        branch: String,
    },

    /// Show branch connection string
    Connection {
        /// Select the direct session or transaction pool (default: provider recommendation)
        #[arg(long, value_enum)]
        mode: Option<ConnectionMode>,

        /// Branch ID or name
        branch: String,
    },
}

#[derive(Parser)]
pub struct ConfigArgs {
    /// Select direct or transaction-pooled connections for this Service binding
    #[arg(long, value_enum)]
    pub mode: Option<ConnectionMode>,

    /// Application Service receiving this SQL binding
    #[arg(long)]
    pub service_id: Option<uuid::Uuid>,

    /// Consumer ProductEnvironment receiving this SQL binding
    #[arg(long)]
    pub product_environment_id: Option<uuid::Uuid>,

    /// Database owner's ProductEnvironment in the same Workspace Environment
    #[arg(long)]
    pub owner_product_environment_id: Option<uuid::Uuid>,

    /// Exact provider branch ID; never inferred from Git or a branch name
    #[arg(long)]
    pub provider_branch_id: Option<String>,

    /// Whether this binding supplies SQL for Functions
    #[arg(long)]
    pub functions_default: Option<bool>,
    /// Database ID or name (default: auto-resolved from config)
    pub database: Option<String>,

    /// Enable or disable auto-inject of DATABASE_URL
    #[arg(long)]
    pub auto_inject: Option<bool>,

    /// Environment variable name for auto-inject
    #[arg(long)]
    pub env_var: Option<String>,
}

fn parse_idempotency_key(value: &str) -> Result<uuid::Uuid, String> {
    let id: uuid::Uuid = value
        .parse()
        .map_err(|_| "idempotency key must be a UUIDv7".to_string())?;
    if id.get_version_num() != 7 || id.get_variant() != uuid::Variant::RFC4122 {
        return Err("idempotency key must be a UUIDv7".to_string());
    }
    Ok(id)
}
