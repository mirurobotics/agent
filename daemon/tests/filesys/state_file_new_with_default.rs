// internal crates
use super::*;
#[cfg(unix)]
use crate::test_utils::filesys::access::make_read_only;

#[tokio::test]
async fn doesnt_exist() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");

    let state_file = TokenFile::new_with_default(file, Token::default())
        .await
        .unwrap();
    assert_eq!(state_file.read().as_ref(), &Token::default());
}

#[tokio::test]
async fn exists_invalid_data() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");

    files::write_string(&file, "invalid-data", WriteOptions::default())
        .await
        .unwrap();

    let state_file = TokenFile::new_with_default(file.clone(), Token::default())
        .await
        .unwrap();
    assert_eq!(state_file.read().as_ref(), &Token::default());

    let aside = corrupt_siblings(&dir).await;
    assert_eq!(aside.len(), 1, "{aside:?}");
    assert_eq!(files::read_string(&aside[0]).await.unwrap(), "invalid-data");
    assert_eq!(
        files::read_json::<Token>(&file).await.unwrap(),
        Token::default()
    );
}

// An error other than "missing" or "unparseable" (here: the path is a
// directory) is retried, then returned, and nothing is overwritten.
#[tokio::test(start_paused = true)]
async fn unreadable_file_is_left_untouched() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");
    dirs::create(&Dir::new(file.path().clone())).await.unwrap();

    let result = TokenFile::new_with_default(file.clone(), Token::default()).await;

    assert!(result.is_err());
    assert!(Dir::new(file.path().clone()).exists());
    assert!(corrupt_siblings(&dir).await.is_empty());
}

// A read error that clears while retrying (here: a directory at the path
// is replaced by a valid file) reads the file instead of failing. Time is
// paused, so the fix runs at 10 ms, strictly between the first read and
// the first retry at 50 ms.
#[tokio::test(start_paused = true)]
async fn transient_read_error_is_retried() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");
    let blocker = Dir::new(file.path().clone());
    dirs::create(&blocker).await.unwrap();
    let token = Token {
        token: "test-token".to_string(),
        expires_at: Utc::now() + Duration::days(1),
    };

    let (fix_file, fix_token) = (file.clone(), token.clone());
    let fixer = tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        tokio::fs::remove_dir(blocker.path()).await.unwrap();
        files::write_json(&fix_file, &fix_token, WriteOptions::OVERWRITE_ATOMIC)
            .await
            .unwrap();
    });

    let state_file = TokenFile::new_with_default(file, Token::default())
        .await
        .unwrap();
    fixer.await.unwrap();
    assert_eq!(state_file.read().as_ref(), &token);
}

#[cfg(unix)]
#[tokio::test]
async fn unparseable_file_in_a_read_only_dir_is_left_untouched() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");
    files::write_string(&file, "invalid-data", WriteOptions::default())
        .await
        .unwrap();
    let _denied = make_read_only(&dir);

    let result = TokenFile::new_with_default(file.clone(), Token::default()).await;

    assert!(matches!(result, Err(FileSysErr::AtomicWriteFileErr(_))));
    assert_eq!(files::read_string(&file).await.unwrap(), "invalid-data");
}

#[tokio::test]
async fn exists() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");

    let token = Token {
        token: "test-token".to_string(),
        expires_at: Utc::now() + Duration::days(1),
    };
    files::write_json(&file, &token, WriteOptions::default())
        .await
        .unwrap();

    let state_file = TokenFile::new_with_default(file, Token::default())
        .await
        .unwrap();
    assert_eq!(state_file.read().as_ref(), &token);
}

// Each recovery keeps its own aside copy instead of overwriting an
// earlier one.
#[tokio::test]
async fn repeated_recoveries_keep_every_aside_copy() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");

    for contents in ["first-bad", "second-bad"] {
        files::write_string(&file, contents, WriteOptions::OVERWRITE_ATOMIC)
            .await
            .unwrap();
        TokenFile::new_with_default(file.clone(), Token::default())
            .await
            .unwrap();
    }

    let mut kept = Vec::new();
    for aside in corrupt_siblings(&dir).await {
        kept.push(files::read_string(&aside).await.unwrap());
    }
    kept.sort();
    assert_eq!(kept, vec!["first-bad", "second-bad"]);
}

async fn corrupt_siblings(dir: &Dir) -> Vec<File> {
    let mut found = Vec::new();
    let mut entries = tokio::fs::read_dir(dir.path()).await.unwrap();
    while let Some(entry) = entries.next_entry().await.unwrap() {
        if entry.file_name().to_string_lossy().contains(".corrupt-") {
            found.push(File::new(entry.path()));
        }
    }
    found
}
