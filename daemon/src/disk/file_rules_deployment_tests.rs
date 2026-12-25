// internal crates
use crate::disk::file_rules::tests::*;

// Deployed deployment -> release ids [r1,r2] with both bodies present resolves
// to both rules.
#[tokio::test]
async fn resolves_active_set() {
    let stores = Stores::new().await;
    let rule1 = rule_with("r1", "/none/*.mcap", 0);
    let rule2 = rule_with("r2", "/none/*.mcap", 0);
    stores.seed_deployed("dpl", "rel", &[rule1, rule2]).await;

    let deployed = stores.find_deployed().await.unwrap().expect("deployed");
    let rules = stores.file_rules_for_deployment(&deployed).await.unwrap();
    assert_eq!(
        ids(&rules),
        BTreeSet::from(["r1".to_string(), "r2".to_string()])
    );
}

// A rule body present in the store but NOT referenced by the deployed release is
// not resolved.
#[tokio::test]
async fn stale_rule_not_acted_on() {
    let stores = Stores::new().await;
    let rule1 = rule_with("r1", "/none/*.mcap", 0);
    stores
        .seed_deployed("dpl", "rel", std::slice::from_ref(&rule1))
        .await;
    stores
        .file_rules
        .write_if_absent(
            "r2".to_string(),
            rule_with("r2", "/none/*.mcap", 0),
            |_, _| false,
        )
        .await
        .unwrap();

    let deployed = stores.find_deployed().await.unwrap().expect("deployed");
    let rules = stores.file_rules_for_deployment(&deployed).await.unwrap();
    assert_eq!(ids(&rules), BTreeSet::from(["r1".to_string()]));
}

// The release references [r1,r2] but only r1's body is in the store: the missing
// rule body propagates as an error (NOT silently skipped — the API is a Result).
#[tokio::test]
async fn missing_rule_body_errors() {
    let stores = Stores::new().await;
    let rule1 = rule_with("r1", "/none/*.mcap", 0);
    let rule2 = rule_with("r2", "/none/*.mcap", 0);
    stores
        .seed_deployment("dpl", DplActivity::Deployed, "rel")
        .await;
    let rule_ids = [rule1.id.clone(), rule2.id.clone()];
    stores.seed_release("rel", &rule_ids).await;
    stores.put_rule(rule1).await;

    let deployed = stores.find_deployed().await.unwrap().expect("deployed");
    let err = stores
        .file_rules_for_deployment(&deployed)
        .await
        .unwrap_err();
    assert!(matches!(err, crate::disk::DiskErr::CacheErr(_)));
}

// A Deployed deployment whose release_id is not cached errors.
#[tokio::test]
async fn missing_release_errors() {
    let stores = Stores::new().await;
    stores
        .deployments
        .write_if_absent(
            "dpl".to_string(),
            Deployment {
                id: "dpl".to_string(),
                activity_status: DplActivity::Deployed,
                release_id: "absent".to_string(),
                ..Default::default()
            },
            |_, _| false,
        )
        .await
        .unwrap();

    let deployed = stores.find_deployed().await.unwrap().expect("deployed");
    let err = stores
        .file_rules_for_deployment(&deployed)
        .await
        .unwrap_err();
    assert!(matches!(err, crate::disk::DiskErr::CacheErr(_)));
}

// A shut-down releases store makes file_rules_for_deployment error (replacing the old
// "treated as empty" assertion which no longer holds).
#[tokio::test]
async fn release_store_shutdown_errors() {
    let stores = Stores::new().await;
    let rule1 = rule_with("r1", "/none/*.mcap", 0);
    stores
        .seed_deployed("dpl", "rel", std::slice::from_ref(&rule1))
        .await;
    let deployed = stores.find_deployed().await.unwrap().expect("deployed");
    stores.releases.shutdown().await.unwrap();

    let err = stores
        .file_rules_for_deployment(&deployed)
        .await
        .unwrap_err();
    assert!(matches!(err, crate::disk::DiskErr::CacheErr(_)));
}

// A shut-down file_rules store makes file_rules_for_deployment error.
#[tokio::test]
async fn rule_store_shutdown_errors() {
    let stores = Stores::new().await;
    let rule1 = rule_with("r1", "/none/*.mcap", 0);
    stores
        .seed_deployed("dpl", "rel", std::slice::from_ref(&rule1))
        .await;
    let deployed = stores.find_deployed().await.unwrap().expect("deployed");
    stores.file_rules.shutdown().await.unwrap();

    let err = stores
        .file_rules_for_deployment(&deployed)
        .await
        .unwrap_err();
    assert!(matches!(err, crate::disk::DiskErr::CacheErr(_)));
}
