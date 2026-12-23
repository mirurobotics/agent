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
