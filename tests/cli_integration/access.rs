use super::*;
use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};

const ID: &str = "01947940-392d-7f6a-9c70-8b5fc2a1c24c";
const HIDDEN: &str = "01947940-392d-7f6a-9c70-8b5fc2a1c24d";
const DOC: &str = "role \"Viewer\" { allow \"projects.read\"; }\n";
const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn request(url: &str, args: &[&str]) -> serde_json::Value {
    let output = nrz()
        .env("NRZ_API_URL", url)
        .args(["--token", "test-token", "access"])
        .args(args)
        .write_stdin(DOC)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    stdout_json(&output)
}

fn sharing(enabled: bool) -> serde_json::Value {
    json!({"id":ID,"databaseId":"database","branchId":"branch","projectId":"consumer","environmentId":"production","enabled":enabled})
}

#[test]
fn kdl_plan_apply_and_review_use_the_exact_document_and_digest() {
    let app = Router::new()
        .route(&format!("/v1/project-access/{ID}/permissions"),
            get(|| async {Json(json!({"projectId":ID,"permissions":["projects.read"],"availablePermissions":[]}))}))
        .route(
            "/v1/access/catalog",
            get(|headers: HeaderMap| async move {
                assert_eq!(headers["x-api-key"], "test-token");
                Json(json!({"actorId":"actor","sharing":[sharing(false)],"actors":[{"id":"new-agent","type":"agent","enrollmentPending":true}],"keys":[{"id":ID,"personal":true}]}))
            }),
        )
        .route(
            "/v1/access/validate",
            post(|Json(body): Json<serde_json::Value>| async move { Json(body) }),
        )
        .route(
            "/v1/access/plan",
            post(|Json(body): Json<serde_json::Value>| async move {
                assert_eq!(body, json!({"kdl":DOC}));
                Json(json!({"digest":DIGEST,"sharing":[sharing(true)],"hidden":true,"patchHidden":true,"activeUntil":"2027-01-01T10:00:00Z","approvals":[{"actions":["access.manage"],"activeUntil":"2027-01-02T10:00:00Z"}],
                "targetSets":[["a","b","c"]],"conditions":[{"actions":["dns.delete"],"by":["reviewer"],"ttlSeconds":900}],
                "sources":[{"id":"assignment","kind":"project","via":"consumer","direct":true,
                "groups":[{"id":"g","name":"Ops"}],"resources":[{"name":"Zones","id":"z","all":true}],
                "roles":[{"name":"Viewer","id":"v","actions":["projects.read"]}],
                "rules":[{"name":"Review","id":"r","actions":["projects.read"]}]}],
                "changes":[{"sourceIds":[0],"previousSourceIds":[],"canDelegate":true,"delegable":["logs.read"],
                "canDelegateWithApproval":true,"delegableWithApproval":["projects.read"],"canRemoveApprovalWithApproval":true,
                "actorId":"inactive","onEnable":true,"canRemoveApproval":false,"deploymentId":ID,"keyLimits":[{"id":"device-key","enabled":false,"excluded":["logs.read"]}],"targetId":"*","previousConditionIds":[0],"conditionIds":[]},{"branchId":"*","targetId":"a","targetSet":0,"exceptTargets":["b"],"conditionIds":[0]}]}))
            }),
        )
        .route(
            "/v1/access/apply",
            post(|Json(body): Json<serde_json::Value>| async move {
                assert_eq!(body, json!({"kdl":DOC,"digest":DIGEST,"requestId":ID}));
                Json(json!({"status":"pending","approval":{"id":ID}}))
            }),
        )
        .route(
            &format!("/v1/access/approvals/{ID}"),
            get(|| async {
                Json(json!({
                    "id": ID, "initiatorId": ID, "actorId": ID, "status": "pending", "digest": DIGEST,
                    "approvals": [{"by":["first","other"]},{"by":["second"]}],
                    "approvedBy": ["first"],
                    "consequences": ["policy update", "recipient alex", "offer expires in 24 hours"],
                    "policy": {
                        "plan": {
                            "digest": DIGEST, "changes": [], "sharing": [sharing(true)],
                            "approvals": [{"by":["first","other"]},{"by":["second"]},{"by":["covered"],"activeUntil":"2027-01-02T10:00:00Z"}],
                            "consequences": ["policy update"]
                        },
                        "previous": {"groups": [], "sharing": [{"id": ID, "enabled": false}]}
                    }
                }))
            }),
        )
        .route(
            &format!("/v1/access/approvals/{HIDDEN}"),
            get(|| async { Json(json!({
                "id":HIDDEN, "status":"pending","hidden":true, "approvedBy":[],
                "approvals":[{"by":[],"scope":{"redacted":true}}],
                "policy":{"plan":{"changes":[],"approvals":[{"by":["reviewer"]}]}}
            })) }),
        );
    let mut app = app;
    for op in ["approve", "cancel"] {
        app = app.route(
            &format!("/v1/access/approvals/{ID}/{op}"),
            post(|Json(body): Json<serde_json::Value>| async move { Json(body) }),
        );
    }
    let url = support::api_mock::spawn(app);
    let file = tempfile::NamedTempFile::new().unwrap();
    fs::write(file.path(), DOC).unwrap();
    assert_eq!(request(&url, &["catalog"])["actorId"], "actor");
    assert_eq!(
        request(&url, &["permissions", "--project-id", ID]),
        json!({"projectId":ID,"permissions":["projects.read"],"availablePermissions":[]})
    );
    assert_eq!(request(&url, &["validate", "-"])["kdl"], DOC);
    let plan = request(&url, &["plan", file.path().to_str().unwrap()]);
    assert_eq!(plan["digest"], DIGEST);
    assert_eq!(plan["hidden"], true);
    assert_eq!(plan["patchHidden"], true);
    assert_eq!(plan["changes"][0]["onEnable"], true);
    assert_eq!(plan["activeUntil"], "2027-01-01T10:00:00Z");
    let catalog = request(&url, &["catalog"]);
    assert_eq!(catalog["keys"][0]["personal"], true);
    assert_eq!(catalog["sharing"][0], sharing(false));
    let current = human_access(&url, &["catalog"]);
    assert!(
        current.contains("disabled inheritance for people and agents"),
        "{current}"
    );
    assert!(
        !current.contains("Service connections are unchanged"),
        "{current}"
    );
    assert!(
        human_access(&url, &["permissions", "--project-id", ID])
            .contains("0 of 1 granted actions available now.")
    );
    assert_eq!(plan["sharing"][0], sharing(true));
    let pending = request(&url, &["approvals", ID]);
    assert_eq!(
        pending["policy"]["previous"]["sharing"][0]["enabled"],
        false
    );
    assert_eq!(pending["policy"]["plan"]["sharing"][0], sharing(true));
    assert_eq!(catalog["actors"][0]["enrollmentPending"], true);
    let review = human_access(&url, &["plan", "-"]);
    for expected in [
        r#"Source [0] "assignment""#,
        r#"via "consumer""#,
        "direct member",
        r#"group "Ops" ("g")"#,
        r#"resources "Zones" ("z") all targets"#,
        r#"role "Viewer" ("v") ["projects.read"]"#,
        r#"rule "Review" ("r") ["projects.read"]"#,
        "sources before [], after [0]",
        r#"delegate independently ["logs.read"]"#,
        r#"delegate with approval ["projects.read"]"#,
        "remove own requirement with reviewer consent",
        r#"Change [0] actor "inactive", all current and future targets, deploymentId"#,
        r#"Change [0] key "device-key" (disabled), excluded actions ["logs.read"]."#,
        "Some details are outside your visibility.",
        "Delegation and removal of own approval requirements use the proposed policy without temporary grants.",
    ] {
        assert!(
            review.contains(expected),
            "{expected} missing from {review}"
        );
    }
    assert!(
        review.contains("enable inheritance for people and agents")
            && review.contains("Service connections are unchanged"),
        "{review}"
    );
    assert!(
        review.contains("Disabled actor inactive has no current access"),
        "{review}"
    );
    assert!(
        review.contains("Existing approval valid until 2027-01-01T10:00:00Z"),
        "{review}"
    );
    assert!(
        review.contains("0 outstanding approval requirements"),
        "{review}"
    );
    assert!(
        review.contains("device-key")
            && review.contains("excluded actions")
            && review.contains("2027-01-02T10:00:00Z"),
        "{review}"
    );
    assert!(review.contains("Some policy edits are outside your visibility."));
    assert!(
        !review.contains("cannot remove own requirement"),
        "{review}"
    );
    assert!(!review.contains("future deployments"), "{review}");
    assert!(
        review.contains("approval condition indexes before [0], after []"),
        "{review}"
    );
    assert_eq!(plan["changes"][0]["previousConditionIds"], json!([0]));
    assert_eq!(plan["changes"][0]["deploymentId"], ID);
    assert_eq!(plan["changes"][0]["targetId"], "*");
    let change = &plan["changes"][1];
    assert_eq!(change["branchId"], "*");
    assert!(review.contains("remaining and future branches"));
    assert_eq!(change["targetSet"], 0);
    assert_eq!(change["exceptTargets"], json!(["b"]));
    assert_eq!(plan["targetSets"][0], json!(["a", "b", "c"]));
    assert_eq!(change["conditionIds"], json!([0]));
    assert_eq!(plan["conditions"][0]["actions"], json!(["dns.delete"]));
    assert_eq!(
        request(
            &url,
            &["apply", "-", "--digest", DIGEST, "--request-id", ID]
        )["status"],
        "pending"
    );
    let detail = request(&url, &["approvals", ID]);
    assert_eq!(detail["digest"], DIGEST);
    assert_eq!(detail["policy"]["plan"]["digest"], DIGEST);
    assert_eq!(detail["policy"]["previous"]["groups"], json!([]));
    assert_eq!(detail["initiatorId"], ID);
    assert_eq!(
        detail["consequences"],
        json!([
            "policy update",
            "recipient alex",
            "offer expires in 24 hours"
        ])
    );
    let review = human_access(&url, &["approvals", ID]);
    assert!(
        review.contains("1 outstanding approval requirement."),
        "{review}"
    );
    assert!(
        !review.contains("2 outstanding approval requirements"),
        "{review}"
    );
    assert!(!review.contains("2027-01-02T10:00:00Z."), "{review}");
    assert!(
        review.contains("Additional consequence: recipient alex"),
        "{review}"
    );
    assert!(
        review.contains("Additional consequence: offer expires in 24 hours"),
        "{review}"
    );
    assert!(
        !review.contains("Additional consequence: policy update"),
        "{review}"
    );
    assert!(
        review.contains("enable inheritance for people and agents"),
        "{review}"
    );
    let approval = request(&url, &["approvals", HIDDEN]);
    assert_eq!(approval["id"], HIDDEN);
    assert_eq!(approval["approvals"][0]["scope"]["redacted"], true);
    let review = human_access(&url, &["approvals", HIDDEN]);
    assert!(
        review.contains(&format!("Request {HIDDEN} (pending).")),
        "{review}"
    );
    assert!(!review.contains("outstanding approval"), "{review}");
    for op in ["approve", "cancel"] {
        assert_eq!(
            request(&url, &[op, ID, "--digest", DIGEST]),
            json!({"digest":DIGEST})
        );
    }
}

