use crate::manifest::OnrezaBuildOutputManifestLayersItemEntry;

#[test]
fn manifest_compute_entry_obeys_platform_path_limit() {
    let longest_valid = "a".repeat(512);
    assert!(
        longest_valid
            .parse::<OnrezaBuildOutputManifestLayersItemEntry>()
            .is_ok()
    );

    let too_long = "a".repeat(513);
    assert!(
        too_long
            .parse::<OnrezaBuildOutputManifestLayersItemEntry>()
            .is_err()
    );
}

#[test]
fn process_idle_timeout_is_a_bounded_scalar_on_the_wire() {
    use crate::manifest::OnrezaBuildOutputManifestLayersItemRuntime as Runtime;
    use serde_json::json;

    for seconds in [0, 5, 42, 300] {
        let wire = json!({"idleTimeoutSeconds": seconds});
        let runtime = serde_json::from_value::<Runtime>(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(runtime).unwrap(), wire);
    }
    for invalid in [
        json!(-1),
        json!(1),
        json!(4),
        json!(301),
        json!(5.5),
        json!({}),
    ] {
        let wire = json!({"idleTimeoutSeconds": invalid});
        assert!(
            serde_json::from_value::<Runtime>(wire.clone()).is_err(),
            "{wire}"
        );
    }
}
