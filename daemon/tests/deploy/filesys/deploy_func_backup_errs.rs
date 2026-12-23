// internal crates
use super::*;

#[tokio::test]
async fn directory_destination_fails_the_backup_copy() {
    let fixture = Fixture::new().await;
    let (dest_dir, c_path) = create_subdir(&fixture, "c.json").await;

    let c_cfg = ConfigInstance {
        filepath: c_path.clone(),
        ..Default::default()
    };
    fixture.seed_cfg_inst(&c_cfg, "new".to_string()).await;

    let deployment = fixture.new_queued(std::slice::from_ref(&c_cfg));
    let result = fixture.deploy(&deployment).await;
    assert!(
        is_backup_copy_failure(&result),
        "expected a backup copy failure, got {result:?}"
    );

    assert!(
        dest_dir.path().is_dir(),
        "destination directory must be left in place"
    );
    assert_no_backup_files(fixture.temp_dir.dir()).await;
}

#[tokio::test]
async fn copy_backups_failure_retains_original_files() {
    let fixture = Fixture::new().await;

    let a_path = fixture.temp_dir.path().join("a.json").display().to_string();
    let b_path = fixture.temp_dir.path().join("b.json").display().to_string();
    test_files::seed(&filesys::File::new(&a_path), "old_a").await;
    test_files::seed(&filesys::File::new(&b_path), "old_b").await;

    let (c_dir, c_path) = create_subdir(&fixture, "c.json").await;

    let a_cfg = fixture.seed_new_cfg_inst(&a_path, "new_a").await;
    let b_cfg = fixture.seed_new_cfg_inst(&b_path, "new_b").await;
    let c_cfg = fixture.seed_new_cfg_inst(&c_path, "new_c").await;

    let deployment = fixture.new_queued(&[a_cfg, b_cfg, c_cfg]);
    let result = fixture.deploy(&deployment).await;
    assert!(
        is_backup_copy_failure(&result),
        "expected a backup copy failure, got {result:?}"
    );

    let a_actual = files::read_string(&filesys::File::new(&a_path))
        .await
        .unwrap();
    assert_eq!(a_actual, "old_a");
    let b_actual = files::read_string(&filesys::File::new(&b_path))
        .await
        .unwrap();
    assert_eq!(b_actual, "old_b");
    assert!(
        c_dir.path().is_dir(),
        "directory destination must be left in place"
    );

    assert_no_backup_files(fixture.temp_dir.dir()).await;
}

// Windows reports `PermissionDenied` for this open, so the error differs by platform.
#[cfg(unix)]
fn is_backup_copy_failure(result: &Result<(), DeployErr>) -> bool {
    matches!(result, Err(DeployErr::FileSysErr(_)))
}

#[cfg(windows)]
fn is_backup_copy_failure(result: &Result<(), DeployErr>) -> bool {
    matches!(result, Err(DeployErr::BackupAccessDenied(_)))
}

async fn create_subdir(fixture: &Fixture, name: &str) -> (filesys::Dir, String) {
    let dir = fixture.temp_dir.subdir(name);
    dirs::create(&dir).await.unwrap();
    let path = dir.path().display().to_string();
    (dir, path)
}
