// standard crates
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
pub use std::path::PathBuf;

// internal crates
use crate::test_utils::filesys::dirs as test_dirs;
pub use crate::test_utils::testdata::testdata_dir;
use miru_daemon::crypt::{rsa, CryptErr};
use miru_daemon::filesys::{self, files, Overwrite, PathExt, WriteOptions};

async fn temp_key_pair() -> KeyFiles {
    let keys = key_files();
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

struct KeyFiles {
    _dir: test_dirs::TempDir,
    private_key: filesys::File,
    public_key: filesys::File,
}

fn key_files() -> KeyFiles {
    let dir = test_dirs::temp("crypt_rsa_test").unwrap();
    KeyFiles {
        private_key: dir.file("private_key.pem"),
        public_key: dir.file("public_key.pem"),
        _dir: dir,
    }
}

#[path = "rsa_fingerprint.rs"]
pub mod fingerprint;

#[path = "rsa_gen_key_pair.rs"]
pub mod gen_key_pair;

pub mod read_private_key {
    use super::*;

    #[tokio::test]
    async fn success() {
        let keys = key_files();

        rsa::gen_key_pair(
            rsa::KeySize::Rsa4096,
            &keys.private_key,
            &keys.public_key,
            Overwrite::Allow,
        )
        .await
        .unwrap();

        let result = rsa::read_private_key(&keys.private_key).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn invalid_file() {
        let crypt_dir = test_dirs::temp("crypt_rsa_test").unwrap();
        let private_key_path = crypt_dir.path().join("private_key.pem");

        let private_key_file = filesys::File::new(private_key_path.clone());
        files::delete(&private_key_file).await.unwrap();

        files::write_bytes(
            &private_key_file,
            &[4, 4],
            WriteOptions::OVERWRITE_NONATOMIC,
        )
        .await
        .unwrap();
        let result = rsa::read_private_key(&private_key_file).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn missing_file() {
        let crypt_dir = test_dirs::temp("crypt_rsa_test").unwrap();
        let private_key_path = crypt_dir.path().join("private_key.pem");

        let private_key_file = filesys::File::new(private_key_path.clone());
        files::delete(&private_key_file).await.unwrap();

        let result = rsa::read_private_key(&private_key_file).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn unsupported_pem_label() {
        let pem = "-----BEGIN EC PRIVATE KEY-----\nAAAA\n-----END EC PRIVATE KEY-----\n";
        let result = write_pem_and_read_private_key(pem).await.unwrap_err();
        assert!(matches!(result, CryptErr::UnsupportedPEMLabelErr(_)));
    }

    #[tokio::test]
    async fn pkcs1_label_with_invalid_der() {
        let pem = "-----BEGIN RSA PRIVATE KEY-----\nAAAA\n-----END RSA PRIVATE KEY-----\n";
        let result = write_pem_and_read_private_key(pem).await.unwrap_err();
        assert!(matches!(result, CryptErr::ParsePrivateKeyErr(_)));
    }

    #[tokio::test]
    async fn pkcs8_label_with_invalid_der() {
        let pem = "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n";
        let result = write_pem_and_read_private_key(pem).await.unwrap_err();
        assert!(matches!(result, CryptErr::ParsePrivateKeyErr(_)));
    }

    async fn write_pem_and_read_private_key(pem: &str) -> Result<(), CryptErr> {
        let crypt_dir = test_dirs::temp("crypt_rsa_test").unwrap();
        let private_key_file = filesys::File::new(crypt_dir.path().join("private_key.pem"));
        files::write_bytes(
            &private_key_file,
            pem.as_bytes(),
            WriteOptions::OVERWRITE_NONATOMIC,
        )
        .await
        .unwrap();
        rsa::read_private_key(&private_key_file).await.map(|_| ())
    }
}

pub mod read_public_key {
    use super::*;

    #[tokio::test]
    async fn success() {
        let keys = key_files();

        rsa::gen_key_pair(
            rsa::KeySize::Rsa4096,
            &keys.private_key,
            &keys.public_key,
            Overwrite::Allow,
        )
        .await
        .unwrap();

        let result = rsa::read_public_key(&keys.public_key).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn invalid_file() {
        let crypt_dir = test_dirs::temp("crypt_rsa_test").unwrap();
        let public_key_path = crypt_dir.path().join("public_key.pem");

        let public_key_file = filesys::File::new(public_key_path.clone());
        files::delete(&public_key_file).await.unwrap();

        files::write_bytes(&public_key_file, &[4, 4], WriteOptions::OVERWRITE_NONATOMIC)
            .await
            .unwrap();
        let result = rsa::read_public_key(&public_key_file).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn missing_file() {
        let crypt_dir = test_dirs::temp("crypt_rsa_test").unwrap();
        let public_key_path = crypt_dir.path().join("public_key.pem");

        let public_key_file = filesys::File::new(public_key_path.clone());
        files::delete(&public_key_file).await.unwrap();

        let result = rsa::read_public_key(&public_key_file).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn unsupported_pem_label() {
        let pem = "-----BEGIN RSA PUBLIC KEY-----\nAAAA\n-----END RSA PUBLIC KEY-----\n";
        let result = write_pem_and_read_public_key(pem).await.unwrap_err();
        assert!(matches!(result, CryptErr::UnsupportedPEMLabelErr(_)));
    }

    #[tokio::test]
    async fn spki_label_with_invalid_der() {
        let pem = "-----BEGIN PUBLIC KEY-----\nAAAA\n-----END PUBLIC KEY-----\n";
        let result = write_pem_and_read_public_key(pem).await.unwrap_err();
        assert!(matches!(result, CryptErr::ParsePublicKeyErr(_)));
    }

    async fn write_pem_and_read_public_key(pem: &str) -> Result<(), CryptErr> {
        let crypt_dir = test_dirs::temp("crypt_rsa_test").unwrap();
        let public_key_file = filesys::File::new(crypt_dir.path().join("public_key.pem"));
        files::write_bytes(
            &public_key_file,
            pem.as_bytes(),
            WriteOptions::OVERWRITE_NONATOMIC,
        )
        .await
        .unwrap();
        rsa::read_public_key(&public_key_file).await.map(|_| ())
    }
}

pub mod sign {
    use super::*;

    #[tokio::test]
    async fn round_trip_rs256() {
        let keys = super::temp_key_pair().await;
        let data = b"hello world";
        let signature = rsa::sign_rs256(&keys.private_key, data).await.unwrap();
        assert!(rsa::verify_rs256(&keys.public_key, data, &signature)
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn round_trip_rs512() {
        let keys = super::temp_key_pair().await;
        let data = b"hello world";
        let signature = rsa::sign_rs512(&keys.private_key, data).await.unwrap();
        assert!(rsa::verify_rs512(&keys.public_key, data, &signature)
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn missing_file() {
        let crypt_dir = test_dirs::temp("crypt_rsa_test").unwrap();
        let private_key_file = crypt_dir.file("private_key.pem");
        files::delete(&private_key_file).await.unwrap();

        let result = rsa::sign_rs256(&private_key_file, b"hello world").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn invalid_file() {
        let crypt_dir = test_dirs::temp("crypt_rsa_test").unwrap();
        let private_key_file = crypt_dir.file("private_key.pem");
        files::write_bytes(
            &private_key_file,
            &[4, 4],
            WriteOptions::OVERWRITE_NONATOMIC,
        )
        .await
        .unwrap();

        let result = rsa::sign_rs256(&private_key_file, b"hello world").await;
        assert!(result.is_err());
    }
}

#[path = "rsa_verify.rs"]
pub mod verify;

/// OpenSSL-generated fixtures pin formats provisioned devices rely on; these must keep passing.
#[path = "rsa_golden.rs"]
pub mod golden;
