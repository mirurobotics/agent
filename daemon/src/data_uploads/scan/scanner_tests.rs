// internal crates
use crate::data_uploads::scan::{
    scanner::{Scanner, ScannerArgs, ScannerExt, ScannerImpl, Worker},
    state_fixtures::deployment,
    ScanErr,
};
use crate::models::{FileRule, FileRuleSource};

// external crates
use tokio::sync::mpsc;

// Scanner logic (rules, scanning, snapshots, sinks) is tested against
// ScannerImpl directly in its unit tests. These tests cover the actor:
// the handle, the worker loop, and shutdown.
fn rule(rule_id: &str) -> FileRule {
    FileRule {
        id: rule_id.to_string(),
        source: FileRuleSource {
            glob: "/none/*.mcap".to_string(),
            stability_window_secs: 0,
        },
        ..Default::default()
    }
}

fn rule_ids(rules: &[FileRule]) -> Vec<String> {
    let mut ids: Vec<String> = rules.iter().map(|rule| rule.id.clone()).collect();
    ids.sort();
    ids
}

mod construction {
    use super::*;

    #[tokio::test]
    async fn worker_new_and_scanner_new_round_trip() {
        let (tx, rx) = mpsc::channel(64);
        let scanner_impl = ScannerImpl::new(ScannerArgs::default()).unwrap();
        let worker = Worker::new(scanner_impl, rx);
        let handle = tokio::spawn(worker.run());

        let scanner = Scanner::new(tx);

        assert_eq!(scanner.get_ledger_count().await.unwrap(), 0);

        scanner.shutdown().await.unwrap();
        handle.await.unwrap();
        let err = scanner.get_ledger_count().await.unwrap_err();
        assert!(matches!(err, ScanErr::SendActorMessageErr(_)));
    }
}

mod commands {
    use super::*;

    // Each command reaches the ScannerImpl behind the actor and its result
    // comes back through the handle.
    #[tokio::test]
    async fn commands_reach_scanner_impl() {
        let scanner = Scanner::spawn(64, ScannerArgs::default()).unwrap().handle;

        scanner
            .update_rules(deployment("d"), vec![rule("a"), rule("b")])
            .await
            .unwrap();
        assert_eq!(
            rule_ids(&scanner.get_rules().await.unwrap()),
            vec!["a".to_string(), "b".to_string()]
        );

        scanner.scan().await.unwrap();
        assert_eq!(scanner.get_ledger_count().await.unwrap(), 0);

        scanner.clear_rules().await.unwrap();
        scanner.scan().await.unwrap();
        assert!(scanner.get_rules().await.unwrap().is_empty());
    }

    // An error from ScannerImpl comes back through the handle unchanged.
    #[tokio::test]
    async fn command_error_is_returned_to_caller() {
        let scanner = Scanner::spawn(64, ScannerArgs::default()).unwrap().handle;

        let err = scanner
            .update_rules(deployment("d"), vec![rule("dup"), rule("dup")])
            .await
            .unwrap_err();
        assert!(matches!(err, ScanErr::DuplicateFileRuleID(ref e) if e.file_rule_id == "dup"));
    }
}

mod shutdown {
    use super::*;

    // shutdown stops the actor loop; the task completes and later commands error.
    #[tokio::test]
    async fn shutdown_stops_actor_and_later_commands_error() {
        let scanner_actor = Scanner::spawn(64, ScannerArgs::default()).unwrap();
        let scanner = scanner_actor.handle;

        scanner.shutdown().await.unwrap();
        scanner_actor.worker_task.await.unwrap();

        let err = scanner.scan().await.unwrap_err();
        assert!(matches!(err, ScanErr::SendActorMessageErr(_)));
    }
}
