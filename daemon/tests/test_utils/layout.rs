// internal crates
use super::filesys::{dirs as test_dirs, files as test_files};
use miru_daemon::disk::Layout;
use miru_daemon::filesys::dirs;

pub struct TempLayout {
    pub layout: Layout,
    pub _tmp: test_dirs::TempDir,
}

impl TempLayout {
    pub async fn activated(name: &str) -> Self {
        let tmp = Self::empty(name);
        let auth = tmp.layout.auth();
        test_files::seed(&auth.private_key(), "private").await;
        test_files::seed(&auth.public_key(), "public").await;
        tmp
    }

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
