// internal crates
use super::*;

pub mod sign {
    use super::*;

    #[tokio::test]
    async fn round_trip_rs256() {
        let keys = KeyFiles::generate("crypt_rsa_test").await;
        let data = b"hello world";
        let signature = rsa::sign_rs256(&keys.private_key, data).await.unwrap();
        assert!(rsa::verify_rs256(&keys.public_key, data, &signature)
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn round_trip_rs512() {
        let keys = KeyFiles::generate("crypt_rsa_test").await;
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

pub mod verify {
    use super::*;

    #[tokio::test]
    async fn wrong_data_returns_false() {
        let keys = KeyFiles::generate("crypt_rsa_test").await;
        let signature = rsa::sign_rs256(&keys.private_key, b"hello world")
            .await
            .unwrap();
        let is_valid = rsa::verify_rs256(&keys.public_key, b"different data", &signature)
            .await
            .unwrap();
        assert!(!is_valid);
    }

    #[tokio::test]
    async fn wrong_key_pair_returns_false() {
        let dir = test_dirs::temp("crypt_rsa_test").unwrap();
        let priv1 = dir.file("priv1.pem");
        let pub1 = dir.file("pub1.pem");
        rsa::gen_key_pair(rsa::KeySize::Rsa2048, &priv1, &pub1, Overwrite::Allow)
            .await
            .unwrap();
        let priv2 = dir.file("priv2.pem");
        let pub2 = dir.file("pub2.pem");
        rsa::gen_key_pair(rsa::KeySize::Rsa2048, &priv2, &pub2, Overwrite::Allow)
            .await
            .unwrap();

        let data = b"hello world";
        let signature = rsa::sign_rs256(&priv1, data).await.unwrap();
        let is_valid = rsa::verify_rs256(&pub2, data, &signature).await.unwrap();
        assert!(!is_valid);
    }

    #[tokio::test]
    async fn empty_data() {
        let keys = KeyFiles::generate("crypt_rsa_test").await;
        let data = b"";
        let signature = rsa::sign_rs256(&keys.private_key, data).await.unwrap();
        assert!(!signature.is_empty());
        let is_valid = rsa::verify_rs256(&keys.public_key, data, &signature)
            .await
            .unwrap();
        assert!(is_valid);
    }

    #[tokio::test]
    async fn missing_file() {
        let crypt_dir = test_dirs::temp("crypt_rsa_test").unwrap();
        let public_key_file = crypt_dir.file("public_key.pem");
        files::delete(&public_key_file).await.unwrap();

        let result = rsa::verify_rs256(&public_key_file, b"hello world", &[4, 4]).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn invalid_file() {
        let crypt_dir = test_dirs::temp("crypt_rsa_test").unwrap();
        let public_key_file = crypt_dir.file("public_key.pem");
        files::write_bytes(&public_key_file, &[4, 4], WriteOptions::OVERWRITE_NONATOMIC)
            .await
            .unwrap();

        let result = rsa::verify_rs256(&public_key_file, b"hello world", &[4, 4]).await;
        assert!(result.is_err());
    }
}

/// OpenSSL-generated fixtures pin formats provisioned devices rely on; these must keep passing.
pub mod golden {
    use super::*;

    #[tokio::test]
    async fn sign_rs256_matches_golden_for_pkcs1_and_pkcs8() {
        let message = fixture_bytes("message.txt").await;
        let expected = fixture_bytes("message.sig.rs256").await;

        let from_pkcs1 = rsa::sign_rs256(&fixture_file("rsa2048_pkcs1.pem"), &message)
            .await
            .unwrap();
        assert_eq!(from_pkcs1, expected);

        let from_pkcs8 = rsa::sign_rs256(&fixture_file("rsa2048_pkcs8.pem"), &message)
            .await
            .unwrap();
        assert_eq!(from_pkcs8, expected);
    }

    #[tokio::test]
    async fn sign_rs512_matches_golden_for_pkcs1_and_pkcs8() {
        let message = fixture_bytes("message.txt").await;
        let expected = fixture_bytes("message.sig.rs512").await;

        let from_pkcs1 = rsa::sign_rs512(&fixture_file("rsa2048_pkcs1.pem"), &message)
            .await
            .unwrap();
        assert_eq!(from_pkcs1, expected);

        let from_pkcs8 = rsa::sign_rs512(&fixture_file("rsa2048_pkcs8.pem"), &message)
            .await
            .unwrap();
        assert_eq!(from_pkcs8, expected);
    }

    #[tokio::test]
    async fn verify_rs256_accepts_golden_and_rejects_tampered() {
        let message = fixture_bytes("message.txt").await;
        let signature = fixture_bytes("message.sig.rs256").await;
        let spki = fixture_file("rsa2048_spki.pem");

        assert!(rsa::verify_rs256(&spki, &message, &signature)
            .await
            .unwrap());

        let mut tampered = message.clone();
        tampered[0] ^= 0x01;
        assert!(!rsa::verify_rs256(&spki, &tampered, &signature)
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn verify_rs512_accepts_golden_and_rejects_tampered() {
        let message = fixture_bytes("message.txt").await;
        let signature = fixture_bytes("message.sig.rs512").await;
        let spki = fixture_file("rsa2048_spki.pem");

        assert!(rsa::verify_rs512(&spki, &message, &signature)
            .await
            .unwrap());

        let mut tampered = message.clone();
        tampered[0] ^= 0x01;
        assert!(!rsa::verify_rs512(&spki, &tampered, &signature)
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn verify_rejects_other_algorithm() {
        let message = fixture_bytes("message.txt").await;
        let rs256_sig = fixture_bytes("message.sig.rs256").await;
        let rs512_sig = fixture_bytes("message.sig.rs512").await;
        let spki = fixture_file("rsa2048_spki.pem");

        assert!(!rsa::verify_rs256(&spki, &message, &rs512_sig)
            .await
            .unwrap());
        assert!(!rsa::verify_rs512(&spki, &message, &rs256_sig)
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn fingerprint_matches_golden_spki_digest() {
        let public_key = rsa::read_public_key(&fixture_file("rsa2048_spki.pem"))
            .await
            .unwrap();
        let fingerprint = rsa::fingerprint(&public_key).unwrap();

        let expected = String::from_utf8(fixture_bytes("fingerprint.txt").await).unwrap();
        assert_eq!(fingerprint, expected.trim_end());
    }

    async fn fixture_bytes(name: &str) -> Vec<u8> {
        files::read_bytes(&fixture_file(name))
            .await
            .unwrap_or_else(|err| panic!("read fixture {name}: {err}"))
    }

    fn fixture_file(name: &str) -> filesys::File {
        filesys::File::new(fixture_path(name))
    }

    fn fixture_path(name: &str) -> PathBuf {
        testdata_dir()
            .subdir(PathBuf::from("crypt"))
            .path()
            .join(name)
    }
}