#[test]
fn probes_preserve_the_actor_credential_and_resource() {
    let mut app = Router::new();
    for op in ["check", "explain"] {
        app = app.route(
            &format!("/v1/access/{op}"),
            post(|Json(body): Json<serde_json::Value>| async move { Json(body) }),
        );
    }
    let url = support::api_mock::spawn(app);
    for op in ["check", "explain"] {
        let decision = request(
            &url,
            &[
                op,
                "--actor-id",
                "person",
                "--kind",
                "workspace",
                "--target-id",
                ID,
                "--action",
                "approvals.decide",
                "--approval-id",
                ID,
            ],
        );
        assert_eq!(decision["approvalId"], ID);
        let deployment = request(
            &url,
            &[
                op,
                "--actor-id",
                "person",
                "--kind",
                "project",
                "--target-id",
                "project",
                "--action",
                "deployments.read",
                "--deployment-id",
                ID,
            ],
        );
        assert_eq!(deployment["deploymentId"], ID);
        let execution = request(
            &url,
            &[
                op,
                "--actor-id",
                "cloud-builder",
                "--kind",
                "project",
                "--target-id",
                "project",
                "--action",
                "deployments.read",
                "--deployment-id",
                ID,
                "--execution-id",
                ID,
            ],
        );
        assert_eq!(execution["executionId"], ID);
        for (kind, action) in [
            ("workspace", "agents.remove"),
            ("workspace", "billing.budget.read"),
            ("workspace", "billing.promotions.redeem"),
            ("workspace", "billing.pro.downgrade"),
            ("workspace", "workspace.audit.export"),
            ("project", "deployments.hooks.read"),
            ("project", "deployments.hooks.reveal"),
            ("project", "deployments.hooks.create"),
            ("project", "deployments.hooks.revoke"),
        ] {
            let inspection = request(
                &url,
                &[
                    op,
                    "--actor-id",
                    "person",
                    "--kind",
                    kind,
                    "--target-id",
                    kind,
                    "--action",
                    action,
                ],
            );
            assert_eq!(inspection["kind"], kind);
            assert_eq!(inspection["targetId"], kind);
            assert_eq!(inspection["action"], action);
        }
        let response = request(
            &url,
            &[
                op,
                "--actor-id",
                "person",
                "--kind",
                "zone",
                "--target-id",
                "zone-a",
                "--action",
                "dns.read",
                "--key-id",
                "key",
            ],
        );
        assert_eq!(
            response,
            json!({"actorId":"person","kind":"zone","targetId":"zone-a","action":"dns.read","keyId":"key"})
        );
    }
}

