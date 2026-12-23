// internal crates
use super::*;

#[tokio::test]
async fn get_returns_the_report() {
    let fixture = Fixture::new().await;
    let mut arm = reported("arm", None, None);
    arm.format = InstanceFormat::Yaml;
    put_all(&fixture.store, &[&arm]).await;

    let report = fixture.store.get(arm.report_id).await.unwrap();

    let expected = Report {
        metadata: arm,
        data: DATA.to_string(),
    };
    assert_eq!(report, expected);
}

#[tokio::test]
async fn get_is_not_found_for_an_unknown_report() {
    let fixture = Fixture::new().await;
    put_all(&fixture.store, &[&reported("arm", None, None)]).await;

    let err = fixture.store.get(Uuid::new_v4()).await.unwrap_err();

    assert!(matches!(err, CalibrationsErr::NotFoundErr(_)), "{err:?}");
}

#[tokio::test]
async fn get_is_not_found_when_no_entry_names_it() {
    let fixture = Fixture::new().await;
    let unnamed = Uuid::new_v4();
    fixture.write_orphan(unnamed).await;

    let err = fixture.store.get(unnamed).await.unwrap_err();

    assert!(matches!(err, CalibrationsErr::NotFoundErr(_)), "{err:?}");
}

#[tokio::test]
async fn get_is_not_found_when_its_content_file_is_missing() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm]).await;
    files::delete(&fixture.content_file(arm.report_id))
        .await
        .unwrap();

    let err = fixture.store.get(arm.report_id).await.unwrap_err();

    assert!(matches!(err, CalibrationsErr::NotFoundErr(_)), "{err:?}");
}

#[tokio::test]
async fn get_fails_when_its_content_file_cannot_be_read() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm]).await;
    fixture.block_content(arm.report_id).await;

    let err = fixture.store.get(arm.report_id).await.unwrap_err();

    assert!(matches!(err, CalibrationsErr::FileSysErr(_)), "{err:?}");
}
