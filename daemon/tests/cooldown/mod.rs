// internal crates
use miru_daemon::cooldown;

#[test]
fn test_calc_exp_backoff() {
    let opts = cooldown::Backoff {
        base_secs: 2,
        growth_factor: 1,
        max_secs: 10,
    };
    assert_eq!(cooldown::calc(&opts, 0), 2);
    let opts = cooldown::Backoff {
        base_secs: 4,
        growth_factor: 1,
        max_secs: 10,
    };
    assert_eq!(cooldown::calc(&opts, 1), 4);
    let opts = cooldown::Backoff {
        base_secs: 11,
        growth_factor: 1,
        max_secs: 10,
    };
    assert_eq!(cooldown::calc(&opts, 2), 10);

    let opts = cooldown::Backoff {
        base_secs: 1,
        growth_factor: 2,
        max_secs: 10,
    };
    assert_eq!(cooldown::calc(&opts, 0), 1);
    assert_eq!(cooldown::calc(&opts, 1), 2);
    assert_eq!(cooldown::calc(&opts, 3), 8);
    assert_eq!(cooldown::calc(&opts, 4), 10);

    let opts = cooldown::Backoff {
        base_secs: 3,
        growth_factor: 4,
        max_secs: 56,
    };
    assert_eq!(cooldown::calc(&opts, 0), 3);
    assert_eq!(cooldown::calc(&opts, 1), 12);
    assert_eq!(cooldown::calc(&opts, 2), 48);
    assert_eq!(cooldown::calc(&opts, 3), 56);
}

#[test]
fn test_calc_exp_backoff_edge_cases() {
    let opts = cooldown::Backoff {
        base_secs: 5,
        growth_factor: 2,
        max_secs: 100,
    };
    assert_eq!(cooldown::calc(&opts, 0), 5);

    let opts = cooldown::Backoff {
        base_secs: 0,
        growth_factor: 2,
        max_secs: 100,
    };
    assert_eq!(cooldown::calc(&opts, 5), 0);

    let opts = cooldown::Backoff {
        base_secs: i64::MAX,
        growth_factor: 2,
        max_secs: i64::MAX,
    };
    assert_eq!(
        cooldown::calc(&opts, 10),
        i64::MAX,
        "an overflow should saturate rather than panic"
    );
    let opts = cooldown::Backoff {
        base_secs: 1000,
        growth_factor: i64::MAX,
        max_secs: 500,
    };
    assert_eq!(cooldown::calc(&opts, 3), 500);
}
