// internal crates
use super::filesys::dirs as test_dirs;
use miru_daemon::crypt::rsa;
use miru_daemon::filesys::{self, Overwrite};

pub struct KeyFiles {
    pub private_key: filesys::File,
    pub public_key: filesys::File,
    pub _dir: test_dirs::TempDir,
}

impl KeyFiles {
    pub async fn generate(name: &str) -> Self {
        let keys = Self::missing(name);
        rsa::gen_key_pair(
            rsa::KeySize::Rsa2048,
            &keys.private_key,
            &keys.public_key,
            Overwrite::Allow,
        )
        .await
        .unwrap();
        keys
    }

    pub fn missing(name: &str) -> Self {
        let dir = test_dirs::temp(name).unwrap();
        Self {
            private_key: dir.file("private_key.pem"),
            public_key: dir.file("public_key.pem"),
            _dir: dir,
        }
    }
}
