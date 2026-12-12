use super::{assert_err_tag, assert_ok, build_test_state, dispatch, json};

#[tokio::test]
async fn server_ops_preview_device_peers_secrets_and_guest_share_work() {
    let (_tmp, state) = build_test_state();

    let scanned = assert_ok(
        dispatch(&state, "agentSessions.scan", json!({})).await,
        "agentSessions.scan",
    );
    assert!(scanned["candidates"].is_array());

    let _ = assert_ok(
        dispatch(&state, "server.getStorageCleanupReport", json!({})).await,
        "getStorageCleanupReport",
    );
    let db_storage = assert_ok(
        dispatch(&state, "server.getDatabaseStorage", json!({})).await,
        "getDatabaseStorage",
    );
    assert!(db_storage["databaseBytes"].is_number());
    let _ = assert_ok(
        dispatch(&state, "server.reclaimDatabaseSpace", json!({})).await,
        "reclaimDatabaseSpace",
    );
    let _ = assert_ok(
        dispatch(&state, "server.getUsageSummary", json!({})).await,
        "getUsageSummary",
    );
    let _ = assert_ok(
        dispatch(&state, "cloud.getRelayClientStatus", json!({})).await,
        "getRelayClientStatus",
    );
    let preview = assert_ok(
        dispatch(&state, "preview.list", json!({})).await,
        "preview.list",
    );
    assert!(preview["sessions"].is_array());
    let device = assert_ok(
        dispatch(&state, "device.list", json!({})).await,
        "device.list",
    );
    assert!(device["hosts"].is_array());
    let _ = assert_ok(
        dispatch(&state, "peerLinks.list", json!({})).await,
        "peerLinks.list",
    );
    let _ = assert_ok(
        dispatch(
            &state,
            "secrets.answerRequest",
            json!({
                "threadId": "thread-1",
                "turnItemId": "item-1",
                "answer": { "type": "save", "secret": "s3cr3t" }
            }),
        )
        .await,
        "secrets.answerRequest",
    );
    let _ = assert_err_tag(
        dispatch(
            &state,
            "guestShare.create",
            json!({ "threadId": "nonexistent-thread" }),
        )
        .await,
        "GuestShareCreateError",
        "guestShare missing thread",
    );
}
