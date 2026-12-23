// standard crates
use std::io;
use std::path::PathBuf;

// internal crates
use crate::deploy::filesys::*;
use crate::filesys;
use crate::test_utils::filesys::{
    access::make_read_only, dirs as test_dirs, files as test_files,
};

#[path = "filesys_map_err_tests.rs"]
mod map_err;

// ============================= validate_filepath ============================= //
#[test]
fn validate_filepath_accepts_clean_absolute_path() {
    let tmp = tmp_fixture();
    let file = tmp.file("myapp/config.json");
    assert!(validate_filepath(&file).is_ok());
}

#[test]
fn validate_filepath_rejects_relative_path() {
    let file = filesys::File::new(PathBuf::from("v1/motion-control.json"));
    assert!(matches!(
        validate_filepath(&file),
        Err(DeployErr::PathNotAllowed(_))
    ));
}

#[test]
fn validate_filepath_rejects_parent_traversal() {
    let tmp = tmp_fixture();
    let file = filesys::File::new(tmp.path().join("myapp").join("..").join("passwd"));
    assert!(matches!(
        validate_filepath(&file),
        Err(DeployErr::PathNotAllowed(_))
    ));
}

// ============================= rollback ============================= //
#[tokio::test]
async fn rollback_continues_past_failed_restore() {
    let tmp = test_dirs::temp("rollback_continues_past_failed_restore").unwrap();

    let existed_parent = tmp.subdir("existed_parent");
    let dne_parent = tmp.subdir("dne_parent");
    filesys::dirs::create(&existed_parent).await.unwrap();
    filesys::dirs::create(&dne_parent).await.unwrap();

    test_files::seed(&existed_parent.file("backup.json"), "backup content").await;
    test_files::seed(&dne_parent.file("dst.json"), "leftover").await;

    let _read_only = make_read_only(&existed_parent);

    let snapshots = vec![
        Snapshot::DidNotExist {
            dst: dne_parent.file("dst.json"),
        },
        Snapshot::Existed {
            dst: existed_parent.file("dst.json"),
            backup: existed_parent.file("backup.json"),
        },
    ];

    rollback(&snapshots).await;

    assert!(
        existed_parent.file("backup.json").exists(),
        "Existed backup file should remain when rename-back into a read-only parent fails"
    );
    assert!(
        !dne_parent.file("dst.json").exists(),
        "DidNotExist dst.json should have been removed by the second rollback step, proving rollback continued past the first failure"
    );
    assert!(
        !existed_parent.file("dst.json").exists(),
        "Existed dst was never populated; rename-back failed so it should still be absent"
    );
}

#[tokio::test]
async fn remove_backups_continues_when_delete_fails() {
    let tmp = test_dirs::temp("remove_backups_continues_when_delete_fails").unwrap();

    let writable_dir = tmp.subdir("writable");
    filesys::dirs::create(&writable_dir).await.unwrap();
    test_files::seed(&writable_dir.file("dst.json"), "content").await;
    test_files::seed(&writable_dir.file("miru.backup.dst.json"), "backup").await;

    let locked_dir = tmp.subdir("locked");
    filesys::dirs::create(&locked_dir).await.unwrap();
    test_files::seed(&locked_dir.file("dst.json"), "content").await;
    test_files::seed(&locked_dir.file("miru.backup.dst.json"), "backup").await;
    let _read_only = make_read_only(&locked_dir);

    let snapshots = vec![
        Snapshot::Existed {
            dst: locked_dir.file("dst.json"),
            backup: locked_dir.file("miru.backup.dst.json"),
        },
        Snapshot::Existed {
            dst: writable_dir.file("dst.json"),
            backup: writable_dir.file("miru.backup.dst.json"),
        },
    ];

    remove_backups(&snapshots).await;

    assert!(
        !writable_dir.file("miru.backup.dst.json").exists(),
        "writable backup should be deleted after the locked one before it fails"
    );

    assert!(
        locked_dir.file("miru.backup.dst.json").exists(),
        "locked backup should still exist since delete was blocked by permissions"
    );
}

// ============================= TEST HELPERS ============================= //
fn tmp_fixture() -> test_dirs::TempDir {
    test_dirs::temp("deploy-filesys").unwrap()
}
