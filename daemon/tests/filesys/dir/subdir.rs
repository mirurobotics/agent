// internal crates
use super::*;

#[test]
fn basic() {
    let dir = filesys::Dir::new(PathBuf::from("path").join("dir"));
    let subdir = dir.subdir(PathBuf::from("subdir"));
    assert_eq!(subdir.path(), &dir.path().join("subdir"));
    assert_eq!(subdir.name().unwrap(), "subdir");
}

#[test]
fn nested_subdir_leading_slash() {
    let base_path = PathBuf::from("base").join("path");
    let base_dir = filesys::Dir::new(base_path);
    let nested_path = PathBuf::from("root").join("subdir");
    let nested = base_dir.subdir(nested_path);

    let expected_path = PathBuf::from("base")
        .join("path")
        .join("root")
        .join("subdir");
    assert_eq!(nested.path(), &expected_path);
    assert_eq!(nested.name().unwrap(), "subdir");
}

#[test]
fn nested_subdirs() {
    let base_path = PathBuf::from("base").join("path");
    let base_dir = filesys::Dir::new(base_path);
    let nested = base_dir.subdir("level1").subdir("level2").subdir("level3");

    let expected_path = PathBuf::from("base")
        .join("path")
        .join("level1")
        .join("level2")
        .join("level3");
    assert_eq!(nested.path(), &expected_path);
    assert_eq!(nested.name().unwrap(), "level3");
}

#[test]
fn with_spaces() {
    let dir = filesys::Dir::new(PathBuf::from("test"));
    let subdir = dir.subdir("space folder");
    assert_eq!(subdir.path(), &PathBuf::from("test").join("space folder"));
    assert_eq!(subdir.name().unwrap(), "space folder");

    let subdir = dir.subdir("hyphen-folder");
    assert_eq!(subdir.path(), &PathBuf::from("test").join("hyphen-folder"));
    assert_eq!(subdir.name().unwrap(), "hyphen-folder");
}

#[test]
fn with_empty_path() {
    let dir = filesys::Dir::new(PathBuf::from("test"));
    let subdir = dir.subdir("");
    assert_eq!(subdir.path(), &PathBuf::from("test").join(""));
}

#[test]
fn with_absolute_path_component() {
    let dir = filesys::Dir::new(PathBuf::from("test"));
    let path_component = PathBuf::from("absolute").join("path");
    let subdir = dir.subdir(path_component);
    assert_eq!(
        subdir.path(),
        &PathBuf::from("test").join("absolute").join("path")
    );
}

#[test]
fn with_dot_paths() {
    let dir = filesys::Dir::new(PathBuf::from("test"));
    let subdir = dir.subdir(".");
    assert_eq!(subdir.path(), &PathBuf::from("test").join("."));

    let subdir = dir.subdir("..");
    assert_eq!(subdir.path(), &PathBuf::from("test").join(".."));
}
