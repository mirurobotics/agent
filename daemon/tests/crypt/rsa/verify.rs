// internal crates
use super::*;

#[tokio::test]
async fn wrong_data_returns_false() {
    let keys = super::temp_key_pair().await;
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
    let keys = super::temp_key_pair().await;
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

#[tokio::test]
async fn rejects_other_algorithm() {
    let crypt = crypt_testdata();
    let spki = crypt.file("rsa2048_spki.pem");
    let message = files::read_bytes(&crypt.file("message.txt")).await.unwrap();
    let rs256_sig = files::read_bytes(&crypt.file("message.sig.rs256"))
        .await
        .unwrap();
    let rs512_sig = files::read_bytes(&crypt.file("message.sig.rs512"))
        .await
        .unwrap();

    assert!(!rsa::verify_rs256(&spki, &message, &rs512_sig)
        .await
        .unwrap());
    assert!(!rsa::verify_rs512(&spki, &message, &rs256_sig)
        .await
        .unwrap());
}

fn crypt_testdata() -> filesys::Dir {
    testdata_dir().subdir(PathBuf::from("crypt"))
}
