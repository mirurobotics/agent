// internal crates
use crate::filesys::dirs::*;
use crate::test_utils::filesys::dirs::temp;

// ================================ temp ================================= //
#[test]
fn temp_dir_exists_until_guard_drops() {
    let tmp = temp("testing").unwrap();

    let path = tmp.path().clone();
    assert!(path.exists());

    assert_eq!(tmp.path(), &path);
    let subdir = tmp.subdir("child");
    assert_eq!(subdir.path(), &path.join("child"));

    assert_eq!(tmp.dir().path(), &path);
    assert_eq!(tmp.to_dir().path(), &path);

    drop(tmp);
    assert!(!path.exists());
}
