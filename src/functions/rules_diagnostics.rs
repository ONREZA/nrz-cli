use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EdgeRuleWarning {
    pub code: &'static str,
    pub rule_id: String,
    pub field: String,
    pub message: String,
}

impl EdgeRuleWarning {
    pub(super) fn new(
        code: &'static str,
        rule_id: &str,
        field: &str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            rule_id: rule_id.to_string(),
            field: field.to_string(),
            message: message.into(),
        }
    }
}

pub(super) fn check_routing_warnings(rules: &Value, warnings: &mut Vec<EdgeRuleWarning>) {
    let Some(rules) = rules.get("rules").and_then(Value::as_array) else {
        return;
    };
    let mut terminal = None;
    for rule in rules {
        if rule.get("enabled").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        let Some(id) = rule.get("id").and_then(Value::as_str) else {
            continue;
        };
        if let Some(first) = terminal {
            warnings.push(EdgeRuleWarning::new(
                "UNREACHABLE_RULE",
                id,
                "condition",
                format!("Rule '{first}' always stops the ruleset before this rule."),
            ));
            continue;
        }

        let action = &rule["action"];
        let condition = &rule["condition"];
        if is_exact_self_redirect(action, condition) {
            warnings.push(EdgeRuleWarning::new(
                "POSSIBLE_REDIRECT_LOOP",
                id,
                "action.target",
                "Redirect returns to the matching path and can repeat.",
            ));
        }

        let unconditional = condition.is_null()
            || condition
                .as_object()
                .is_some_and(|fields| fields.is_empty());
        if unconditional && stops_ruleset(action) {
            terminal = Some(id);
        }
    }
}

fn stops_ruleset(action: &Value) -> bool {
    match action["type"].as_str() {
        Some("redirect") => true,
        Some("deny") => action["mode"] != "shadow",
        Some("rewrite") => action["external"] == true,
        Some("pipeline") => action["steps"].as_array().is_some_and(|steps| {
            steps.iter().any(|step| {
                step["handle"]
                    .as_str()
                    .is_some_and(|handle| handle != "@app")
            })
        }),
        _ => false,
    }
}

fn is_exact_self_redirect(action: &Value, condition: &Value) -> bool {
    if action["type"] != "redirect" || condition["path"]["type"] != "exact" {
        return false;
    }
    let Some(path) = condition["path"]["value"].as_str() else {
        return false;
    };
    let Some(target) = action["target"].as_str().map(str::trim) else {
        return false;
    };
    // Targets have already been validated. The platform prefixes relative paths with '/'.
    if !target.contains("://") {
        let target_path = target.split(['?', '#']).next().unwrap_or_default();
        return path.strip_prefix('/')
            == Some(target_path.strip_prefix('/').unwrap_or(target_path));
    }

    let Some(host) = condition["host"]
        .as_str()
        .and_then(super::rules::edge_rule_hostname)
    else {
        return false;
    };
    let Ok(target) = url::Url::parse(target) else {
        return false;
    };
    target.scheme() == "https"
        && target.port().is_none()
        && target.host_str() == Some(host.as_str())
        && target.path() == path
}
