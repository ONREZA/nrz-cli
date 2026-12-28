use clap::Args;
use nrz_api::{DeviceRequestBody, DeviceRequestBodyPermission, DeviceRequestBodyPreset};

#[derive(Args, Default)]
pub struct LoginArgs {
    /// Follow all current and future account rights allowed to API keys
    #[arg(long, group = "policy")]
    full: bool,

    /// Limit this login to a ready-made set of actions
    #[arg(long, group = "policy", value_parser = ["deploy", "read-only"])]
    preset: Option<String>,

    /// Include the actions of a workspace role (repeatable, combines with --allow)
    #[arg(long = "role", conflicts_with_all = ["full","preset"], value_name = "ID_OR_NAME")]
    roles: Vec<String>,

    /// Include these actions (repeat or comma-separate)
    #[arg(long = "allow", group = "policy", value_delimiter = ',', value_parser = parse_action)]
    actions: Vec<DeviceRequestBodyPermission>,

    /// Lifetime of the issued key in seconds (default: until revoked)
    #[arg(long, value_parser = clap::value_parser!(i32).range(1..))]
    expires_in: Option<i32>,

    /// Recognizable name in the workspace activity log
    #[arg(long)]
    name: Option<String>,
}

fn parse_action(action: &str) -> Result<DeviceRequestBodyPermission, String> {
    serde_json::from_value(serde_json::Value::String(action.to_owned()))
        .map_err(|_| format!("unknown or session-only action '{action}'"))
}

impl LoginArgs {
    pub fn into_request(self) -> DeviceRequestBody {
        let preset = match self.preset.as_deref() {
            Some("read-only") => Some(DeviceRequestBodyPreset::ReadOnly),
            Some("deploy") => Some(DeviceRequestBodyPreset::Deploy),
            _ if self.full => Some(DeviceRequestBodyPreset::Full),
            _ => None,
        };
        DeviceRequestBody {
            preset,
            permissions: (!self.actions.is_empty()).then_some(self.actions),
            roles: (!self.roles.is_empty()).then_some(self.roles),
            name: self.name,
            expires_in: self.expires_in.map(i64::from),
        }
    }
}
