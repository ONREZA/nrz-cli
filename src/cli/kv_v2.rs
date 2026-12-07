use clap::{Args, Subcommand};
use uuid::Uuid;

#[derive(Args)]
pub struct KvV2Args {
    #[command(subcommand)]
    pub command: KvV2Command,
}

#[derive(Subcommand)]
pub enum KvV2Command {
    /// List regions eligible for a new store or a store's empty branches
    Regions {
        #[arg(long)]
        store: Option<Uuid>,
    },
    /// Manage remote KV Stores
    Stores {
        #[command(subcommand)]
        command: StoresCommand,
    },
    /// Manage empty and copy-on-write branches
    Branches {
        /// Required Store ID (accepted before or after the subcommand)
        #[arg(long, global = true)]
        store: Option<Uuid>,
        #[command(subcommand)]
        command: BranchesCommand,
    },
    /// Manage the default KV branch attached to a project environment
    Attachments {
        #[command(subcommand)]
        command: AttachmentsCommand,
    },
    /// Read and write KV data with UTF-8 input by default and base64 JSON output
    Data {
        /// Required Store ID
        #[arg(long, global = true)]
        store: Option<Uuid>,
        /// Required branch ID
        #[arg(long, global = true)]
        branch: Option<Uuid>,
        #[command(subcommand)]
        command: DataCommand,
    },
}

#[derive(Args)]
pub struct Page {
    #[arg(long)]
    pub after: Option<Uuid>,
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u32).range(1..=100))]
    pub limit: u32,
}

#[derive(Args)]
pub struct NewBranch {
    pub name: String,
    #[arg(long)]
    pub region: String,
    /// Stable creation identity; reuse with the identical request after an unknown outcome
    #[arg(long)]
    pub id: Option<Uuid>,
    /// Configure batching when creating a branch in a legacy Store
    #[arg(long, value_parser = clap::value_parser!(i64).range(1..=3_600_000))]
    pub batch_window_ms: Option<i64>,
}

#[derive(Subcommand)]
pub enum StoresCommand {
    List(Page),
    Create {
        #[command(flatten)]
        configuration: NewBranch,
        #[arg(long)]
        main_branch_id: Option<Uuid>,
    },
    Info {
        id: Uuid,
    },
    Delete {
        id: Uuid,
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand)]
pub enum BranchesCommand {
    List(Page),
    /// Create an empty branch in an eligible region
    Create(NewBranch),
    Info {
        id: Uuid,
    },
    Delete {
        id: Uuid,
        #[arg(long)]
        force: bool,
    },
    /// Fork a source branch; PENDING is accepted, inspect readiness with info
    Fork {
        source: Uuid,
        name: String,
        #[arg(long)]
        id: Option<Uuid>,
    },
    /// Change batching for a legacy branch
    BatchWindow {
        id: Uuid,
        #[arg(value_parser = clap::value_parser!(i64).range(1..=3_600_000))]
        milliseconds: i64,
    },
}

#[derive(Args)]
pub struct AttachmentTarget {
    /// Project ID
    #[arg(long)]
    pub project_id: Uuid,
    /// Project environment ID
    #[arg(long)]
    pub environment_id: Uuid,
}

#[derive(Subcommand)]
pub enum AttachmentsCommand {
    /// Show the default KV attachment and its availability
    Get(AttachmentTarget),
    /// Attach a branch as the environment's default KV
    Set {
        #[command(flatten)]
        mutation: AttachmentMutation,
        /// Store ID
        #[arg(long)]
        store: Uuid,
        /// Branch ID
        #[arg(long)]
        branch: Uuid,
    },
    /// Detach the default branch and keep its stored data
    Delete {
        #[command(flatten)]
        mutation: AttachmentMutation,
        /// Confirm detaching the branch in non-interactive mode
        #[arg(long)]
        force: bool,
    },
}

#[derive(Args)]
pub struct AttachmentMutation {
    #[command(flatten)]
    pub target: AttachmentTarget,
    /// Complete attachment revision returned by the get command
    #[arg(long)]
    pub expected_generation: String,
}

#[derive(Args)]
pub struct Key {
    pub key: String,
    /// Inputs are canonical padded base64 instead of UTF-8
    #[arg(long)]
    pub base64: bool,
}

#[derive(Subcommand)]
pub enum DataCommand {
    Get(Key),
    /// Write a value, preserving record attributes on attachable Stores by default
    Put {
        #[command(flatten)]
        key: Key,
        value: String,
        /// Wait for durable storage on legacy Stores (buffered by default)
        #[arg(long)]
        durable: bool,
        /// Explicitly replace metadata and expiration on an attachable Store
        #[arg(long)]
        replace: bool,
        /// Metadata as a JSON object with --replace. Omit to clear metadata
        #[arg(long, requires = "replace")]
        metadata: Option<String>,
        /// Absolute RFC 3339 expiration with --replace. Omit for no expiry
        #[arg(long, requires = "replace")]
        expires_at: Option<String>,
    },
    /// Delete a key. Attachable Stores acknowledge durable deletions
    Delete {
        #[command(flatten)]
        key: Key,
        /// Wait for durable storage on legacy Stores (buffered by default)
        #[arg(long)]
        durable: bool,
    },
    Keys {
        #[arg(long, default_value = "")]
        prefix: String,
        #[arg(long)]
        after: Option<String>,
        #[arg(long)]
        base64: bool,
        #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(i64).range(1..=1024))]
        limit: i64,
        #[arg(long, default_value_t = 1_048_576, value_parser = clap::value_parser!(i64).range(1..=1_048_576))]
        max_bytes: i64,
    },
    /// Make prior buffered writes durable; does not delete data
    Flush,
    Stats,
}
