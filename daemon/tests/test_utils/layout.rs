// internal crates
use super::filesys::dirs as test_dirs;
use miru_daemon::disk::Layout;
use miru_daemon::filesys::dirs;

pub struct TempLayout {
    pub layout: Layout,
    pub _tmp: test_dirs::TempDir,
}

impl TempLayout {
    pub async fn with_auth_dir(name: &str) -> Self {
        let tmp = Self::empty(name);
        dirs::create_if_absent(&tmp.layout.auth().root)
            .await
            .unwrap();
        tmp
    }

    pub fn empty(name: &str) -> Self {
        let dir = test_dirs::temp(name).unwrap();
        Self {
            layout: Layout::new(dir.to_dir()),
            _tmp: dir,
        }
    }
}
