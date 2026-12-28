use crate::output;
use serde_json::Value;

pub(super) fn family_credentials(value: &Value) {
    let mut shared = value["familyCredential"] == true;
    for role in value["targets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| t["kind"] == "role" && t["familyCredential"] == true)
    {
        shared = true;
        eprintln!(
            "Shared primary role {}.",
            output::terminal_line(&role["id"].to_string())
        );
    }
    let marker = |effect: &str| {
        effect == "family-credential"
            || (effect.starts_with("kaiki.credentials.read database ")
                && effect.ends_with(" family-credential"))
    };
    if shared
        || (super::consequences(value).any(marker)
            && !value
                .pointer("/policy/plan")
                .is_some_and(|p| super::consequences(p).any(marker)))
    {
        eprintln!("{}", super::super::db::FAMILY_CREDENTIAL_NOTICE);
    }
}

pub(super) fn approval_page(page: nrz_api::Approval200Response) {
    if page.approvals.is_empty() {
        eprintln!("No approval requests on this page.");
    } else {
        for item in page.approvals {
            let vote = if item.voted {
                "you voted"
            } else {
                "no vote from you"
            };
            let mut line = format!(
                "{} · actor {} · {vote} · created {} · expires {}",
                item.command, item.actor_id, item.created_at, item.expires_at
            );
            if let Some(initiator) = item.initiator_id {
                line.push_str(&format!(" · initiated by {initiator}"));
            }
            if let Some(until) = item.active_until {
                line.push_str(&format!(" · active until {until}"));
            }
            eprintln!(
                "Request {} ({}). {}",
                item.id,
                item.status,
                output::terminal_line(&line)
            );
        }
        eprintln!("Review the full request and any policy plan with nrz access approvals <ID>.");
        eprintln!(
            "To approve after review, use nrz access approve <ID> --digest <DIGEST> with the digest from that request."
        );
    }
    if let Some(cursor) = page.next_cursor {
        eprintln!("Next page — nrz access approvals --cursor {cursor}");
    }
}

fn target_set(reference: &Value) -> String {
    if reference == "all" {
        "all current and future targets".to_owned()
    } else {
        format!("target set [{reference}]")
    }
}

// Print each dictionary once. A change can cover thousands of targets and
// thousands of actors can share its selector, with different exceptions.
pub(super) fn selections(plan: &Value) {
    for (field, label) in [("actorSets", "Actor"), ("targetSets", "Target")] {
        for (index, ids) in plan[field].as_array().into_iter().flatten().enumerate() {
            eprintln!(
                "{label} set [{index}] {}",
                output::terminal_line(&ids.to_string())
            );
        }
    }
    if let Some(selectors) = plan["selectors"]
        .as_array()
        .filter(|items| !items.is_empty())
    {
        eprintln!(
            "Each selector path covers its overlap with the change, after excluding that change's exceptions."
        );
        for (index, selector) in selectors.iter().enumerate() {
            if let Some(inline) = selector.get("inline") {
                eprintln!("Selector [{index}] inline {}", target_set(inline));
            }
            for set in selector["resources"].as_array().into_iter().flatten() {
                let path = format!(
                    "resources {} ({}) {}",
                    set["name"],
                    set["id"],
                    target_set(&set["targets"])
                );
                eprintln!("Selector [{index}] {}", output::terminal_line(&path));
            }
        }
    }
    for (index, condition) in plan["conditions"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        if let Some(refs) = condition.pointer("/scope/targets/sets") {
            eprintln!("Condition [{index}] union of target sets {refs} (count each target once).");
        }
    }
}

fn change_label(index: usize, row: &Value) -> String {
    let mut target = match row.get("targetSet") {
        Some(reference) => target_set(reference),
        None if row["targetId"] == "*" => "all current and future targets".to_owned(),
        None => format!("target {}", row["targetId"]),
    };
    if let Some(branches) = row.get("branchSet") {
        target = format!(
            "databases from {target} paired by position with branches from {}",
            target_set(branches)
        );
    }
    if row["exceptTargets"]
        .as_array()
        .is_some_and(|ids| !ids.is_empty())
    {
        let except = if row.get("branchSet").is_some() {
            "except pairs for databases"
        } else {
            "except"
        };
        target.push_str(&format!(" {except} {}", row["exceptTargets"]));
    }
    for field in ["branchId", "deploymentId", "environmentId"] {
        if field == "branchId" && row.get("branchSet").is_some() {
            continue;
        }
        if let Some(id) = row.get(field) {
            target.push_str(&format!(", {field} {id}"));
        }
    }
    let actor = match row.get("actorSet") {
        Some(reference) => format!("each actor in actor set [{reference}]"),
        None => format!("actor {}", row["actorId"]),
    };
    output::terminal_line(&format!("Change [{index}] {actor}, {target}"))
}

pub(super) fn disabled_actors(changes: &[Value]) {
    let disabled: std::collections::BTreeSet<_> = changes
        .iter()
        .filter(|row| row["onEnable"] == true)
        .filter_map(|row| match row.get("actorSet") {
            Some(reference) => Some(format!("Each disabled actor in actor set [{reference}]")),
            None => row["actorId"]
                .as_str()
                .map(|id| format!("Disabled actor {id}")),
        })
        .collect();
    for actor in disabled {
        eprintln!(
            "{} has no current access. Rows marked onEnable show potential access after reactivation.",
            output::terminal_line(&actor)
        );
    }
}

pub(super) fn sources(value: &Value) {
    for (index, source) in value["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let mut path = vec![format!("Source [{index}] {}", source["id"])];
        for field in ["kind", "via", "projectId", "selection"] {
            if let Some(item) = source.get(field) {
                path.push(format!("{field} {item}"));
            }
        }
        if let Some(selector) = source.get("selector") {
            path.push(format!("selector [{selector}]"));
        }
        if source["direct"] == true {
            path.push("direct member".to_string());
        }
        for (field, label) in [
            ("groups", "group"),
            ("resources", "resources"),
            ("roles", "role"),
            ("rules", "rule"),
        ] {
            for item in source[field].as_array().into_iter().flatten() {
                let mut fragment = format!("{label} {} ({})", item["name"], item["id"]);
                if item["all"] == true {
                    fragment.push_str(" all targets");
                }
                if let Some(actions) = item.get("actions") {
                    fragment.push_str(&format!(" {actions}"));
                }
                path.push(fragment);
            }
        }
        for (field, label) in [
            ("allow", "direct grants"),
            ("approvals", "direct approvals"),
        ] {
            if let Some(actions) = source.get(field) {
                path.push(format!("{label} {actions}"));
            }
        }
        eprintln!("{}", output::terminal_line(&path.join(" / ")));
    }
}

pub(super) fn controls(value: &Value, row: Option<usize>, hidden: bool) {
    let mut notes = Vec::new();
    if let Some(current) = value.get("sourceIds") {
        notes.push(match value.get("previousSourceIds") {
            Some(previous) => format!("sources before {previous}, after {current}"),
            None => format!("sources unchanged {current}"),
        });
    }
    for (field, label, list) in [
        ("canDelegate", "delegate independently", Some("delegable")),
        (
            "canDelegateWithApproval",
            "delegate with approval",
            Some("delegableWithApproval"),
        ),
        (
            "canRemoveApproval",
            "remove own requirement independently",
            None,
        ),
        (
            "canRemoveApprovalWithApproval",
            "remove own requirement with reviewer consent",
            None,
        ),
    ] {
        if value[field] == true {
            notes.push(match list.and_then(|key| value.get(key)) {
                Some(actions) => format!("{label} {actions}"),
                None => label.to_string(),
            });
        } else if !hidden && value[field] == false {
            notes.push(format!("cannot {label}"));
        }
    }
    if let Some(ids) = value.get("conditionIds") {
        if let Some(previous) = value.get("previousConditionIds") {
            notes.push(format!(
                "approval condition indexes before {previous}, after {ids}"
            ));
        } else if ids.as_array().is_some_and(|ids| !ids.is_empty()) {
            notes.push(format!("approval condition indexes {ids}"));
        }
    }
    if !notes.is_empty() {
        let prefix = row.map_or_else(|| "Access".to_owned(), |index| change_label(index, value));
        eprintln!("{prefix}: {}.", output::terminal_line(&notes.join(", ")));
    }
}
