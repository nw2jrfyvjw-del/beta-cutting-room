//! fix16c (C16-38): the `serve` help and the refusal to listen on the network without protection name per-person
//! sign-in as well as the token. The server listens on the network with BETA_JOB_USERS and no token.
use super::{Args, validate_access};
use clap::{Args as _, Command};

#[test]
fn bind_help_names_sign_in_and_token() {
    let command = Args::augment_args(Command::new("serve"));
    let bind = command
        .get_arguments()
        .find(|a| a.get_id() == "bind")
        .expect("--bind");
    let help = bind.get_help().expect("help").to_string();
    assert!(help.contains("BETA_JOB_USERS"), "{help}");
    assert!(help.contains("token"), "{help}");
    assert!(!help.contains("require an access token"), "{help}");
}

#[test]
fn network_refusal_names_sign_in_and_token() {
    let error = validate_access("192.0.2.10".parse().unwrap(), None)
        .unwrap_err()
        .to_string();
    assert!(error.contains("BETA_JOB_USERS"), "{error}");
    assert!(error.contains("BETA_TOKEN"), "{error}");
}
