// internal crates
use super::*;

#[test]
fn filename_with_leading_slash() {
    let dir_path = PathBuf::from("tmp").join("test_dir");
    let dir = filesys::Dir::new(dir_path.clone());
    let file = dir.file("/root/test.txt");
    assert_eq!(file.path(), &dir_path.join("root").join("test.txt"));
}

#[test]
fn abs_dir() {
    let dir_path = PathBuf::from("tmp").join("test_dir");
    let dir = filesys::Dir::new(dir_path.clone());
    let file = dir.file("test.txt");
    assert_eq!(file.path(), &dir_path.join("test.txt"));
}

#[test]
fn nested_file_path() {
    let dir_path = PathBuf::from("base").join("test_dir");
    let dir = filesys::Dir::new(dir_path.clone());
    let file = dir.file("nested/folder/test.txt");
    assert_eq!(
        file.path(),
        &dir_path.join("nested").join("folder").join("test.txt")
    );
}

#[test]
fn special_characters() {
    let dir_path = PathBuf::from("test_dir");
    let dir = filesys::Dir::new(dir_path.clone());

    let file = dir.file("my file.txt");
    assert_eq!(file.path(), &dir_path.join("my file.txt"));

    let file = dir.file("test.multiple.dots.txt");
    assert_eq!(file.path(), &dir_path.join("test.multiple.dots.txt"));

    let file = dir.file("my-file_name.txt");
    assert_eq!(file.path(), &dir_path.join("my-file_name.txt"));
}

#[test]
fn empty_filename() {
    let dir_path = PathBuf::from("test_dir");
    let dir = filesys::Dir::new(dir_path.clone());
    let file = dir.file("");
    assert_eq!(file.path(), &dir_path.join(""));
}

#[test]
fn with_different_extensions() {
    let dir_path = PathBuf::from("test_dir");
    let dir = filesys::Dir::new(dir_path.clone());

    let file = dir.file("filename");
    assert_eq!(file.path(), &dir_path.join("filename"));

    let file = dir.file("image.png");
    assert_eq!(file.path(), &dir_path.join("image.png"));

    let file = dir.file(".hidden");
    assert_eq!(file.path(), &dir_path.join(".hidden"));
}

#[test]
fn with_unicode_filename() {
    let dir_path = PathBuf::from("test_dir");
    let dir = filesys::Dir::new(dir_path.clone());

    let file = dir.file("文件.txt");
    assert_eq!(file.path(), &dir_path.join("文件.txt"));

    let file = dir.file("🦀rust.rs");
    assert_eq!(file.path(), &dir_path.join("🦀rust.rs"));
}
