use super::*;

#[test]
fn relay_probes_only_use_platform_edge_origins() {
    assert_eq!(
        relay_origin("edge-spb-azusa").unwrap().as_str(),
        "https://nrz-relay-edge-spb-azusa.onreza.app/"
    );
    for node in [
        "localhost",
        "edge-",
        "edge-.example",
        "edge-a@evil",
        "edge-x:443",
        "edge-x/evil",
        "edge-x%2F",
        "edge-\n",
    ] {
        assert!(relay_origin(node).is_err());
    }
}
