// internal crates
use super::*;

#[tokio::test]
async fn cache_miss_backend_release_links_file_rule_ids() {
    let stores = setup("fb_rls_file_rules").await;
    let backend_rls = backend_client::Release {
        id: "rls_1".to_string(),
        version: "1.0.0".to_string(),
        file_rules: Some(vec![
            backend_client::BaseFileRule {
                id: "file_rule_1".to_string(),
                ..Default::default()
            },
            backend_client::BaseFileRule {
                id: "file_rule_2".to_string(),
                ..Default::default()
            },
        ]),
        ..Default::default()
    };
    let stub = StubBackend::new().with_release(Ok(backend_rls));

    let result = rls_svc::get(&stores.rls, &stores.rules, &stub, "rls_1".to_string())
        .await
        .unwrap();
    assert_eq!(
        result.file_rule_ids,
        vec!["file_rule_1".to_string(), "file_rule_2".to_string()]
    );
}

#[tokio::test]
async fn cache_miss_no_file_rules_errors_and_caches_nothing() {
    let stores = setup("fb_rls_missing_file_rules").await;
    let backend_rls = backend_client::Release {
        id: "rls_1".to_string(),
        version: "1.0.0".to_string(),
        file_rules: None,
        ..Default::default()
    };
    let stub = StubBackend::new().with_release(Ok(backend_rls));

    let result = rls_svc::get(&stores.rls, &stores.rules, &stub, "rls_1".to_string()).await;
    assert!(matches!(
        result,
        Err(ServiceErr::FileRulesNotExpanded(
            FileRulesNotExpandedErr { .. }
        ))
    ));
    assert_eq!(stub.release_calls(), 1);

    let backend_rls = backend_client::Release {
        id: "rls_1".to_string(),
        version: "1.0.0".to_string(),
        file_rules: Some(vec![]),
        ..Default::default()
    };
    let stub2 = StubBackend::new().with_release(Ok(backend_rls));
    let result2 = rls_svc::get(&stores.rls, &stores.rules, &stub2, "rls_1".to_string())
        .await
        .unwrap();
    assert_eq!(result2.id, "rls_1");
    assert_eq!(stub2.release_calls(), 1);
}

#[tokio::test]
async fn cache_miss_caches_file_rule_bodies() {
    let stores = setup("fb_rls_caches_rule_bodies").await;
    let upload_rule = backend_upload_rule("file_rule_1");
    let retention_rule = backend_retention_rule("file_rule_2");
    let backend_rls = backend_release(vec![upload_rule.clone(), retention_rule.clone()]);
    let stub = StubBackend::new().with_release(Ok(backend_rls));

    rls_svc::get(&stores.rls, &stores.rules, &stub, "rls_1".to_string())
        .await
        .unwrap();

    let cached_1 = stores.rules.read("file_rule_1".to_string()).await.unwrap();
    assert_eq!(cached_1, FileRule::from(upload_rule));
    let cached_2 = stores.rules.read("file_rule_2".to_string()).await.unwrap();
    assert_eq!(cached_2, FileRule::from(retention_rule));

    let result = rls_svc::get(
        &stores.rls,
        &stores.rules,
        &PanicBackend,
        "rls_1".to_string(),
    )
    .await
    .unwrap();
    assert_eq!(
        result.file_rule_ids,
        vec!["file_rule_1".to_string(), "file_rule_2".to_string()]
    );
}

#[tokio::test]
async fn cache_miss_keeps_existing_file_rule_body() {
    let stores = setup("fb_rls_keeps_rule_body").await;
    let seeded = FileRule {
        id: "file_rule_1".to_string(),
        name: "seeded".to_string(),
        ..Default::default()
    };
    stores
        .rules
        .write_if_absent("file_rule_1".to_string(), seeded.clone(), |_, _| false)
        .await
        .unwrap();
    let backend_rls = backend_release(vec![backend_upload_rule("file_rule_1")]);
    let stub = StubBackend::new().with_release(Ok(backend_rls));

    rls_svc::get(&stores.rls, &stores.rules, &stub, "rls_1".to_string())
        .await
        .unwrap();

    let cached = stores.rules.read("file_rule_1".to_string()).await.unwrap();
    assert_eq!(cached, seeded);
}

#[tokio::test]
async fn cache_miss_rule_cache_failure_still_caches_release() {
    let stores = setup("fb_rls_rule_cache_failure").await;
    stores.rules.shutdown().await.unwrap();
    let backend_rls = backend_release(vec![backend_upload_rule("file_rule_1")]);
    let stub = StubBackend::new().with_release(Ok(backend_rls));

    let result = rls_svc::get(&stores.rls, &stores.rules, &stub, "rls_1".to_string())
        .await
        .unwrap();
    assert_eq!(result.file_rule_ids, vec!["file_rule_1".to_string()]);

    let cached = stores.rls.read("rls_1".to_string()).await.unwrap();
    assert_eq!(cached.file_rule_ids, vec!["file_rule_1".to_string()]);
}

fn backend_retention_rule(id: &str) -> backend_client::BaseFileRule {
    backend_client::BaseFileRule {
        id: id.to_string(),
        name: "tmp".to_string(),
        retention: Some(Box::new(backend_client::FileRuleRetention {
            require_upload: None,
            ttl_secs: 60,
        })),
        created_at: "2025-06-15T12:00:00Z".to_string(),
        updated_at: "2025-06-15T12:00:00Z".to_string(),
        ..Default::default()
    }
}

fn backend_release(rules: Vec<backend_client::BaseFileRule>) -> backend_client::Release {
    backend_client::Release {
        id: "rls_1".to_string(),
        version: "1.0.0".to_string(),
        file_rules: Some(rules),
        ..Default::default()
    }
}

fn backend_upload_rule(id: &str) -> backend_client::BaseFileRule {
    backend_client::BaseFileRule {
        id: id.to_string(),
        name: "logs".to_string(),
        upload: Some(Box::new(backend_client::FileRuleUpload {
            upload_collection_id: "uc_1".to_string(),
            upload_collection_name: "logs".to_string(),
            bucket_id: "bkt_1".to_string(),
            bucket_name: "fleet-logs".to_string(),
            path: "robots/".to_string(),
            timezone: backend_client::FileRuleUploadTimezone::FILE_RULE_UPLOAD_TIMEZONE_UTC,
            bundle: None,
        })),
        retention: Some(Box::new(backend_client::FileRuleRetention {
            require_upload: Some(true),
            ttl_secs: 3600,
        })),
        created_at: "2025-06-15T12:00:00Z".to_string(),
        updated_at: "2025-06-15T12:00:00Z".to_string(),
        ..Default::default()
    }
}
