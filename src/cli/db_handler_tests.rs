use super::*;

fn database(id: &str, name: &str, projects: &[&str]) -> ManagedDatabase {
    ManagedDatabase {
        id: id.to_string(),
        product_id: None,
        db_name: Some(name.to_string()),
        status: None,
        cu_size: None,
        pg_version: None,
        kaiki_status: None,
        operations_available: None,
        project_attachments: projects
            .iter()
            .map(|id| ProjectAttachment {
                project_id: id.parse().unwrap(),
                auto_inject_db_url: false,
                env_var_name: "DATABASE_URL".into(),
                ..Default::default()
            })
            .collect(),
    }
}

#[test]
fn explicit_database_id_must_be_attached_to_project() {
    let databases = vec![
        database(
            "db-current",
            "current",
            &["11111111-1111-4111-8111-111111111111"],
        ),
        database(
            "db-other",
            "other",
            &["22222222-2222-4222-8222-222222222222"],
        ),
    ];
    assert!(
        select_database(
            &databases,
            Some("11111111-1111-4111-8111-111111111111"),
            Some("db-other")
        )
        .is_err()
    );
    assert_eq!(
        select_database(
            &databases,
            Some("11111111-1111-4111-8111-111111111111"),
            Some("db-current")
        )
        .unwrap()
        .id,
        "db-current"
    );
}

#[test]
fn unavailable_limits_do_not_imply_a_plan_or_hide_database_information() {
    let list = ListResponse::from(nrz_api::Database200Response {
        capabilities_unavailable: true,
        ..Default::default()
    });
    let info = DbInfoResponse::from(nrz_api::Database200Response3 {
        capabilities_unavailable: true,
        ..Default::default()
    });
    for value in [
        serde_json::to_value(list).unwrap(),
        serde_json::to_value(info).unwrap(),
    ] {
        assert_eq!(value["capabilitiesUnavailable"], true);
        assert!(value["plan"].is_null());
        assert_eq!(value["allowedCuSizes"], serde_json::json!([]));
    }
}

#[test]
fn operation_availability_survives_both_catalog_and_detail_projection() {
    for available in [None, Some(false), Some(true)] {
        let list = ListResponse::from(nrz_api::Database200Response {
            data: vec![nrz_api::Database200ResponseDatum {
                operations_available: available,
                ..Default::default()
            }],
            ..Default::default()
        });
        let info = DbInfoResponse::from(nrz_api::Database200Response3 {
            operations_available: available,
            permissions: vec!["kaiki.databases.read".into()],
            main_branch_permissions: vec!["kaiki.sql.execute".into()],
            ..Default::default()
        });
        assert_eq!(info.permissions, ["kaiki.databases.read"]);
        assert_eq!(info.main_branch_permissions, ["kaiki.sql.execute"]);
        for db in [&list.data[0], &info.db] {
            let value = serde_json::to_value(db).unwrap();
            assert_eq!(
                value.get("operationsAvailable"),
                available.map(serde_json::Value::Bool).as_ref()
            );
        }
    }
}

#[test]
fn create_body_serializes_server_contract_and_validates_size() {
    let body = wire::create_body(Some("primary".into()), Some(0.5), Some(17)).unwrap();
    assert_eq!(
        serde_json::to_value(body).unwrap(),
        serde_json::json!({"dbName":"primary","cuSize":0.5,"pgVersion":17})
    );
    assert!(wire::create_body(None, Some(0.75), None).is_err());
    assert!(wire::create_body(None, Some(f64::NAN), None).is_err());
}

#[test]
fn project_attachment_body_serializes_server_contract() {
    let body = binding_body(&explicit_binding_args()).unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(body).unwrap(),
        serde_json::json!({"serviceId":"11111111-1111-4111-8111-111111111111","productEnvironmentId":"22222222-2222-4222-8222-222222222222","ownerProductEnvironmentId":"33333333-3333-4333-8333-333333333333","providerBranchId":"provider-branch-exact","isFunctionsDefault":false,"envVarName":"DATABASE_URL","autoInjectDbUrl":true})
    );
}

#[test]
fn managed_database_uses_project_attachment_settings() {
    let mut db = database("db", "primary", &["33333333-3333-4333-8333-333333333333"]);
    db.project_attachments[0].auto_inject_db_url = true;
    db.project_attachments[0].env_var_name = "APP_DATABASE_URL".into();
    assert_eq!(
        db.auto_inject_db_url_for_project("33333333-3333-4333-8333-333333333333"),
        Some(true)
    );
    assert_eq!(
        db.env_var_name_for_project("33333333-3333-4333-8333-333333333333"),
        Some("APP_DATABASE_URL")
    );
}

#[test]
fn database_selection_requires_a_unique_attachment_or_exact_id() {
    let mut databases = vec![
        database("first", "same", &["33333333-3333-4333-8333-333333333333"]),
        database("second", "same", &["33333333-3333-4333-8333-333333333333"]),
    ];
    assert!(
        select_database(
            &databases,
            Some("33333333-3333-4333-8333-333333333333"),
            None
        )
        .is_err()
    );
    assert!(
        select_database(
            &databases,
            Some("33333333-3333-4333-8333-333333333333"),
            Some("same")
        )
        .is_err()
    );
    assert_eq!(
        select_database(
            &databases,
            Some("33333333-3333-4333-8333-333333333333"),
            Some("second")
        )
        .unwrap()
        .id,
        "second"
    );
    databases[0].project_attachments[0].auto_inject_db_url = true;
    assert_eq!(
        select_database(
            &databases,
            Some("33333333-3333-4333-8333-333333333333"),
            None
        )
        .unwrap()
        .id,
        "first"
    );
    databases[1].project_attachments[0].auto_inject_db_url = true;
    assert!(
        select_database(
            &databases,
            Some("33333333-3333-4333-8333-333333333333"),
            None
        )
        .is_err()
    );
}

