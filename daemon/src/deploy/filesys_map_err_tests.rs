// internal crates
use crate::deploy::filesys::tests::*;

#[test]
fn write_err_denied_write_is_write_access_denied() {
    let tmp = tmp_fixture();
    let cfg_inst = models::ConfigInstance {
        id: "cfg_1".to_string(),
        filepath: tmp.file("config.json").to_string(),
        ..Default::default()
    };
    let err = FileSysErr::AtomicWriteFileErr(filesys::errors::AtomicWriteFileErr {
        file: filesys::File::new(&cfg_inst.filepath),
        source: Box::new(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "permission denied",
        )),
        trace: trace!(),
    });

    let actual = map_write_err(&cfg_inst, err);
    assert!(
        matches!(actual, DeployErr::WriteAccessDenied(_)),
        "expected WriteAccessDenied, got {actual:?}"
    );
}

#[test]
fn write_err_read_only_fs_is_write_access_denied() {
    let tmp = tmp_fixture();
    let cfg_inst = models::ConfigInstance {
        id: "cfg_2".to_string(),
        filepath: tmp.file("config.json").to_string(),
        ..Default::default()
    };
    let err = FileSysErr::AtomicWriteFileErr(filesys::errors::AtomicWriteFileErr {
        file: filesys::File::new(&cfg_inst.filepath),
        source: Box::new(io::Error::new(
            io::ErrorKind::ReadOnlyFilesystem,
            "read-only filesystem",
        )),
        trace: trace!(),
    });

    let actual = map_write_err(&cfg_inst, err);
    assert!(
        matches!(actual, DeployErr::WriteAccessDenied(_)),
        "expected WriteAccessDenied, got {actual:?}"
    );
}

#[test]
fn write_err_keeps_atomic_err_for_other_kinds() {
    let tmp = tmp_fixture();
    let cfg_inst = models::ConfigInstance {
        id: "cfg_3".to_string(),
        filepath: tmp.file("config.json").to_string(),
        ..Default::default()
    };
    let err = FileSysErr::AtomicWriteFileErr(filesys::errors::AtomicWriteFileErr {
        file: filesys::File::new(&cfg_inst.filepath),
        source: Box::new(io::Error::new(io::ErrorKind::NotFound, "missing parent")),
        trace: trace!(),
    });

    let actual = map_write_err(&cfg_inst, err);
    match actual {
        DeployErr::FileSysErr(FileSysErr::AtomicWriteFileErr(err)) => {
            assert_eq!(err.source.kind(), io::ErrorKind::NotFound);
        }
        other => panic!("expected FileSysErr(AtomicWriteFileErr), got {other:?}"),
    }
}

#[test]
fn write_err_keeps_non_atomic_errors_unchanged() {
    let tmp = tmp_fixture();
    let cfg_inst = models::ConfigInstance {
        id: "cfg_4".to_string(),
        filepath: tmp.file("config.json").to_string(),
        ..Default::default()
    };
    let err = FileSysErr::CreateTmpDirErr(filesys::errors::CreateTmpDirErr {
        source: Box::new(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "mkdir denied",
        )),
        trace: trace!(),
    });

    let actual = map_write_err(&cfg_inst, err);
    assert!(
        matches!(
            actual,
            DeployErr::FileSysErr(FileSysErr::CreateTmpDirErr(_))
        ),
        "expected FileSysErr(CreateTmpDirErr), got {actual:?}"
    );
}

#[test]
fn snapshot_err_denied_copy_is_backup_access_denied() {
    let tmp = tmp_fixture();
    let cfg_inst = models::ConfigInstance {
        id: "cfg_5".to_string(),
        filepath: tmp.file("config.json").to_string(),
        ..Default::default()
    };
    let dest = filesys::File::new(&cfg_inst.filepath);
    let backup = tmp.file("miru.backup.config.json");
    let err = FileSysErr::CopyFileErr(filesys::errors::CopyFileErr {
        source: Box::new(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "permission denied",
        )),
        src_file: dest.clone(),
        dest_file: backup.clone(),
        trace: trace!(),
    });

    let actual = map_snapshot_err(&cfg_inst, &dest, &backup, err);
    match actual {
        DeployErr::BackupAccessDenied(err) => {
            // lint:allow(field-by-field-assert) — source is io::Error (no PartialEq), so a struct compare is impossible.
            assert_eq!(err.cfg_inst_id, cfg_inst.id);
            assert_eq!(err.filepath, cfg_inst.filepath);
            assert_eq!(err.backup_filepath, backup.path().display().to_string());
            assert_eq!(err.source.kind(), io::ErrorKind::PermissionDenied);
        }
        other => panic!("expected BackupAccessDenied, got {other:?}"),
    }
}

#[test]
fn snapshot_err_read_only_fs_is_backup_access_denied() {
    let tmp = tmp_fixture();
    let cfg_inst = models::ConfigInstance {
        id: "cfg_7".to_string(),
        filepath: tmp.file("config.json").to_string(),
        ..Default::default()
    };
    let dest = filesys::File::new(&cfg_inst.filepath);
    let backup = tmp.file("miru.backup.config.json");
    let err = FileSysErr::CopyFileErr(filesys::errors::CopyFileErr {
        source: Box::new(io::Error::new(
            io::ErrorKind::ReadOnlyFilesystem,
            "read-only filesystem",
        )),
        src_file: dest.clone(),
        dest_file: backup.clone(),
        trace: trace!(),
    });

    let actual = map_snapshot_err(&cfg_inst, &dest, &backup, err);
    assert!(
        matches!(actual, DeployErr::BackupAccessDenied(_)),
        "expected BackupAccessDenied, got {actual:?}"
    );
}

#[test]
fn snapshot_err_keeps_copy_err_for_other_kinds() {
    let tmp = tmp_fixture();
    let cfg_inst = models::ConfigInstance {
        id: "cfg_6".to_string(),
        filepath: tmp.file("config.json").to_string(),
        ..Default::default()
    };
    let dest = filesys::File::new(&cfg_inst.filepath);
    let backup = tmp.file("miru.backup.config.json");
    let err = FileSysErr::CopyFileErr(filesys::errors::CopyFileErr {
        source: Box::new(io::Error::new(io::ErrorKind::NotFound, "missing source")),
        src_file: dest.clone(),
        dest_file: backup.clone(),
        trace: trace!(),
    });

    let actual = map_snapshot_err(&cfg_inst, &dest, &backup, err);
    assert!(
        matches!(actual, DeployErr::FileSysErr(FileSysErr::CopyFileErr(_))),
        "expected FileSysErr(CopyFileErr), got {actual:?}"
    );
}

#[test]
fn snapshot_err_keeps_non_copy_errors_unchanged() {
    let tmp = tmp_fixture();
    let cfg_inst = models::ConfigInstance {
        id: "cfg_8".to_string(),
        filepath: tmp.file("config.json").to_string(),
        ..Default::default()
    };
    let dest = filesys::File::new(&cfg_inst.filepath);
    let backup = tmp.file("miru.backup.config.json");
    let err = FileSysErr::CreateTmpDirErr(filesys::errors::CreateTmpDirErr {
        source: Box::new(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "mkdir denied",
        )),
        trace: trace!(),
    });

    let actual = map_snapshot_err(&cfg_inst, &dest, &backup, err);
    assert!(
        matches!(
            actual,
            DeployErr::FileSysErr(FileSysErr::CreateTmpDirErr(_))
        ),
        "expected FileSysErr(CreateTmpDirErr), got {actual:?}"
    );
}