#[test]
fn approval_required_only_prints_safe_resume_data() {
    let url=support::api_mock::spawn(Router::new().route("/v1/access/catalog",get(|headers:HeaderMap| async move {
        assert_eq!(headers["x-access-request-id"],ID);
        (StatusCode::CONFLICT,Json(json!({"code":"CONFLICT","message":"approval","details":{"reason":"APPROVAL_REQUIRED","requestId":ID,"digest":DIGEST,"private":"sensitive"}})))
    })));
    let output = nrz()
        .env("NRZ_API_URL", url)
        .args([
            "--access-request-id",
            ID,
            "--token",
            "test-token",
            "access",
            "catalog",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error = stdout_json(&output);
    assert_eq!(error["code"], "APPROVAL_REQUIRED");
    assert_eq!(error["details"], json!({"requestId":ID,"digest":DIGEST}));
}

#[test]
fn login_rejects_conflicting_policies_and_modifying_existing_keys() {
    nrz()
        .args(["login", "--full", "--allow", "dns.read"])
        .assert()
        .failure();
    nrz()
        .args(["login", "--preset", "deploy", "--role", "Reviewer"])
        .assert()
        .failure();
    nrz()
        .args(["login", "--allow", "agents.remove"])
        .assert()
        .failure();
    nrz()
        .args(["login", "--allow", "keys.issue"])
        .assert()
        .failure();
    nrz()
        .args(["login", "--preset", "deploy", "--token", "test-token"])
        .assert()
        .failure()
        .stdout(contains("require device authorization"));
}

#[test]
fn request_temporary_access_uses_the_caller_and_exact_target() {
    let url = support::api_mock::spawn(Router::new().route(
        "/v1/access/request",
        post(|Json(body): Json<serde_json::Value>| async move {
            assert_eq!(body, json!({"keyId":ID,"actorId":"self","kind":"database","targetId":"database","action":"kaiki.branches.read","branchId":"branch"}));
            Json(json!({"status":"pending","approval":{"id":ID}}))
        }),
    ));
    let args = [
        "request",
        "--actor-id",
        "self",
        "--kind",
        "database",
        "--target-id",
        "database",
        "--action",
        "kaiki.branches.read",
        "--branch-id",
        "branch",
        "--key-id",
        ID,
    ];
    assert_eq!(request(&url, &args)["approval"]["id"], ID);
}

#[test]
fn approval_decisions_need_an_exact_request_and_cannot_grant_temporary_access() {
    for (operation, action, id, reason) in [
        ("explain", "approvals.decide", false, "--approval-id"),
        ("check", "team.read", true, "--approval-id"),
        ("request", "approvals.decide", true, "Temporary access"),
        ("request", "approvals.decide", false, "Temporary access"),
        ("request", "team.read", true, "Temporary access"),
        ("check", "access.expand", false, "access plan"),
    ] {
        let mut command = nrz();
        command.env("NRZ_API_URL", "http://127.0.0.1:1").args([
            "--token",
            "test-token",
            "access",
            operation,
            "--actor-id",
            "person",
            "--kind",
            "workspace",
            "--target-id",
            ID,
            "--action",
            action,
        ]);
        if id {
            command.args(["--approval-id", ID]);
        }
        command.assert().failure().stdout(contains(reason));
    }
}

#[test]
fn checks_reject_context_from_a_different_actor_or_resource() {
    let reject = |kind: &str, action: &str, context: &[&str], reason: &str| {
        nrz()
            .env("NRZ_API_URL", "http://127.0.0.1:1")
            .args(["--token", "test-token", "access", "check"])
            .args(["--actor-id", "person", "--kind", kind, "--target-id", ID])
            .args(["--action", action])
            .args(context)
            .assert()
            .failure()
            .stdout(contains(reason));
    };
    reject(
        "project",
        "deployments.read",
        &["--branch-id", ID],
        "--branch-id requires --kind database",
    );
    reject(
        "database",
        "kaiki.branches.read",
        &["--deployment-id", ID],
        "--deployment-id requires --kind project",
    );
    reject(
        "project",
        "deployments.read",
        &["--deployment-id", ID, "--execution-id", HIDDEN],
        "--execution-id requires --actor-id cloud-builder",
    );
    reject(
        "project",
        "approvals.decide",
        &["--approval-id", ID],
        "--approval-id requires --kind workspace",
    );
}

fn human_access(url: &str, args: &[&str]) -> String {
    let human = nrz()
        .env("NRZ_API_URL", url)
        .env_remove("NRZ_JSON")
        .arg("--human")
        .args(["--token", "test-token", "access"])
        .args(args)
        .write_stdin(DOC)
        .output()
        .unwrap();
    let review = String::from_utf8_lossy(&human.stderr);
    assert!(human.status.success(), "{review}");
    assert!(human.stdout.is_empty());
    review.into_owned()
}

#[test]
fn current_controls_distinguish_an_explicit_denial_from_hidden_information() {
    let url = support::api_mock::spawn(Router::new().route(
        "/v1/access/explain",
        post(|Json(body): Json<serde_json::Value>| async move {
            let mut answer = json!({
                "allowed": false, "reason": "denied", "sources": [], "approvals": [],
                "canDelegate": false, "canRemoveApproval": false, "ttlSeconds": null
            });
            if body["keyId"] == HIDDEN {
                answer["reason"] = json!("credential");
                answer["hidden"] = json!(true);
            }
            Json(answer)
        }),
    ));
    let mut args = vec![
        "explain",
        "--actor-id",
        ID,
        "--kind",
        "zone",
        "--target-id",
        ID,
        "--action",
        "dns.read",
    ];
    let visible = human_access(&url, &args);
    assert!(
        visible.contains(
            "Access: cannot delegate independently, cannot remove own requirement independently."
        ),
        "{visible}"
    );
    assert!(!visible.contains("outside your visibility"), "{visible}");
    args.extend(["--key-id", HIDDEN]);
    let hidden = human_access(&url, &args);
    assert!(
        hidden.contains("Some details are outside your visibility."),
        "{hidden}"
    );
    assert!(!hidden.contains("Access: cannot"), "{hidden}");
    for result in [visible, hidden] {
        assert!(
            result
                .contains("Current controls include active approvals for the selected credential."),
            "{result}"
        );
        assert!(!result.contains("proposed policy"), "{result}");
    }
}

#[test]
fn default_branch_is_resolved_by_the_server_and_shown_in_the_review() {
    let url = support::api_mock::spawn(Router::new().route(
        "/v1/access/request",
        post(|Json(body): Json<serde_json::Value>| async move {
            assert_eq!(body, json!({"actorId":ID,"kind":"database","targetId":ID,"action":"kaiki.credentials.read"}));
            Json(json!({"status":"pending","approval":{"id":ID,"command":"access.request",
             "consequences":[format!("kaiki.credentials.read database {ID} {HIDDEN} family-credential")]}}))
        }),
    ));
    let args = [
        "request",
        "--actor-id",
        ID,
        "--kind",
        "database",
        "--target-id",
        ID,
        "--action",
        "kaiki.credentials.read",
    ];
    let result = human_access(&url, &args);
    assert!(result.contains(HIDDEN), "{result}");
    assert!(result.contains("Shared primary password"), "{result}");
    assert_eq!(
        request(&url, &args)["approval"]["consequences"][0],
        format!("kaiki.credentials.read database {ID} {HIDDEN} family-credential")
    );
}

#[test]
fn shared_password_notices_follow_the_server_scope_in_every_review() {
    const POLICY: &str = "2afaedeb-98b7-41aa-b06f-bd0051972262";
    let policy = json!({
        "actorId":"submitter","id":POLICY,"status":"pending","command":"access.apply",
        "approvals":[{"by":["reviewer"]}],"approvedBy":[],"digest":DIGEST,
        "consequences":["family-credential"],
        "policy":{"plan":{
            "consequences":["family-credential"],
            "changes":[{"kind":"role","actorId":"service","targetId":"primary","environmentId":"prod","sourceIds":[0]}],
            "sources":[{"id":"direct"}],"digest":DIGEST
        }}
    });
    let url = support::api_mock::spawn(Router::new()
        .route("/v1/access/catalog",get(||async { Json(json!({"targets":[
            {"id":"primary","kind":"role","familyCredential":true},
            {"id":"secondary","kind":"role"}
        ]})) }))
        .route("/v1/access/explain",post(||async { Json(json!({"familyCredential":true,"allowed":false,"reason":"credential"})) }))
        .route(&format!("/v1/access/approvals/{ID}"),get(||async { Json(json!({"consequences":[format!("kaiki.credentials.read database {ID} {HIDDEN} family-credential")]})) }))
        .route(&format!("/v1/access/approvals/{POLICY}"),get(move ||async move { Json(policy) }))
        .route(&format!("/v1/access/approvals/{HIDDEN}"),get(||async { Json(json!({"consequences":[format!("kaiki.credentials.read database {ID} {HIDDEN}")]})) }))
    );
    let explain = [
        "explain",
        "--actor-id",
        ID,
        "--kind",
        "database",
        "--target-id",
        ID,
        "--action",
        "kaiki.credentials.read",
        "--branch-id",
        HIDDEN,
    ];
    assert_eq!(request(&url, &explain)["familyCredential"], true);
    let catalog = human_access(&url, &["catalog"]);
    let separate = human_access(&url, &["approvals", HIDDEN]);
    assert!(!separate.contains("Shared primary password"), "{separate}");
    assert!(catalog.contains(r#"Shared primary role "primary"."#));
    assert!(!catalog.contains(r#"Shared primary role "secondary"."#));
    for text in [
        catalog,
        human_access(&url, &explain),
        human_access(&url, &["approvals", ID]),
        human_access(&url, &["approvals", POLICY]),
        review_plan(json!({"consequences":["family-credential"]})),
    ] {
        assert_eq!(text.matches("Shared primary password").count(), 1, "{text}");
        assert!(
            text.contains("whole database") && text.contains("approvals covering every branch")
        );
    }
    assert!(
        !review_plan(json!({"consequences":["service-connection"]}))
            .contains("Shared primary password")
    );
}

#[test]
fn plans_preserve_selector_paths_and_actor_specific_exceptions() {
    let plan = json!({
        "targetSets":[["a","b","c"],["a","b"],["b","c"]],
        "conditions":[{"scope":{"kind":"project","sourceId":"entry","targets":{"sets":[1,2]}}}],
        "selectors":[{"kind":"project","inline":1,"resources":[
            {"id":"r","name":"West","targets":2},{"id":"f","name":"Future","targets":"all"}
        ]}],
        "sources":[{"id":"entry","kind":"project","selector":0}],
        "changes":[
            {"actorId":"anna","targetSet":0,"targetId":"a","exceptTargets":["b"],"sourceIds":[0],"conditionIds":[0],"previousConditionIds":[]},
            {"actorId":"sam","targetSet":0,"targetId":"b","exceptTargets":["a"],"sourceIds":[0],"conditionIds":[0]}
        ],
        "approvals":[], "extra":{"future":"untouched"}
    });
    let review = review_plan(plan);
    for expected in [
        r#"Target set [0] ["a","b","c"]"#,
        r#"Target set [1] ["a","b"]"#,
        r#"Target set [2] ["b","c"]"#,
        "Selector [0] inline target set [1]",
        r#"Selector [0] resources "West" ("r") target set [2]"#,
        r#"Selector [0] resources "Future" ("f") all current and future targets"#,
        "Condition [0] union of target sets [1,2] (count each target once)",
        "selector [0]",
        r#"Change [0] actor "anna", target set [0] except ["b"]: sources unchanged [0]"#,
        r#"Change [1] actor "sam", target set [0] except ["a"]: sources unchanged [0], approval condition indexes [0]"#,
    ] {
        assert_eq!(
            review.matches(expected).count(),
            1,
            "{expected} in {review}"
        );
    }
}

#[test]
fn machine_output_preserves_json_numbers_and_validates_the_entire_document() {
    let url = support::api_mock::spawn(
        Router::new()
            .route(
                "/v1/access/catalog",
                get(|| async {
                    "{\r\n\"extra\":1234567890123456789012345,\n\"label\":\"x\\ny\"\n}"
                }),
            )
            .route("/v1/access/plan", post(|| async { "{}{}" })),
    );
    for method in [&["catalog"][..], &["plan", "-"]] {
        let output = nrz()
            .env("NRZ_API_URL", &url)
            .args(["--token", "test-token", "access"])
            .args(method)
            .write_stdin(DOC)
            .output()
            .unwrap();
        let data = String::from_utf8(output.stdout).unwrap();
        assert_eq!(data.lines().count(), 1);
        let value: serde_json::Value = serde_json::from_str(&data).unwrap();
        if method[0] == "catalog" {
            assert!(output.status.success());
            assert!(data.contains("1234567890123456789012345"));
            assert_eq!(value["label"], "x\ny");
        } else {
            assert!(!output.status.success());
            assert!(value["error"].is_string(), "{value}");
        }
    }
}

fn review_plan(plan: serde_json::Value) -> String {
    let response = plan.clone();
    let url = support::api_mock::spawn(Router::new().route(
        "/v1/access/plan",
        post(move || async move { Json(response) }),
    ));
    assert_eq!(request(&url, &["plan", "-"]), plan);
    human_access(&url, &["plan", "-"])
}

#[test]
fn plans_only_describe_future_objects_for_the_selected_wildcards() {
    for (branch, deployment) in [("primary", ID), ("*", ID), ("primary", "*"), ("*", "*")] {
        let review = review_plan(json!({
            "changes":[
                {"actorId":"sam","kind":"database","targetId":"database","branchId":branch,"sourceIds":[]},
                {"actorId":"sam","kind":"project","targetId":"project","deploymentId":deployment,"sourceIds":[]}
            ]
        }));
        assert_eq!(
            review.contains("remaining and future branches"),
            branch == "*",
            "{review}"
        );
        assert_eq!(
            review.contains("remaining and future deployments"),
            deployment == "*",
            "{review}"
        );
    }
}

#[test]
fn branch_sets_pair_databases_and_branches_before_exclusions() {
    let review = review_plan(json!({
        "targetSets":[["db1","db2","db3"],["z","a","b"]],
        "changes":[
            {"actorId":"sam","kind":"database","targetSet":0,"targetId":"db2","branchSet":1,"branchId":"a","exceptTargets":["db1"],"sourceIds":[0]},
            {"actorId":"sam","kind":"database","targetId":"db1","branchId":"z","sourceIds":[1]},
            {"actorId":"sam","kind":"database","targetSet":0,"targetId":"db1","branchId":"*","sourceIds":[]}
        ],
        "sources":[{"id":"bulk"},{"id":"special"}]
    }));
    for expected in [
        r#"Target set [0] ["db1","db2","db3"]"#,
        r#"Target set [1] ["z","a","b"]"#,
        "same index before exclusions. targetId and branchId identify the first remaining pair",
        r#"Change [0] actor "sam", databases from target set [0] paired by position with branches from target set [1] except pairs for databases ["db1"]: sources unchanged [0]"#,
        r#"Change [1] actor "sam", target "db1", branchId "z": sources unchanged [1]"#,
        r#"Change [2] actor "sam", target set [0], branchId "*": sources unchanged []"#,
    ] {
        assert_eq!(
            review.matches(expected).count(),
            1,
            "{expected} in {review}"
        );
    }
}

#[test]
fn approval_pages_keep_summaries_separate_from_request_details() {
    const CURSOR: &str = "2afaedeb-98b7-41aa-b06f-bd0051972262";
    fn page() -> serde_json::Value {
        json!({"approvals":[
            {"id":ID,"actorId":"actor","command":"access.apply","status":"pending","createdAt":"2027-01-01T10:00:00Z","expiresAt":"2027-01-03T10:00:00Z","voted":false},
            {"id":HIDDEN,"actorId":"other","initiatorId":ID,"command":"logs.read","status":"approved","createdAt":"2027-01-01T11:00:00Z","expiresAt":"2027-01-03T11:00:00Z","activeUntil":"2027-01-01T11:10:00Z","voted":true}
        ],"nextCursor":CURSOR,"future":{"untouched":true}})
    }
    let url = support::api_mock::spawn(Router::new().route(
        "/v1/access/approvals",
        get(|uri: axum::http::Uri| async move {
            match uri.query() {
                None | Some("") => Json(page()),
                Some(query) => {
                    assert_eq!(query, format!("cursor={CURSOR}"));
                    Json(json!({"approvals":[]}))
                }
            }
        }),
    ));
    assert_eq!(request(&url, &["approvals"]), page());
    let review = human_access(&url, &["approvals"]);
    for line in [
        format!("Request {ID} (pending). access.apply · actor actor · no vote from you"),
        format!("Request {HIDDEN} (approved). logs.read · actor other · you voted"),
        format!("initiated by {ID}"),
        "created 2027-01-01T10:00:00Z · expires 2027-01-03T10:00:00Z".into(),
        "active until 2027-01-01T11:10:00Z".into(),
        "nrz access approvals <ID>".into(),
        "nrz access approve <ID> --digest <DIGEST>".into(),
        format!("nrz access approvals --cursor {CURSOR}"),
    ] {
        assert!(review.contains(&line), "{line} missing from {review}");
    }
    assert!(!review.contains("outstanding approval"));
    let next = ["approvals", "--cursor", CURSOR];
    assert_eq!(request(&url, &next), json!({"approvals":[]}));
    let last = human_access(&url, &next);
    assert!(last.contains("No approval requests on this page."));
    assert!(!last.contains("--cursor"));
}

#[test]
fn approval_cursors_require_a_uuid_and_exclude_request_ids() {
    for args in [
        &["--cursor", "bad"][..],
        &[ID, "--cursor", HIDDEN],
        &["--cursor", HIDDEN, ID],
    ] {
        let output = nrz()
            .args(["--token", "test-token", "access", "approvals"])
            .args(args)
            .env("NRZ_API_URL", "http://127.0.0.1:1")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains("--cursor"), "{error}");
    }
}

#[test]
fn actor_sets_cover_every_member_in_previews_and_approval_details() {
    let plan = json!({
        "actorSets":[["anna","sam"],["pat","lee"]],
        "targetSets":[["a","b","c"],["beta","gamma","alpha"]],
        "changes":[
            {"actorId":"anna","actorSet":0,"targetId":"c","sourceIds":[0]},
            {"actorId":"anna","actorSet":0,"targetId":"a","targetSet":0,"exceptTargets":["c"],"sourceIds":[1]},
            {"actorId":"pat","actorSet":1,"onEnable":true,"targetId":"b","targetSet":0,"branchSet":1,"branchId":"gamma","exceptTargets":["a"],"sourceIds":[2]},
            {"actorId":"pat","actorSet":1,"onEnable":true,"targetId":"a","branchId":"beta","sourceIds":[2]},
            {"actorId":"erin","targetId":"a","sourceIds":[1],"conditionIds":[],"canDelegate":false,"canRemoveApproval":false,
             "keyLimits":[{"id":ID,"enabled":true,"excluded":["projects.read"]}]},
            {"actorId":"erin","kind":"project","targetId":"a","deploymentId":ID,"sourceIds":[1]},
            {"actorId":"erin","kind":"project","targetId":"a","targetSet":0,"exceptTargets":["c"],"deploymentId":"*","sourceIds":[1]},
            {"actorId":"pat","actorSet":1,"onEnable":true,"kind":"database","targetId":"a","targetSet":0,"branchId":"*","sourceIds":[2]}
        ],
        "sources":[{"id":"direct"},{"id":"group"},{"id":"sharing"}],
        "approvals":[],
        "digest":DIGEST
    });
    let approval = json!({
        "actorId":"submitter","id":ID,"status":"pending","command":"access.apply",
        "approvals":[{"by":["reviewer"]}],"approvedBy":[],"digest":DIGEST,
        "policy":{"plan":plan,"previous":{}}
    });
    let result = approval.clone();
    let mut approved = approval.clone();
    approved["status"] = json!("approved");
    approved["approvedBy"] = json!(["reviewer"]);
    let decision = approved.clone();
    let url = support::api_mock::spawn(
        Router::new()
            .route(
                &format!("/v1/access/approvals/{ID}"),
                get(move || async move { Json(result) }),
            )
            .route(
                &format!("/v1/access/approvals/{ID}/approve"),
                post(move |Json(body): Json<serde_json::Value>| async move {
                    assert_eq!(body, json!({"digest": DIGEST}));
                    Json(decision)
                }),
            ),
    );
    assert_eq!(request(&url, &["approvals", ID]), approval);
    let detail = human_access(&url, &["approvals", ID]);
    assert!(detail.contains("1 outstanding approval requirement."));
    let approve = ["approve", ID, "--digest", DIGEST];
    assert_eq!(request(&url, &approve), approved);
    let confirmed = human_access(&url, &approve);
    assert!(confirmed.contains("0 outstanding approval requirements."));
    for review in [review_plan(plan), detail, confirmed] {
        for expected in [
            r#"Actor set [0] ["anna","sam"]"#,
            r#"Actor set [1] ["pat","lee"]"#,
            r#"Change [0] each actor in actor set [0], target "c": sources unchanged [0]"#,
            r#"Change [1] each actor in actor set [0], target set [0] except ["c"]: sources unchanged [1]"#,
            r#"Change [2] each actor in actor set [1], databases from target set [0] paired by position with branches from target set [1] except pairs for databases ["a"]: sources unchanged [2]"#,
            r#"Change [3] each actor in actor set [1], target "a", branchId "beta": sources unchanged [2]"#,
            r#"Change [4] actor "erin", target "a": sources unchanged [1], cannot delegate independently, cannot remove own requirement independently."#,
            r#"Change [4] key "01947940-392d-7f6a-9c70-8b5fc2a1c24c" (enabled), excluded actions ["projects.read"]."#,
            "Each disabled actor in actor set [1] has no current access.",
            r#"Change [5] actor "erin", target "a", deploymentId "01947940-392d-7f6a-9c70-8b5fc2a1c24c": sources unchanged [1]"#,
            r#"Change [6] actor "erin", target set [0] except ["c"], deploymentId "*": sources unchanged [1]"#,
            r#"Change [7] each actor in actor set [1], target set [0], branchId "*": sources unchanged [2]"#,
            r#"Project deploymentId "*" covers remaining and future deployments in each selected project, excluding deployments listed separately for the same actor and project."#,
            r#"Kaiki branchId "*": remaining and future branches, excluding branches listed separately."#,
            "Plan: 8 change rows",
        ] {
            assert_eq!(
                review.matches(expected).count(),
                1,
                "{expected} in {review}"
            );
        }
        assert!(!review.contains("Disabled actor pat"), "{review}");
    }
}

#[test]
fn deployment_wildcards_are_only_for_reviews() {
    for command in ["check", "explain", "request"] {
        let output = nrz()
            .args([
                "--token",
                "test-token",
                "access",
                command,
                "--actor-id",
                "person",
                "--kind",
                "project",
                "--target-id",
                ID,
                "--action",
                "deployments.read",
                "--deployment-id",
                "*",
            ])
            .env("NRZ_API_URL", "http://127.0.0.1:1")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains("--deployment-id"), "{error}");
    }
}
