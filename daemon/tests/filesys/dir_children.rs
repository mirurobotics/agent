// internal crates
use super::*;
use crate::test_utils::filesys::abs_path;

mod subdir {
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
        let nested_path = abs_path("/root/subdir");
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
        let path_component = abs_path("/absolute/path");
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
}

mod file {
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
}
