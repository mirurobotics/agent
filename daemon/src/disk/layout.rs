// internal crates
use crate::filesys;
use crate::platform;

#[derive(Clone, Debug)]
pub struct Layout {
    pub filesystem_root: filesys::Dir,
}

impl Layout {
    pub fn new(filesystem_root: filesys::Dir) -> Self {
        Self { filesystem_root }
    }

    pub fn root(&self) -> filesys::Dir {
        self.filesystem_root.subdir(platform::data_root_suffix())
    }

    pub fn temp_dir(&self) -> filesys::Dir {
        self.root().subdir("tmp")
    }

    pub fn auth(&self) -> AuthLayout {
        AuthLayout::new(self.root().subdir("auth"))
    }

    pub fn settings(&self) -> filesys::File {
        self.root().file("settings.json")
    }

    pub fn resources(&self) -> filesys::Dir {
        self.root().subdir("resources")
    }

    pub fn device(&self) -> filesys::File {
        self.root().file("device.json")
    }

    pub fn agent_version(&self) -> filesys::File {
        self.root().file("agent_version")
    }

    pub fn system_metadata(&self) -> filesys::File {
        self.root().file("system_metadata.json")
    }

    pub fn scanner_snapshot(&self) -> filesys::File {
        self.root().file("scanner.json")
    }

    pub fn upload_queue(&self) -> filesys::File {
        self.root().file("upload_queue.json")
    }

    pub fn delete_queue(&self) -> filesys::File {
        self.root().file("delete_queue.json")
    }

    pub fn calibrations(&self) -> CalibrationsLayout {
        CalibrationsLayout::new(self.root().subdir("calibrations"))
    }

    fn config_instances(&self) -> filesys::Dir {
        self.resources().subdir("config_instances")
    }

    pub fn config_instance_index(&self) -> filesys::File {
        self.config_instances().file("metadata.json")
    }

    pub fn config_instance_content(&self) -> filesys::Dir {
        self.config_instances().subdir("contents")
    }

    pub fn deployments(&self) -> filesys::File {
        self.resources().file("deployments.json")
    }

    pub fn releases(&self) -> filesys::File {
        self.resources().file("releases.json")
    }

    pub fn file_rules(&self) -> filesys::File {
        self.resources().file("file_rules.json")
    }

    pub fn git_commits(&self) -> filesys::File {
        self.resources().file("git_commits.json")
    }

    pub fn events_dir(&self) -> filesys::Dir {
        self.root().subdir("events")
    }

    pub fn events_log_file(&self) -> filesys::File {
        self.events_dir().file("events.jsonl")
    }

    /// Sits outside the private data root, so clients can read it without a grant on that root.
    pub fn device_api(&self) -> filesys::File {
        #[cfg(unix)]
        {
            self.filesystem_root
                .subdir("run")
                .subdir("miru")
                .file("device-api.json")
        }
        #[cfg(windows)]
        {
            self.filesystem_root
                .subdir("Miru")
                .subdir("device-api")
                .file("device-api.json")
        }
    }
}

impl Default for Layout {
    fn default() -> Self {
        Self::new(filesys::Dir::new(platform::data_root_base()))
    }
}

pub struct AuthLayout {
    pub root: filesys::Dir,
}

impl AuthLayout {
    pub fn new(root: filesys::Dir) -> Self {
        Self { root }
    }

    pub fn private_key(&self) -> filesys::File {
        self.root.file("private_key.pem")
    }

    pub fn public_key(&self) -> filesys::File {
        self.root.file("public_key.pem")
    }

    pub fn token(&self) -> filesys::File {
        self.root.file("token.json")
    }
}

/// One report file per queued calibration, so a queue write never rewrites the content.
pub struct CalibrationsLayout {
    pub root: filesys::Dir,
}

impl CalibrationsLayout {
    pub fn new(root: filesys::Dir) -> Self {
        Self { root }
    }

    pub fn queue(&self) -> filesys::File {
        self.root.file("queue.json")
    }

    pub fn reports(&self) -> filesys::Dir {
        self.root.subdir("reports")
    }

    pub fn latest(&self) -> LatestCalsLayout {
        LatestCalsLayout::new(self.root.subdir("latest"))
    }
}

/// `reset` keeps this, so its format must stay readable by newer agents.
pub struct LatestCalsLayout {
    pub root: filesys::Dir,
}

impl LatestCalsLayout {
    pub fn new(root: filesys::Dir) -> Self {
        Self { root }
    }

    pub fn index(&self) -> filesys::File {
        self.root.file("index.json")
    }

    pub fn contents(&self) -> filesys::Dir {
        self.root.subdir("contents")
    }
}
