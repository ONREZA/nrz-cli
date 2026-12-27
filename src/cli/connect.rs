use anyhow::Context;
use clap::Parser;
use std::{
    io::{BufRead, Read},
    path::PathBuf,
};

use crate::{auth, dev::share, output};

#[derive(clap::Subcommand)]
pub enum Target {
    /// View one private HTTP endpoint via a session URL (passive HTML, no SPA, JS or HMR)
    Private(share::private::PrivateArgs),
}

#[derive(Parser)]
#[command(args_conflicts_with_subcommands = true)]
pub struct ConnectArgs {
    #[command(subcommand)]
    pub target: Option<Target>,
    /// Read a private invitation from this file instead of stdin
    #[arg(long)]
    pub invitation_file: Option<PathBuf>,
    /// Local HTTP listener on 127.0.0.1 (default: a free port)
    #[arg(long, default_value_t = 0)]
    pub local_port: u16,
}

pub async fn run(
    args: ConnectArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
) -> anyhow::Result<()> {
    if let Some(Target::Private(target)) = args.target {
        let client = auth::connect_workspace(token, workspace, json).await?;
        let result = target.view(client, json).await?;
        if json {
            output::json_output(&serde_json::json!({"status":result}));
        }
        return Ok(());
    }
    let source: Box<dyn Read> = match args.invitation_file {
        Some(file) => Box::new(std::fs::File::open(file).context("cannot read invitation file")?),
        None => {
            output::status(
                json,
                ">",
                "paste the private invitation and press Enter",
                output::Phase::Dev,
            );
            Box::new(std::io::stdin())
        }
    };
    let mut line = String::new();
    std::io::BufReader::new(source.take(share::MAX_INVITATION_BYTES + 1)).read_line(&mut line)?;
    let invite = share::Invitation::parse(&line)?;
    let client = auth::connect_workspace(token, workspace, json).await?;
    let result = invite
        .view(&client, args.local_port, |url| {
            share::announce(url, json, "private preview")
        })
        .await?;
    if json {
        output::json_output(&serde_json::json!({"status":result}));
    }
    Ok(())
}
