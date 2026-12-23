// internal crates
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
