// internal crates
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::disk::{Deployments, FileRules, Releases};

pub struct Stores {
    pub dpl: Deployments,
    pub rls: Releases,
    pub rules: FileRules,
    pub _dir: test_dirs::TempDir,
}

pub async fn setup(name: &str) -> Stores {
    let dir = test_dirs::temp(name).unwrap();
    Stores {
        dpl: Deployments::spawn(16, dir.file("deployments.json"), 1000)
            .await
            .unwrap()
            .handle,
        rls: Releases::spawn(16, dir.file("releases.json"), 1000)
            .await
            .unwrap()
            .handle,
        rules: FileRules::spawn(16, dir.file("file_rules.json"), 1000)
            .await
            .unwrap()
            .handle,
        _dir: dir,
    }
}
