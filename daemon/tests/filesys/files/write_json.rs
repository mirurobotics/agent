// internal crates
use super::*;

#[tokio::test]
async fn doesnt_exist() {
    for write_json in [write_json_atomic, write_json_non_atomic] {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        let data = json!({
            "name": "test",
            "value": 42
        });
        write_json(&file, &data, Overwrite::Deny).await.unwrap();
        let read_data: serde_json::Value = files::read_json(&file).await.unwrap();
        assert_eq!(read_data, data);
    }
}

#[tokio::test]
async fn parent_doesnt_exist() {
    for write_json in [write_json_atomic, write_json_non_atomic] {
        let dir = test_dirs::temp("testing").unwrap();
        let subdir = dir.subdir(PathBuf::from("nested").join("subdir"));
        let file = subdir.file("test-file");
        let data = json!({
        "name": "test",
        "value": 42
        });
        write_json(&file, &data, Overwrite::Deny).await.unwrap();
        let read_data: serde_json::Value = files::read_json(&file).await.unwrap();
        assert_eq!(read_data, data);
    }
}

#[tokio::test]
async fn exists_overwrite_false() {
    for write_json in [write_json_atomic, write_json_non_atomic] {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        let data = json!({
        "name": "test",
        "value": 42
        });
        write_json(&file, &data, Overwrite::Deny).await.unwrap();
        let read_data: serde_json::Value = files::read_json(&file).await.unwrap();
        assert_eq!(read_data, data);

        let new_data = json!({
            "name": "updated",
            "value": 100
        });
        assert!(matches!(
            write_json(&file, &new_data, Overwrite::Deny)
                .await
                .unwrap_err(),
            FileSysErr::InvalidFileOverwriteErr { .. }
        ));
    }
}

#[tokio::test]
async fn exists_overwrite_true() {
    for write_json in [write_json_atomic, write_json_non_atomic] {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        let data = json!({
        "name": "test",
        "value": 42
        });
        write_json(&file, &data, Overwrite::Deny).await.unwrap();
        let read_data: serde_json::Value = files::read_json(&file).await.unwrap();
        assert_eq!(read_data, data);

        let new_data = json!({
            "name": "updated",
            "value": 100
        });
        write_json(&file, &new_data, Overwrite::Allow)
            .await
            .unwrap();
        let read_data: serde_json::Value = files::read_json(&file).await.unwrap();
        assert_eq!(read_data, new_data);
    }
}

fn write_json_atomic(
    file: &filesys::File,
    data: &serde_json::Value,
    overwrite: Overwrite,
) -> std::pin::Pin<Box<dyn Future<Output = Result<(), FileSysErr>> + Send>> {
    let file = file.clone();
    let data = data.clone();
    Box::pin(async move {
        files::write_json(
            &file,
            &data,
            WriteOptions {
                overwrite,
                atomic: Atomic::Yes,
                mode: None,
            },
        )
        .await
    })
}

fn write_json_non_atomic(
    file: &filesys::File,
    data: &serde_json::Value,
    overwrite: Overwrite,
) -> std::pin::Pin<Box<dyn Future<Output = Result<(), FileSysErr>> + Send>> {
    let file = file.clone();
    let data = data.clone();
    Box::pin(async move {
        files::write_json(
            &file,
            &data,
            WriteOptions {
                overwrite,
                atomic: Atomic::No,
                mode: None,
            },
        )
        .await
    })
}
