// internal crates
use super::*;

#[tokio::test]
async fn success_empty() {
    let dir = test_dirs::temp("testing").unwrap();
    assert!(dirs::delete_if_empty_recursive(&dir).await.is_ok());
    assert!(!dir.exists());
}

#[tokio::test]
async fn file_at_the_path_is_kept() {
    let dir = test_dirs::temp("testing").unwrap();
    let target = dir.subdir("test");
    test_dirs::block_with_file(&target).await;

    let result = dirs::delete_if_empty_recursive(&target).await;

    assert!(matches!(result, Err(FileSysErr::DeleteDirErr(_))));
    assert!(target.path().is_file());
}

#[tokio::test]
async fn has_files() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test");
    files::write_string(&file, "arglechargle", WriteOptions::default())
        .await
        .unwrap();
    assert!(dirs::delete_if_empty_recursive(&dir).await.is_ok());
    assert!(dir.exists());
}

#[tokio::test]
async fn has_a_non_empty_subdir() {
    let dir = test_dirs::temp("testing").unwrap();
    let subdir = dir.subdir(PathBuf::from("test"));
    dirs::create(&subdir).await.unwrap();
    let file = subdir.file("test");
    files::write_string(&file, "arglechargle", WriteOptions::default())
        .await
        .unwrap();
    assert!(dirs::delete_if_empty_recursive(&dir).await.is_ok());
    assert!(dir.exists());
}

#[tokio::test]
async fn has_empty_subdir() {
    let dir = test_dirs::temp("testing").unwrap();
    let subdir = dir.subdir(PathBuf::from("test"));
    dirs::create(&subdir).await.unwrap();
    assert!(dirs::delete_if_empty_recursive(&dir).await.is_ok());
    assert!(!dir.exists());
}

#[tokio::test]
async fn complex_nested_structure_all_empty() {
    let dir = test_dirs::temp("testing").unwrap();

    let subdir1 = dir.subdir(PathBuf::from("subdir1"));
    dirs::create(&subdir1).await.unwrap();

    let subdir2 = subdir1.subdir(PathBuf::from("subdir2"));
    dirs::create(&subdir2).await.unwrap();

    let subdir3 = subdir2.subdir(PathBuf::from("subdir3"));
    dirs::create(&subdir3).await.unwrap();

    assert!(dirs::delete_if_empty_recursive(&dir).await.is_ok());
    assert!(!dir.exists());
}

#[tokio::test]
async fn complex_nested_structure_mixed_content() {
    let dir = test_dirs::temp("testing").unwrap();

    let subdir1 = dir.subdir(PathBuf::from("subdir1"));
    dirs::create(&subdir1).await.unwrap();

    let subdir2 = subdir1.subdir(PathBuf::from("subdir2"));
    dirs::create(&subdir2).await.unwrap();

    let file = subdir2.file("keep.txt");
    files::write_string(&file, "don't delete me", WriteOptions::default())
        .await
        .unwrap();

    let subdir3 = subdir2.subdir(PathBuf::from("subdir3"));
    dirs::create(&subdir3).await.unwrap();

    assert!(dirs::delete_if_empty_recursive(&dir).await.is_ok());
    assert!(dir.exists());
    assert!(subdir1.exists());
    assert!(subdir2.exists());
    assert!(!subdir3.exists());
}

#[tokio::test]
async fn multiple_empty_subdirs_at_same_level() {
    let dir = test_dirs::temp("testing").unwrap();

    let subdir1 = dir.subdir(PathBuf::from("empty1"));
    dirs::create(&subdir1).await.unwrap();

    let subdir2 = dir.subdir(PathBuf::from("empty2"));
    dirs::create(&subdir2).await.unwrap();

    let subdir3 = dir.subdir(PathBuf::from("empty3"));
    dirs::create(&subdir3).await.unwrap();

    assert!(dirs::delete_if_empty_recursive(&dir).await.is_ok());
    assert!(!dir.exists());
}