fn explicit_binding_args() -> ConfigArgs {
    use clap::Parser;
    ConfigArgs::parse_from([
        "config",
        "--service-id",
        "11111111-1111-4111-8111-111111111111",
        "--product-environment-id",
        "22222222-2222-4222-8222-222222222222",
        "--owner-product-environment-id",
        "33333333-3333-4333-8333-333333333333",
        "--provider-branch-id",
        "provider-branch-exact",
        "--auto-inject",
        "true",
        "--env-var",
        "DATABASE_URL",
        "--functions-default",
        "false",
    ])
}

#[test]
fn role_choice_is_explicit_and_never_resets_a_binding_by_omission() {
    use clap::Parser;
    let id = uuid::Uuid::now_v7();
    let mut args = explicit_binding_args();
    let document = |selection: &ConfigArgs| {
        serde_json::to_value(binding_body(selection).unwrap().unwrap()).unwrap()
    };
    assert!(document(&args).get("managedUserId").is_none());
    args.user_id = Some(id);
    assert_eq!(document(&args)["managedUserId"], id.to_string());
    args.user_id = None;
    args.primary_role = true;
    assert_eq!(
        document(&args).get("managedUserId"),
        Some(&serde_json::Value::Null)
    );
    assert!(
        ConfigArgs::try_parse_from(["config", "--primary-role", "--user-id", &id.to_string()])
            .is_err()
    );
    assert!(
        ConfigArgs::try_parse_from(["config", "--user-id", &uuid::Uuid::nil().to_string()])
            .is_err()
    );
    for only in [
        vec!["config", "--primary-role"],
        vec![
            "config",
            "--user-id",
            "11111111-1111-4111-8111-111111111111",
        ],
    ] {
        assert!(binding_body(&ConfigArgs::parse_from(only)).is_err());
    }
}

#[test]
fn binding_changes_require_all_four_explicit_targets() {
    use clap::Parser;
    let args = ConfigArgs::parse_from(["config", "--auto-inject", "true"]);
    assert!(
        binding_body(&args)
            .unwrap_err()
            .downcast_ref::<output::CodedError>()
            .is_some_and(|error| error.code == "BINDING_TARGET_REQUIRED")
    );
    assert!(
        binding_body(&ConfigArgs::parse_from(["config"]))
            .unwrap()
            .is_none()
    );
    for missing in [
        "service",
        "consumer",
        "owner",
        "branch",
        "empty-branch",
        "nil-service",
    ] {
        let mut args = explicit_binding_args();
        match missing {
            "service" => args.service_id = None,
            "consumer" => args.product_environment_id = None,
            "owner" => args.owner_product_environment_id = None,
            "branch" => args.provider_branch_id = None,
            "empty-branch" => args.provider_branch_id = Some(" ".into()),
            "nil-service" => args.service_id = Some(uuid::Uuid::nil()),
            _ => unreachable!(),
        }
        assert!(
            binding_body(&args)
                .unwrap_err()
                .downcast_ref::<output::CodedError>()
                .is_some_and(|error| error.code == "BINDING_TARGET_REQUIRED"),
            "{missing}"
        );
    }
}

#[test]
fn project_summary_does_not_choose_between_service_environment_bindings() {
    let project = "33333333-3333-4333-8333-333333333333";
    let mut db = database("db", "primary", &[project, project]);
    db.project_attachments[0].auto_inject_db_url = true;
    assert!(db.is_attached_to_project(project));
    assert!(db.auto_inject_db_url_for_project(project).is_none());
    assert!(db.env_var_name_for_project(project).is_none());
}

#[test]
fn database_selection_counts_an_injected_database_once_across_service_bindings() {
    let project = "33333333-3333-4333-8333-333333333333";
    let mut databases = [
        database("first", "a", &[project, project]),
        database("second", "b", &[project]),
    ];
    for binding in &mut databases[0].project_attachments {
        binding.auto_inject_db_url = true;
    }
    assert_eq!(
        select_database(&databases, Some(project), None).unwrap().id,
        "first"
    );
    databases[1].project_attachments[0].auto_inject_db_url = true;
    assert!(select_database(&databases, Some(project), None).is_err());
    databases[0].project_attachments[0].auto_inject_db_url = false;
    assert!(select_database(&databases, Some(project), None).is_err());
    assert_eq!(
        select_database(&databases, Some(project), Some("second"))
            .unwrap()
            .id,
        "second"
    );
}

#[test]
fn database_only_product_resolves_its_owned_database_without_attachment() {
    let project = "11111111-1111-4111-8111-111111111111";
    let mut owned = database("db-owned", "primary", &[]);
    owned.product_id = Some(project.into());
    let databases = vec![owned, database("db-legacy", "legacy", &[])];
    assert_eq!(
        select_database(&databases, Some(project), None).unwrap().id,
        "db-owned"
    );
    assert!(select_database(&databases, Some(project), Some("legacy")).is_err());
    assert!(select_database(&databases, None, None).is_err());
}

#[test]
fn binding_mode_is_explicit_and_preserves_omission() {
    let mut args = explicit_binding_args();
    for (mode, expected) in [
        (ConnectionMode::Direct, false),
        (ConnectionMode::Pooled, true),
    ] {
        args.mode = Some(mode);
        let wire = serde_json::to_value(binding_body(&args).unwrap().unwrap()).unwrap();
        assert_eq!(wire["usePooler"], expected);
    }
}
