// internal crates
use crate::provisioning::shared::*;

// external crates
use serial_test::serial;

mod read_token_from_env {
    use super::*;

    #[test]
    #[serial]
    fn returns_token_when_set() {
        env::set_var("MIRU_PROVISIONING_TOKEN", "test-token-123");
        let result = read_token_from_env();
        assert_eq!(result.unwrap(), "test-token-123");
        env::remove_var("MIRU_PROVISIONING_TOKEN");
    }

    #[test]
    #[serial]
    fn returns_error_when_not_set() {
        env::remove_var("MIRU_PROVISIONING_TOKEN");
        let result = read_token_from_env();
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(
            matches!(err, ProvisionErr::MissingEnvVarErr(ref e) if e.name == "MIRU_PROVISIONING_TOKEN"),
            "expected MissingEnvVarErr, got: {err:?}"
        );
    }

    #[test]
    #[serial]
    fn returns_error_when_empty() {
        env::set_var("MIRU_PROVISIONING_TOKEN", "");
        let result = read_token_from_env();
        env::remove_var("MIRU_PROVISIONING_TOKEN");
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(
            matches!(err, ProvisionErr::MissingEnvVarErr(ref e) if e.name == "MIRU_PROVISIONING_TOKEN"),
            "expected MissingEnvVarErr, got: {err:?}"
        );
    }
}
