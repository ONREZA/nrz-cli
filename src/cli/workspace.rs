use clap::{Parser, Subcommand};

#[derive(Parser)]
pub struct WorkspaceArgs {
    #[command(subcommand)]
    pub command: WorkspaceCommand,
}

#[derive(Subcommand)]
pub enum WorkspaceCommand {
    /// List all workspaces
    List,

    /// Switch default workspace
    Switch {
        /// Workspace slug to switch to
        slug: String,
    },

    /// Resume a Hobby workspace suspended due to inactivity
    Resume {
        /// Confirm resumption without an interactive prompt
        #[arg(long)]
        force: bool,
    },
}
