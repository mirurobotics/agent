// internal crates
use super::*;

#[tokio::test]
async fn fetches_content_individually() {
    let fixture = Fixture::new("sync_content_individual").await;
    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]);
    let backend_dep = make_deployment("dpl_1", cfg_inst_args);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
    fixture.http_client.set_get_cfg_inst_content(|id| match id {
        "cfg_inst_1" => Ok(r#"{"alpha": true}"#.to_string()),
        "cfg_inst_2" => Ok("beta: yes".to_string()),
        other => panic!("unexpected config instance id: {other}"),
    });

    fixture.sync().await.unwrap();

    let content_1 = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_1").await;
    assert_eq!(content_1, r#"{"alpha": true}"#);

    let content_2 = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_2").await;
    assert_eq!(content_2, "beta: yes");

    assert_eq!(
        fixture
            .http_client
            .call_count(Call::GetConfigInstanceContent),
        2
    );
}

#[tokio::test]
async fn content_already_cached_skips_fetch() {
    let fixture = Fixture::new("sync_content_cached").await;
    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
    let backend_dep = make_deployment("dpl_1", cfg_inst_args);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    fixture
        .cfg_inst_content_stor
        .write(
            "cfg_inst_1".to_string(),
            "old content".to_string(),
            |_, _| false,
            Overwrite::Allow,
        )
        .await
        .unwrap();
    fixture.sync().await.unwrap();

    assert_eq!(
        fixture
            .http_client
            .call_count(Call::GetConfigInstanceContent),
        0,
        "should skip HTTP fetch when content is already cached"
    );

    let content = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_1").await;
    assert_eq!(content, "old content");
}

#[tokio::test]
async fn shared_config_instance_across_deployments() {
    let fixture = Fixture::new("sync_shared_cfg_inst").await;

    let cfg_inst_args = cfg_inst_args(&fixture, &["shared_cfg_inst"]);
    let dpl_1 = make_deployment("dpl_1", cfg_inst_args.clone());
    let dpl_2 = make_archived_dpl("dpl_2", cfg_inst_args);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![dpl_1.clone(), dpl_2.clone()]));
    fixture
        .http_client
        .set_get_cfg_inst_content(|_id| Ok("shared content".to_string()));
    fixture.sync().await.unwrap();

    assert_eq!(
        fixture
            .http_client
            .call_count(Call::GetConfigInstanceContent),
        1,
        "shared config instance content should be fetched only once"
    );

    let content = read_content(&fixture.cfg_inst_content_stor, "shared_cfg_inst").await;
    assert_eq!(content, "shared content");
}
