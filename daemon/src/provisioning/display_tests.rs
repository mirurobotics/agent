// internal crates
use crate::provisioning::display::*;

mod color {
    use super::*;

    #[test]
    fn all_variants() {
        let cases = vec![
            (Colors::Red, "31"),
            (Colors::Green, "1;38;2;5;150;105"),
            (Colors::Yellow, "33"),
            (Colors::Blue, "34"),
            (Colors::Magenta, "35"),
            (Colors::Cyan, "36"),
            (Colors::White, "37"),
        ];
        for (variant, expected_params) in cases {
            let result = color("hello", variant);
            assert_eq!(
                result,
                format!("\x1b[{expected_params}mhello\x1b[0m"),
                "wrong SGR params for color {expected_params}"
            );
        }
    }

    #[test]
    fn empty_text() {
        let result = color("", Colors::Red);
        assert_eq!(result, "\x1b[31m\x1b[0m");
    }
}

mod format_info {
    use super::*;

    #[test]
    fn formats_with_green_arrow() {
        let result = format_info("test message");
        let expected = format!("{}test message", color("==> ", Colors::Green));
        assert_eq!(result, expected);
    }
}

mod enable_ansi {
    use super::*;

    #[test]
    fn is_callable() {
        enable_ansi();
    }
}
