use clap::{Parser, Subcommand};

pub(super) const FAMILY_CREDENTIAL_NOTICE: &str = "Shared primary password. Reading it or connecting a new service requires kaiki.credentials.read on the whole database and approvals covering every branch that shares the password. Use --user-id for a separate role where available.";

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
    List {
        #[arg(long)]
        cursor: Option<String>,
        #[arg(long)]
        search: Option<String>,
        #[arg(long,default_value_t=100,value_parser=clap::value_parser!(u16).range(1..=200))]
        limit: u16,
    },

    /// Create a database and return its receipt. Read credentials separately with db connection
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

        /// Wait for the creation operation to finish (requires kaiki.operations.read)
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
        /// Additional role UUID (requires kaiki.users.read and kaiki.users.reveal)
        #[arg(long, value_parser = parse_user_id)]
        user_id: Option<uuid::Uuid>,

        /// Select the direct session or transaction pool (default: provider recommendation)
        #[arg(long, value_enum)]
        mode: Option<ConnectionMode>,

        /// Database ID or name (default: auto-resolved from config)
        database: Option<String>,

        /// Branch name or UUID, defaults to main
        #[arg(long, value_parser = clap::builder::NonEmptyStringValueParser::new())]
        branch: Option<String>,

        /// Exact provider branch ID, without a branch list lookup
        #[arg(long, conflicts_with = "branch", value_parser = clap::builder::NonEmptyStringValueParser::new())]
        branch_id: Option<String>,
    },

    /// Execute SQL through Kaiki (requires kaiki.sql.execute)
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

        #[command(flatten)]
        branch: SqlBranch,
    },

    /// List PostgreSQL roles without passwords (kaiki.users.read, may require approval)
    Users {
        /// Database ID or name
        database: String,
        /// Exact provider branch ID from db targets or db branches
        #[arg(long, value_parser = clap::builder::NonEmptyStringValueParser::new())]
        branch_id: String,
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

    /// Read the public schema through Kaiki (requires kaiki.sql.execute)
    Schema {
        /// Database ID or name (default: auto-resolved from config)
        database: Option<String>,

        #[command(flatten)]
        branch: SqlBranch,
    },
}

#[derive(clap::Args)]
pub struct SqlBranch {
    /// Branch name or UUID, resolved before approval. Defaults to main
    #[arg(long, value_parser = clap::builder::NonEmptyStringValueParser::new())]
    pub branch: Option<String>,

    /// Exact provider branch ID, including non-UUID identifiers
    #[arg(long, conflicts_with = "branch", value_parser = clap::builder::NonEmptyStringValueParser::new())]
    pub branch_id: Option<String>,
}

#[derive(Parser)]
pub struct BranchesArgs {
    #[command(subcommand)]
    pub command: Option<BranchesCommand>,

    /// Database ID or name (default: auto-resolved from config)
    #[arg(long, global = true)]
    pub database: Option<String>,
}

#[derive(clap::Args)]
pub struct BranchArg {
    /// Branch name or UUID
    #[arg(required_unless_present = "branch_id", value_parser = clap::builder::NonEmptyStringValueParser::new())]
    pub branch: Option<String>,

    /// Exact provider branch ID, without a branch list lookup
    #[arg(long, conflicts_with = "branch", value_parser = clap::builder::NonEmptyStringValueParser::new())]
    pub branch_id: Option<String>,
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
    Delete(BranchArg),

    /// Show branch connection string
    Connection {
        /// Additional role UUID (requires kaiki.users.read and kaiki.users.reveal)
        #[arg(long, value_parser = parse_user_id)]
        user_id: Option<uuid::Uuid>,

        /// Select the direct session or transaction pool (default: provider recommendation)
        #[arg(long, value_enum)]
        mode: Option<ConnectionMode>,

        #[command(flatten)]
        branch: BranchArg,
    },
}

#[derive(Parser)]
pub struct ConfigArgs {
    /// Use a separate branch role, including across projects in the same workspace environment
    #[arg(long, conflicts_with = "primary_role", value_parser = parse_user_id)]
    pub user_id: Option<uuid::Uuid>,

    /// Switch the binding to the branch's primary role
    #[arg(long)]
    pub primary_role: bool,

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

fn parse_user_id(value: &str) -> Result<uuid::Uuid, String> {
    value
        .parse::<uuid::Uuid>()
        .ok()
        .filter(|id| !id.is_nil())
        .ok_or_else(|| "specify a non-nil database user UUID".to_owned())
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
