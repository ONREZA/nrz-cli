use super::*;

#[test]
fn the_matching_vote_must_be_current_strictly_before_both_deadlines() {
    let now = Utc::now();
    let later = now + chrono::Duration::minutes(1);
    let id = Uuid::now_v7();
    let mut vote = Vote {
        id,
        digest: "a".repeat(64),
        status: "pending".to_owned(),
        expires_at: later,
    };
    let digest = vote.digest.clone();
    let mut until = later + chrono::Duration::minutes(1);
    assert!(!vote.approved(id, &digest, now, &mut until).unwrap());
    assert_eq!(until, later);
    assert!(vote.approved(id, &digest, later, &mut until).is_err());
    vote.status = "approved".to_owned();
    assert!(vote.approved(id, &digest, now, &mut until).unwrap());
    for (request, mut build) in [(now, later), (later, now), (now, now)] {
        vote.expires_at = request;
        assert!(vote.approved(id, &digest, now, &mut build).is_err());
        assert_eq!(build, now);
    }
    vote.expires_at = later;
    assert!(
        vote.approved(Uuid::now_v7(), &digest, now, &mut until)
            .is_err()
    );
    assert!(vote.approved(id, &"b".repeat(64), now, &mut until).is_err());
    for status in ["executed", "cancelled", "stale", "expired"] {
        vote.status = status.to_owned();
        assert!(vote.approved(id, &digest, now, &mut until).is_err());
    }
}

#[test]
fn polling_uses_manual_approval_once_and_keeps_waiting_until_the_build_deadline() {
    let deadline = Utc::now() + chrono::Duration::minutes(10);
    let command = reqwest::header::HeaderValue::from_static("GET /v1/status");
    let id = Uuid::now_v7();
    let client = ApiClient::with_request("test", Some(id), Some(&command))
        .unwrap()
        .wait_for_approvals("test", true, output::Phase::Deploy)
        .with_build_deadline(Some(deadline));
    let mut poll = client.polling().unwrap();
    let (first, original) = poll().creation_attempt(false).unwrap();
    assert_eq!(first.approval_command(), Some("GET /v1/status"));
    assert_eq!(
        original.id("test"),
        client.creation_attempt(false).unwrap().1.id("test")
    );
    for _ in 0..2 {
        let (next, fresh) = poll().creation_attempt(false).unwrap();
        assert!(next.approval_command().is_none());
        assert_ne!(fresh.id("test"), original.id("test"));
        let wait = next.wait.as_ref().unwrap();
        assert_eq!(wait.build_deadline, Some(deadline));
        assert_eq!(wait.token.as_ref(), "test");
        assert!(wait.json);
    }
}
