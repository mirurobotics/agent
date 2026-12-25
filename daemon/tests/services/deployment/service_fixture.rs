// internal crates
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::disk::Deployments;
use miru_daemon::models::{Deployment, DplActivity, DplErrStatus, DplTarget};

// external crates
use chrono::{DateTime, Utc};

pub struct Fixture {
    pub _dir: test_dirs::TempDir,
    pub dpl_stor: Deployments,
}

pub async fn setup(name: &str) -> Fixture {
    let dir = test_dirs::temp(name).unwrap();
    let dpl_stor = Deployments::spawn(16, dir.file("deployments.json"), 1000)
        .await
        .unwrap()
        .handle;
    Fixture {
        _dir: dir,
        dpl_stor,
    }
}

pub fn make_deployment(id: &str, activity: DplActivity) -> Deployment {
    Deployment {
        id: id.to_string(),
        activity_status: activity,
        error_status: DplErrStatus::None,
        target_status: DplTarget::Deployed,
        created_at: DateTime::<Utc>::UNIX_EPOCH,
        ..Default::default()
    }
}
