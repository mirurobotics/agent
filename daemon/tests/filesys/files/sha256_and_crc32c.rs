// internal crates
use super::*;

#[tokio::test]
async fn known_vector() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("check");
    files::write_string(&file, "123456789", WriteOptions::default())
        .await
        .unwrap();

    let (digest, crc32c) = files::sha256_and_crc32c(&file).await.unwrap();
    assert_eq!(
        crc32c, 0xE306_9283,
        "CRC-32C's published check value for 123456789"
    );
    assert_eq!(digest, files::sha256(&file).await.unwrap());
}

#[tokio::test]
async fn checksum_spans_multiple_reads() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("large");
    let contents = "a".repeat(LARGER_THAN_READ_BUFFER);
    files::write_string(&file, &contents, WriteOptions::default())
        .await
        .unwrap();

    let (digest, crc32c) = files::sha256_and_crc32c(&file).await.unwrap();
    assert_eq!(crc32c, 0x2228_7E53);
    assert_eq!(digest, files::sha256(&file).await.unwrap());
}
