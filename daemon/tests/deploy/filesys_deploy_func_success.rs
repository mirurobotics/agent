// internal crates
use super::*;

#[tokio::test]
async fn creates_new_file() {
    let fixture = Fixture::new().await;
    let filepath = fixture.fixture_path("test/filepath.json").await;
    let cfg_inst = ConfigInstance {
        filepath: filepath.clone(),
        ..Default::default()
    };
    let content = "{\"speed\": 4}".to_string();
    fixture.seed_cfg_inst(&cfg_inst, content.clone()).await;

    let deployment = fixture.new_queued(std::slice::from_ref(&cfg_inst));
    fixture.deploy(&deployment).await.unwrap();

    let actual = files::read_string(&filesys::File::new(&filepath))
        .await
        .unwrap();
    assert_eq!(actual, content);
}

#[tokio::test]
async fn overwrites_existing_file() {
    let fixture = Fixture::new().await;
    let filepath = fixture.fixture_path("test/filepath").await;
    let cfg_inst = ConfigInstance {
        filepath: filepath.clone(),
        ..Default::default()
    };
    let new_content = "{\"speed\": 4}".to_string();
    fixture.seed_cfg_inst(&cfg_inst, new_content.clone()).await;

    let file = filesys::File::new(&filepath);
    files::write_json(&file, &json!({"old": true}), WriteOptions::OVERWRITE_ATOMIC)
        .await
        .unwrap();

    let deployment = fixture.new_queued(std::slice::from_ref(&cfg_inst));
    fixture.deploy(&deployment).await.unwrap();

    let actual = files::read_string(&filesys::File::new(&filepath))
        .await
        .unwrap();
    assert_eq!(actual, new_content);
}

#[tokio::test]
async fn multiple_config_instances() {
    let fixture = Fixture::new().await;
    let mut cfg_insts = Vec::new();
    let mut contents = Vec::new();
    for i in 0..3 {
        let filepath = fixture.fixture_path(&format!("test/filepath{i}")).await;
        let cfg_inst = ConfigInstance {
            filepath,
            ..Default::default()
        };
        let content = format!("{{\"index\": {i}}}");
        fixture.seed_cfg_inst(&cfg_inst, content.clone()).await;
        cfg_insts.push(cfg_inst);
        contents.push(content);
    }

    let deployment = fixture.new_queued(&cfg_insts);
    fixture.deploy(&deployment).await.unwrap();

    for (i, cfg_inst) in cfg_insts.iter().enumerate() {
        let actual = files::read_string(&filesys::File::new(&cfg_inst.filepath))
            .await
            .unwrap();
        assert_eq!(actual, contents[i]);
    }
}

#[tokio::test]
async fn backup_files_not_leaked() {
    let fixture = Fixture::new().await;

    let a_path = fixture.temp_dir.path().join("a.json").display().to_string();
    let b_path = fixture.temp_dir.path().join("b.json").display().to_string();
    let a_cfg = ConfigInstance {
        filepath: a_path.clone(),
        ..Default::default()
    };
    let b_cfg = ConfigInstance {
        filepath: b_path.clone(),
        ..Default::default()
    };
    fixture.seed_cfg_inst(&a_cfg, "new_a".to_string()).await;
    fixture.seed_cfg_inst(&b_cfg, "new_b".to_string()).await;

    let deployment = fixture.new_queued(&[a_cfg, b_cfg]);
    fixture.deploy(&deployment).await.unwrap();

    let a_actual = files::read_string(&filesys::File::new(&a_path))
        .await
        .unwrap();
    assert_eq!(a_actual, "new_a");
    let b_actual = files::read_string(&filesys::File::new(&b_path))
        .await
        .unwrap();
    assert_eq!(b_actual, "new_b");

    assert_no_backup_files(fixture.temp_dir.dir()).await;
}

#[tokio::test]
async fn deploy_is_idempotent() {
    let fixture = Fixture::new().await;
    let filepath = fixture.fixture_path("test/filepath").await;
    let cfg_inst = ConfigInstance {
        filepath: filepath.clone(),
        ..Default::default()
    };
    let content = "{\"speed\": 4}".to_string();
    fixture.seed_cfg_inst(&cfg_inst, content.clone()).await;

    let deployment = fixture.new_queued(std::slice::from_ref(&cfg_inst));

    fixture.deploy(&deployment).await.unwrap();
    fixture.deploy(&deployment).await.unwrap();

    let actual = files::read_string(&filesys::File::new(&filepath))
        .await
        .unwrap();
    assert_eq!(actual, content);
}

#[tokio::test]
async fn nested_filepath() {
    let fixture = Fixture::new().await;
    let filepath = fixture.fixture_path("deeply/nested/path/config.json").await;
    let cfg_inst = ConfigInstance {
        filepath: filepath.clone(),
        ..Default::default()
    };
    let content = "{\"nested\": true}".to_string();
    fixture.seed_cfg_inst(&cfg_inst, content.clone()).await;

    let deployment = fixture.new_queued(std::slice::from_ref(&cfg_inst));
    fixture.deploy(&deployment).await.unwrap();

    let actual = files::read_string(&filesys::File::new(&filepath))
        .await
        .unwrap();
    assert_eq!(actual, content);
}

#[tokio::test]
async fn write_files_creates_parent_directories() {
    let fixture = Fixture::new().await;
    let filepath = fixture.fixture_path("a/b/c/config.json").await;
    let cfg_inst = ConfigInstance {
        filepath: filepath.clone(),
        ..Default::default()
    };
    let content = "{\"nested\": true}".to_string();
    fixture.seed_cfg_inst(&cfg_inst, content.clone()).await;

    assert!(!fixture.temp_dir.path().join("a").exists());

    let deployment = fixture.new_queued(std::slice::from_ref(&cfg_inst));
    fixture.deploy(&deployment).await.unwrap();

    let actual = files::read_string(&filesys::File::new(&filepath))
        .await
        .unwrap();
    assert_eq!(actual, content);
}

#[tokio::test]
async fn stale_backup_overwritten() {
    let fixture = Fixture::new().await;

    let a_path = fixture.temp_dir.path().join("a.json").display().to_string();
    test_files::seed(&filesys::File::new(&a_path), "old_a").await;

    let stale_backup = fixture.temp_dir.path().join("miru.backup.a.json");
    test_files::seed(&filesys::File::new(&stale_backup), "stale_backup").await;
    assert!(stale_backup.exists());

    let a_cfg = ConfigInstance {
        filepath: a_path.clone(),
        ..Default::default()
    };
    fixture.seed_cfg_inst(&a_cfg, "new_a".to_string()).await;

    let deployment = fixture.new_queued(std::slice::from_ref(&a_cfg));
    fixture.deploy(&deployment).await.unwrap();

    let actual = files::read_string(&filesys::File::new(&a_path))
        .await
        .unwrap();
    assert_eq!(actual, "new_a");

    let leftover = detect_backup_files(fixture.temp_dir.dir()).await;
    assert!(
        leftover.is_empty(),
        "expected stale backup to be cleaned up, found {leftover:?}"
    );
}
