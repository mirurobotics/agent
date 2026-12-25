// standard crates
use std::fs;
use std::os::unix::net as std_net;

// internal crates
use crate::server::unix::*;
use crate::test_utils::filesys::dirs as test_dirs;

// external crates
use tokio::net::UnixStream;

#[test]
fn systemd_passes_a_socket_for_positive_listen_fds() {
    let cases = [
        (None, false),
        (Some("0"), false),
        (Some("1"), true),
        (Some("2"), true),
    ];
    for (listen_fds, expected) in cases {
        let passed = has_systemd_socket(listen_fds.map(String::from)).unwrap();
        assert_eq!(passed, expected, "{listen_fds:?}");
    }
}

#[test]
fn malformed_listen_fds_is_an_error() {
    let err = has_systemd_socket(Some("one".to_string())).unwrap_err();

    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
}

#[tokio::test]
async fn binds_over_a_stale_socket() {
    let dir = test_dirs::temp("testing").unwrap();
    let socket_file = dir.file("miru.sock");
    drop(std_net::UnixListener::bind(socket_file.path()).unwrap());

    let listener = acquire_unix_socket_listener(&socket_file, None)
        .await
        .unwrap();

    let client = UnixStream::connect(socket_file.path());
    let (client, accepted) = tokio::join!(client, listener.accept());
    client.unwrap();
    accepted.unwrap();
}

#[tokio::test]
async fn adopts_the_systemd_socket() {
    let dir = test_dirs::temp("testing").unwrap();
    let systemd_path = dir.file("systemd.sock");
    let systemd_socket = std_net::UnixListener::bind(systemd_path.path()).unwrap();
    let socket_file = dir.file("miru.sock");
    fs::write(socket_file.path(), "in use").unwrap();

    let listener = acquire_unix_socket_listener(&socket_file, Some(systemd_socket.into()))
        .await
        .unwrap();

    let client = UnixStream::connect(systemd_path.path());
    let (client, accepted) = tokio::join!(client, listener.accept());
    client.unwrap();
    accepted.unwrap();
    assert_eq!(fs::read_to_string(socket_file.path()).unwrap(), "in use");
}

#[tokio::test]
async fn rejects_a_systemd_fd_that_is_not_a_socket() {
    let dir = test_dirs::temp("testing").unwrap();
    let regular_file = fs::File::create(dir.file("regular").path()).unwrap();

    let socket_file = dir.file("miru.sock");
    let result = acquire_unix_socket_listener(&socket_file, Some(regular_file.into())).await;

    assert!(matches!(result, Err(ServerErr::BindUnixSocketErr(_))));
}

#[tokio::test]
async fn reports_an_unbindable_socket() {
    let dir = test_dirs::temp("testing").unwrap();
    let socket_file = dir.subdir("missing").file("miru.sock");

    let result = acquire_unix_socket_listener(&socket_file, None).await;

    assert!(matches!(result, Err(ServerErr::BindUnixSocketErr(_))));
}

#[tokio::test]
async fn reports_a_stale_socket_it_cannot_remove() {
    let dir = test_dirs::temp("testing").unwrap();
    let socket_file = dir.file("miru.sock");
    fs::create_dir(socket_file.path()).unwrap();

    let result = acquire_unix_socket_listener(&socket_file, None).await;

    assert!(matches!(result, Err(ServerErr::FileSysErr(_))));
}