#[tokio::test]
async fn mixed_empty_and_non_empty_subdirs() {
    let dir = test_dirs::temp("testing").unwrap();

    let empty_subdir = dir.subdir(PathBuf::from("empty"));
    dirs::create(&empty_subdir).await.unwrap();

    let non_empty_subdir = dir.subdir(PathBuf::from("non_empty"));
    dirs::create(&non_empty_subdir).await.unwrap();
    let file = non_empty_subdir.file("test.txt");
    files::write_string(&file, "content", WriteOptions::default())
        .await
        .unwrap();

    assert!(dirs::delete_if_empty_recursive(&dir).await.is_ok());
    assert!(dir.exists());
    assert!(!empty_subdir.exists());
    assert!(non_empty_subdir.exists());
}

#[tokio::test]
async fn deeply_nested_with_files_at_different_levels() {
    let dir = test_dirs::temp("testing").unwrap();

    let level1 = dir.subdir(PathBuf::from("level1"));
    dirs::create(&level1).await.unwrap();

    let level2 = level1.subdir(PathBuf::from("level2"));
    dirs::create(&level2).await.unwrap();

    let level3 = level2.subdir(PathBuf::from("level3"));
    dirs::create(&level3).await.unwrap();

    let level4 = level3.subdir(PathBuf::from("level4"));
    dirs::create(&level4).await.unwrap();

    let file2 = level2.file("level2_file.txt");
    files::write_string(&file2, "level2 content", WriteOptions::default())
        .await
        .unwrap();

    let file4 = level4.file("level4_file.txt");
    files::write_string(&file4, "level4 content", WriteOptions::default())
        .await
        .unwrap();

    assert!(dirs::delete_if_empty_recursive(&dir).await.is_ok());
    assert!(dir.exists());
    assert!(level1.exists());
    assert!(level2.exists());
    assert!(level3.exists());
    assert!(level4.exists());
}

#[tokio::test]
async fn empty_subdirs_with_hidden_files() {
    let dir = test_dirs::temp("testing").unwrap();

    let subdir = dir.subdir(PathBuf::from("subdir"));
    dirs::create(&subdir).await.unwrap();

    let hidden_file = subdir.file(".hidden");
    files::write_string(&hidden_file, "hidden content", WriteOptions::default())
        .await
        .unwrap();

    assert!(dirs::delete_if_empty_recursive(&dir).await.is_ok());
    assert!(dir.exists());
    assert!(subdir.exists());
}

#[tokio::test]
async fn stress_test_many_nested_directories() {
    let dir = test_dirs::temp("testing").unwrap();

    let mut current_dir = dir.clone();
    for i in 0..10 {
        let subdir = current_dir.subdir(format!("level{i}"));
        dirs::create(&subdir).await.unwrap();
        current_dir = subdir;
    }

    assert!(dirs::delete_if_empty_recursive(&dir).await.is_ok());
    assert!(!dir.exists());
}

#[tokio::test]
async fn partial_cleanup_with_remaining_structure() {
    let dir = test_dirs::temp("testing").unwrap();

    let branch1 = dir.subdir(PathBuf::from("branch1"));
    dirs::create(&branch1).await.unwrap();

    let empty1 = branch1.subdir(PathBuf::from("empty1"));
    dirs::create(&empty1).await.unwrap();

    let empty2 = branch1.subdir(PathBuf::from("empty2"));
    dirs::create(&empty2).await.unwrap();

    let branch2 = dir.subdir(PathBuf::from("branch2"));
    dirs::create(&branch2).await.unwrap();

    let file = branch2.file("keep.txt");
    files::write_string(&file, "keep this", WriteOptions::default())
        .await
        .unwrap();

    assert!(dirs::delete_if_empty_recursive(&dir).await.is_ok());
    assert!(dir.exists());
    assert!(!branch1.exists());
    assert!(branch2.exists());
}
