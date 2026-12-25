// internal crates
use crate::provisioning::session::*;
use crate::trace;

#[test]
fn success_message_names_the_command_and_device() {
    let text = "Successfully reprovisioned this device as ";
    assert_eq!(
        format!("\x1b[1;38;2;5;150;105m==> \x1b[0m{text}\x1b[1;38;2;5;150;105mleg\x1b[0m!"),
        success_message("reprovision", "leg")
    );
}

#[test]
fn failure_message_names_the_command_and_error() {
    let err = ProvisionErr::MissingEnvVarErr(MissingEnvVarErr {
        name: "TOKEN".to_string(),
        trace: trace!(),
    });
    assert_eq!(
        "An error occurred during provisioning.\n\nError: missing environment variable: TOKEN\n",
        failure_message("provision", &err)
    );
}
