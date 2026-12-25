// internal crates
use crate::provisioning::session::*;
use crate::trace;

mod success_message {
    use super::*;

    #[test]
    fn names_the_command_and_device() {
        let cases = [
            ("provision", "Successfully provisioned this device as "),
            ("reprovision", "Successfully reprovisioned this device as "),
        ];
        for (command, text) in cases {
            assert_eq!(
                format!("\x1b[1;38;2;5;150;105m==> \x1b[0m{text}\x1b[1;38;2;5;150;105mleg\x1b[0m!"),
                success_message(command, "leg"),
                "{command}"
            );
        }
    }
}

mod failure_message {
    use super::*;

    #[test]
    fn names_the_command_and_error() {
        let err = ProvisionErr::MissingEnvVarErr(MissingEnvVarErr {
            name: "TOKEN".to_string(),
            trace: trace!(),
        });
        let cases = [
            ("provision", "An error occurred during provisioning."),
            ("reprovision", "An error occurred during reprovisioning."),
        ];
        for (command, text) in cases {
            assert_eq!(
                format!("{text}\n\nError: missing environment variable: TOKEN\n"),
                failure_message(command, &err),
                "{command}"
            );
        }
    }
}
