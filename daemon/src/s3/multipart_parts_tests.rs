// internal crates
use crate::s3::{multipart::tests::*, store::tests::store_on};

// external crates
use aws_smithy_http_client::test_util::NeverClient;
use tokio::time::Instant;

#[test]
fn part_size_uses_fixed_size_below_the_part_ceiling() {
    assert_eq!(Store::part_size_for(0), PART_SIZE);
    assert_eq!(Store::part_size_for(PART_SIZE), PART_SIZE);
    assert_eq!(Store::part_size_for(PART_SIZE * MAX_PARTS), PART_SIZE);
}

#[test]
fn part_size_grows_to_stay_under_the_part_ceiling() {
    let size = PART_SIZE * MAX_PARTS + 1;
    let part = Store::part_size_for(size);
    assert!(part > PART_SIZE);
    assert!(size.div_ceil(part) <= MAX_PARTS);
}

#[test]
fn part_size_never_drops_below_the_minimum() {
    assert!(Store::part_size_for(0) >= MIN_PART_SIZE);
}

#[test]
fn part_plan_final_part_carries_the_remainder() {
    assert_eq!(
        Store::part_plan(PART_SIZE + 1024),
        vec![(1, 0, PART_SIZE), (2, PART_SIZE, 1024)]
    );
}

#[test]
fn part_plan_exact_multiple_has_no_trailing_zero_part() {
    assert_eq!(
        Store::part_plan(3 * PART_SIZE),
        vec![
            (1, 0, PART_SIZE),
            (2, PART_SIZE, PART_SIZE),
            (3, 2 * PART_SIZE, PART_SIZE),
        ]
    );
}

#[test]
fn part_plan_single_full_part() {
    assert_eq!(Store::part_plan(PART_SIZE), vec![(1, 0, PART_SIZE)]);
}

#[test]
fn part_plan_grown_size_fits_limit_and_covers_all() {
    let size = PART_SIZE * MAX_PARTS + 1;
    let plan = Store::part_plan(size);

    assert!(plan.len() as u64 <= MAX_PARTS);

    let mut expected_offset: u64 = 0;
    let mut total_len: u64 = 0;
    for (i, &(part_number, offset, len)) in plan.iter().enumerate() {
        assert_eq!(part_number, (i + 1) as i32);
        assert_eq!(offset, expected_offset);
        expected_offset += len;
        total_len += len;
    }
    assert_eq!(total_len, size, "the parts should cover every byte once");
}

/// Stall protection uses the wall clock, so under paused time only time limits end these.
pub mod stalls {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn stalled_upload_part_maps_to_connection_err() {
        let len: u64 = 64 * 1024;
        let temp_file = temp_file_with(&vec![0u8; len as usize]).await;
        let src = Source::open(temp_file.to_file(), &obj("big.bin"))
            .await
            .unwrap();
        let store = store_on(NeverClient::new());
        let start = Instant::now();

        let err = store
            .upload_part(&src, &obj("big.bin"), UPLOAD_ID, 1, 0, len)
            .await
            .unwrap_err();

        assert!(matches!(err, S3Err::ConnectionErr(_)), "got {err:?}");
        assert_eq!(start.elapsed(), sdk::upload_timeout(len));
    }

    #[tokio::test(start_paused = true)]
    async fn stalled_complete_maps_to_connection_err() {
        let store = store_on(NeverClient::new());
        let part = CompletedPart::builder()
            .part_number(1)
            .e_tag("\"e1\"")
            .build();
        let start = Instant::now();

        let err = store
            .complete_multipart_upload(&obj("big.bin"), UPLOAD_ID, &[part])
            .await
            .unwrap_err();

        assert!(matches!(err, S3Err::ConnectionErr(_)), "got {err:?}");
        assert_eq!(start.elapsed(), sdk::COMPLETE_TIMEOUT);
    }

    #[tokio::test(start_paused = true)]
    async fn stalled_abort_maps_to_connection_err() {
        let store = store_on(NeverClient::new());
        let start = Instant::now();

        let err = store
            .abort_multipart_upload(&obj("big.bin"), UPLOAD_ID)
            .await
            .unwrap_err();

        assert!(matches!(err, S3Err::ConnectionErr(_)), "got {err:?}");
        assert_eq!(start.elapsed(), sdk::ABORT_TIMEOUT);
    }
}
