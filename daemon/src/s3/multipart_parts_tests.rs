// internal crates
use crate::s3::multipart::tests::*;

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
