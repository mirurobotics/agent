// internal crates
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
