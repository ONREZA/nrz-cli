use anyhow::Context;

use crate::cli::LogsArgs;
use crate::output;
use nrz::config::ProjectConfig;

pub async fn run(
    args: LogsArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
) -> anyhow::Result<()> {
    let context = crate::auth::workspace::resolve_workspace_context(token, workspace)?;
    let client = context.connect(json).await?;
    let project_id = nrz::config::resolve_project_id(args.project_id.as_deref(), config)?;

    let query = nrz_api::GetV1projectsByIdRuntimeLogsRequestQuery {
        limit: Some(serde_json::json!(args.limit)),
        search: args.search,
        deployment_id: args
            .deployment_id
            .map(|id| id.parse())
            .transpose()
            .context("invalid deployment ID")?,
        ..Default::default()
    };
    if args.follow {
        let polling = client.after_approval()?;
        return follow(
            &client,
            &polling,
            &project_id,
            query,
            args.limit as usize,
            json,
        )
        .await;
    }
    let resp = client
        .runtime_logs(&project_id, query)
        .await
        .context("failed to fetch logs")?;

    if json {
        output::json_output(&resp);
    } else {
        if resp.entries.is_empty() {
            eprintln!("  No logs found.");
            return Ok(());
        }

        for entry in &resp.entries {
            eprintln!("{}", format_log_entry(&serde_json::to_value(entry)?));
        }
    }

    Ok(())
}

pub(crate) fn format_log_entry(entry: &serde_json::Value) -> String {
    let ts = string_field(entry, "timestamp").unwrap_or("-");

    let rendered = if let Some(message) = string_field(entry, "message") {
        let level = string_field(entry, "functionLogLevel")
            .or_else(|| string_field(entry, "level"))
            .or_else(|| string_field(entry, "source"))
            .unwrap_or("info");
        format!("[{ts}] [{level}] {message}")
    } else {
        let method = string_field(entry, "method").unwrap_or("-");
        let path = string_field(entry, "path").unwrap_or("-");
        let status = number_field(entry, "status")
            .map(|value| value.to_string())
            .unwrap_or_else(|| "-".to_string());
        let duration = duration_field(entry).unwrap_or_default();
        let function = string_field(entry, "functionName")
            .map(|value| format!(" function={value}"))
            .unwrap_or_default();

        format!("[{ts}] [{status}] {method} {path}{duration}{function}")
    };
    output::terminal_line(&rendered)
}

fn string_field<'a>(entry: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    entry.get(key)?.as_str()
}

fn number_field(entry: &serde_json::Value, key: &str) -> Option<i64> {
    entry.get(key)?.as_i64()
}

fn duration_field(entry: &serde_json::Value) -> Option<String> {
    let value = entry.get("durationMs")?.as_f64()?;
    Some(if value.fract() == 0.0 {
        format!(" {:.0}ms", value)
    } else {
        format!(" {:.1}ms", value)
    })
}

type Query = nrz_api::GetV1projectsByIdRuntimeLogsRequestQuery;
type Order = nrz_api::GetV1projectsByIdRuntimeLogsRequestQueryOrder;

#[derive(Default)]
pub(crate) struct Follow {
    recent: std::collections::BTreeSet<String>,
    lower: Option<chrono::DateTime<chrono::Utc>>,
    overflow: bool,
    pub(crate) tail: std::collections::VecDeque<serde_json::Value>,
}

impl Follow {
    pub(crate) fn page(
        &mut self,
        query: &mut Query,
        mut response: nrz_api::RuntimeLog200Response,
        limit: usize,
        json: bool,
    ) -> anyhow::Result<bool> {
        // The first page is the requested tail. Subsequent queries traverse
        // a frozen ascending window using the server's signed cursor.
        let first = query.order.is_none();
        if first {
            response.entries.reverse();
        }
        let end = response.filters.end_time;
        for entry in response.entries {
            let item = serde_json::to_value(entry)?;
            let id = item["eventId"].as_str().filter(|s| !s.is_empty());
            if let Some(id) = id {
                if self.recent.contains(id) {
                    continue;
                }
                if self.recent.len() < 4096 {
                    self.recent.insert(id.to_owned());
                } else {
                    self.overflow = true;
                }
            } else {
                // Historical rows without an event ID cannot be deduplicated.
                self.overflow = true;
            }
            if json {
                if self.tail.len() >= limit {
                    self.tail.pop_front();
                }
                self.tail.push_back(item);
            } else {
                eprintln!("{}", format_log_entry(&item));
            }
        }
        if !first && response.pagination.has_more {
            let cursor = response
                .pagination
                .next_cursor
                .context("missing runtime log cursor")?;
            anyhow::ensure!(
                query.cursor.as_ref() != Some(&cursor),
                "repeated runtime log cursor"
            );
            query.cursor = Some(cursor);
            return Ok(true);
        }
        query.order = Some(Order::Asc);
        query.cursor = None;
        query.limit = Some(serde_json::json!(500));
        // Poll against server time. Only overlap when the entire recent set
        // fits in memory. An explicit initial tail must not expand into history.
        let overlap = if self.overflow || first && response.pagination.has_more {
            0
        } else {
            5
        };
        let candidate = end - chrono::Duration::seconds(overlap);
        self.lower = Some(
            self.lower
                .map_or(candidate, |previous| previous.max(candidate)),
        );
        query.start = self.lower.map(|time| time.to_rfc3339());
        if overlap == 0 {
            self.recent.clear();
            self.overflow = false;
        }
        Ok(false)
    }
}

async fn follow(
    first: &crate::api::ApiClient,
    polling: &crate::api::ApiClient,
    id: &str,
    mut query: Query,
    limit: usize,
    json: bool,
) -> anyhow::Result<()> {
    use crate::api::client::classify_api_retry;
    use std::time::Duration;
    let mut state = Follow::default();
    let mut delay = Duration::ZERO;
    let mut failures = 0;
    let shutdown = tokio::signal::ctrl_c();
    tokio::pin!(shutdown);
    loop {
        // An approval is for the initial query only. A changed cursor or
        // time range needs its own decision or an active timed window.
        let client = if query.order.is_none() {
            first
        } else {
            polling
        };
        let fetched = tokio::select! {
            done=&mut shutdown => {done?;break;},
            response=async {
                tokio::time::sleep(delay).await;
                tokio::time::timeout(Duration::from_secs(15), client.runtime_logs(id,query.clone())).await.unwrap_or_else(|elapsed|Err(elapsed.into()))
            }=>response,
        };
        match fetched {
            Ok(page) => {
                failures = 0;
                let more = state.page(&mut query, page, limit, json)?;
                delay = if more {
                    Duration::ZERO
                } else {
                    Duration::from_secs(2)
                };
            }
            Err(error) => {
                let retry_after = if error.is::<tokio::time::error::Elapsed>() {
                    None
                } else if let Some(retry) = classify_api_retry(&error) {
                    retry.retry_after
                } else {
                    return Err(error);
                };
                failures += 1;
                if failures > 5 {
                    return Err(error.context("runtime logs unavailable after retries"));
                }
                delay = retry_after
                    .unwrap_or(Duration::from_secs(1 << failures))
                    .max(Duration::from_secs(1));
                if !json {
                    eprintln!(
                        "  Runtime logs unavailable, reconnecting in {}s",
                        delay.as_secs()
                    );
                }
            }
        }
    }
    if json {
        output::json_output(&serde_json::json!({"entries":state.tail}));
    }
    Ok(())
}
