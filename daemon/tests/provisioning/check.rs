// internal crates
use crate::test_utils::{
    filesys::{dirs as test_dirs, files as test_files},
    layout::TempLayout,
};
use miru_daemon::disk::{DiskErr, Layout};
use miru_daemon::errors::Trace;
use miru_daemon::filesys::errors::{FileSysErr, PathExistenceErr};
use miru_daemon::filesys::{Dir, PathExt};
use miru_daemon::provisioning::check::{
    self, Report, EXIT_ERROR, EXIT_NOT_PROVISIONED, EXIT_PROVISIONED,
};

pub mod run {
    use super::*;

    #[tokio::test]
    async fn returns_the_reports_exit_code() {
        let empty = TempLayout::empty("testing");
        let provisioned = TempLayout::with_auth_dir("testing").await;
        let auth = provisioned.layout.auth();
        test_files::seed(&auth.private_key(), "private").await;
        test_files::seed(&auth.public_key(), "public").await;
        let invalid = Layout::new(Dir::new("invalid\0path"));

        assert_eq!(EXIT_NOT_PROVISIONED, check::run(&empty.layout));
        assert_eq!(EXIT_PROVISIONED, check::run(&provisioned.layout));
        assert_eq!(EXIT_ERROR, check::run(&invalid));
    }
}

pub mod reports {
    use super::*;

    #[tokio::test]
    async fn not_provisioned() {
        let TempLayout { layout, _tmp } = TempLayout::empty("testing");

        let report = check::check(&layout);

        assert!(matches!(report, Report::NotProvisioned));
        assert_eq!(EXIT_NOT_PROVISIONED, report.exit_code());
        assert_eq!(Some("not provisioned"), report.stdout_line());
        assert!(report.stderr_line().is_none());
    }

    #[tokio::test]
    async fn is_provisioned() {
        let TempLayout { layout, _tmp } = TempLayout::with_auth_dir("testing").await;
        let auth = layout.auth();
        test_files::seed(&auth.private_key(), "private").await;
        test_files::seed(&auth.public_key(), "public").await;

        let report = check::check(&layout);

        assert!(matches!(report, Report::Provisioned));
        assert_eq!(EXIT_PROVISIONED, report.exit_code());
        assert_eq!(Some("provisioned"), report.stdout_line());
        assert!(report.stderr_line().is_none());
    }

    #[test]
    fn undeterminable_reports_error_on_stderr_only() {
        let tmp = test_dirs::temp("miru-auth").unwrap();
        let report = Report::Undeterminable(DiskErr::FileSysErr(FileSysErr::PathExistenceErr(
            PathExistenceErr {
                path: tmp.file("private_key.pem").path().clone(),
                source: Box::new(std::io::Error::from(std::io::ErrorKind::PermissionDenied)),
                trace: Box::new(Trace {
                    file: file!(),
                    line: line!(),
                    backtrace: std::backtrace::Backtrace::disabled(),
                }),
            },
        )));

        assert_eq!(EXIT_ERROR, report.exit_code());
        assert!(
            report.stdout_line().is_none(),
            "stdout must stay clean in the error case"
        );
        let stderr = report
            .stderr_line()
            .expect("error case must explain itself");
        assert!(stderr.starts_with("miru-agent: "), "got {stderr}");
    }

    #[test]
    fn invalid_auth_path_is_undeterminable() {
        let report = check::check(&Layout::new(Dir::new("invalid\0path")));

        assert!(
            matches!(report, Report::Undeterminable(_)),
            "expected Undeterminable, got {report:?}"
        );
        assert_eq!(EXIT_ERROR, report.exit_code());
        assert!(
            report.stdout_line().is_none(),
            "stdout must stay clean in the error case"
        );
        let stderr = report
            .stderr_line()
            .expect("error case must explain itself");
        assert!(!stderr.is_empty());
    }
}
