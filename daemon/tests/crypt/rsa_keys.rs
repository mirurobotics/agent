// internal crates
use super::*;

pub mod gen_key_pair {
    use super::*;

    #[tokio::test]
    async fn success_doesnt_exist_overwrite_true() {
        let keys = key_files();

        let result = rsa::gen_key_pair(
            rsa::KeySize::Rsa4096,
            &keys.private_key,
            &keys.public_key,
            Overwrite::Allow,
        )
        .await;
        assert!(result.is_ok());

        assert!(keys.private_key.exists());
        assert!(keys.public_key.exists());
    }

    #[tokio::test]
    async fn success_doesnt_exist_overwrite_false() {
        let keys = key_files();

        let result = rsa::gen_key_pair(
            rsa::KeySize::Rsa4096,
            &keys.private_key,
            &keys.public_key,
            Overwrite::Deny,
        )
        .await;
        assert!(result.is_ok());

        assert!(keys.private_key.exists());
        assert!(keys.public_key.exists());
    }

    #[tokio::test]
    async fn success_existing_files_overwrite_true() {
        let keys = key_files();

        write_stub(&keys.public_key).await;
        rsa::gen_key_pair(
            rsa::KeySize::Rsa4096,
            &keys.private_key,
            &keys.public_key,
            Overwrite::Allow,
        )
        .await
        .unwrap();
        assert!(keys.public_key.exists());

        files::delete(&keys.private_key).await.unwrap();
        files::delete(&keys.public_key).await.unwrap();
        write_stub(&keys.private_key).await;
        rsa::gen_key_pair(
            rsa::KeySize::Rsa4096,
            &keys.private_key,
            &keys.public_key,
            Overwrite::Deny,
        )
        .await
        .unwrap_err();

        assert!(keys.private_key.exists());
    }

    #[tokio::test]
    async fn failure_existing_files_overwrite_false() {
        let keys = key_files();

        write_stub(&keys.public_key).await;
        rsa::gen_key_pair(
            rsa::KeySize::Rsa4096,
            &keys.private_key,
            &keys.public_key,
            Overwrite::Deny,
        )
        .await
        .unwrap_err();
        files::delete(&keys.public_key).await.unwrap();

        write_stub(&keys.private_key).await;
        rsa::gen_key_pair(
            rsa::KeySize::Rsa4096,
            &keys.private_key,
            &keys.public_key,
            Overwrite::Deny,
        )
        .await
        .unwrap_err();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn file_permissions() {
        let keys = temp_key_pair().await;

        let private_perms = files::permissions(&keys.private_key).await.unwrap();
        let public_perms = files::permissions(&keys.public_key).await.unwrap();
        assert_eq!(
            private_perms.mode() & 0o777,
            0o600,
            "private key should be 600"
        );
        assert_eq!(
            public_perms.mode() & 0o777,
            0o640,
            "public key should be 640"
        );
    }

    #[tokio::test]
    async fn writes_pkcs8_private_and_spki_public_pem() {
        let keys = temp_key_pair().await;

        let private_pem = files::read_string(&keys.private_key).await.unwrap();
        assert!(private_pem.starts_with("-----BEGIN PRIVATE KEY-----"));
        let public_pem = files::read_string(&keys.public_key).await.unwrap();
        assert!(
            public_pem.starts_with("-----BEGIN PUBLIC KEY-----"),
            "the control plane stores the public PEM verbatim, so it must stay SPKI"
        );

        let data = b"pkcs8 round trip";
        let signature = rsa::sign_rs256(&keys.private_key, data).await.unwrap();
        assert!(rsa::verify_rs256(&keys.public_key, data, &signature)
            .await
            .unwrap());
    }

    async fn write_stub(file: &filesys::File) {
        files::write_bytes(file, &[4, 4], WriteOptions::OVERWRITE_NONATOMIC)
            .await
            .unwrap();
    }
}

pub mod fingerprint {
    // internal crates
    use super::*;
    use miru_daemon::crypt::rsa::fingerprint;

    #[tokio::test]
    async fn success_deterministic_for_known_key() {
        let keys = temp_key_pair().await;

        let public_key = rsa::read_public_key(&keys.public_key).await.unwrap();
        let fp_a = fingerprint(&public_key).unwrap();
        let fp_b = fingerprint(&public_key).unwrap();

        assert_eq!(fp_a, fp_b);

        assert_eq!(fp_a.len(), 64);
        assert!(fp_a
            .chars()
            .all(|character| character.is_ascii_hexdigit() && !character.is_ascii_uppercase()));
    }

    #[tokio::test]
    async fn differs_across_keys() {
        let crypt_dir = test_dirs::temp("crypt_rsa_test").unwrap();
        let priv1 = filesys::File::new(crypt_dir.path().join("priv1.pem"));
        let pub1 = filesys::File::new(crypt_dir.path().join("pub1.pem"));
        rsa::gen_key_pair(rsa::KeySize::Rsa2048, &priv1, &pub1, Overwrite::Allow)
            .await
            .unwrap();
        let priv2 = filesys::File::new(crypt_dir.path().join("priv2.pem"));
        let pub2 = filesys::File::new(crypt_dir.path().join("pub2.pem"));
        rsa::gen_key_pair(rsa::KeySize::Rsa2048, &priv2, &pub2, Overwrite::Allow)
            .await
            .unwrap();

        let key1 = rsa::read_public_key(&pub1).await.unwrap();
        let key2 = rsa::read_public_key(&pub2).await.unwrap();
        assert_ne!(fingerprint(&key1).unwrap(), fingerprint(&key2).unwrap());
    }
}
