// standard crates
use std::fs;
use std::os::fd::IntoRawFd;
use std::os::unix::net as std_net;

// internal crates
use crate::server::unix::*;
use crate::test_utils::filesys::dirs as test_dirs;

// external crates
use tokio::net::UnixStream;

const NO_FD: RawFd = -1;

#[tokio::test]
async fn binds_its_own_socket_without_systemd_fds() {
    for listen_fds in [None, Some("0".to_string())] {
        let dir = test_dirs::temp("testing").unwrap();
        let socket_file = dir.file("miru.sock");
        fs::write(socket_file.path(), "stale").unwrap();

        let listener = acquire_unix_socket_listener(&socket_file, listen_fds, NO_FD)
            .await
            .unwrap();

        let client = UnixStream::connect(socket_file.path());
        let (client, accepted) = tokio::join!(client, listener.accept());
        client.unwrap();
        accepted.unwrap();
    }
}

#[tokio::test]
async fn adopts_the_systemd_listener() {
    let dir = test_dirs::temp("testing").unwrap();
    let systemd_socket = dir.file("systemd.sock");
    let systemd_listener = std_net::UnixListener::bind(systemd_socket.path()).unwrap();
    let socket_file = dir.file("miru.sock");

    let listener = acquire_unix_socket_listener(
        &socket_file,
        Some("1".to_string()),
        systemd_listener.into_raw_fd(),
    )
    .await
    .unwrap();

    let client = UnixStream::connect(systemd_socket.path());
    let (client, accepted) = tokio::join!(client, listener.accept());
    client.unwrap();
    accepted.unwrap();
    assert!(!socket_file.path().exists());
}

#[tokio::test]
async fn rejects_a_systemd_fd_that_is_not_a_socket() {
    let dir = test_dirs::temp("testing").unwrap();
    let regular_file = fs::File::create(dir.file("regular").path()).unwrap();

    let result = acquire_unix_socket_listener(
        &dir.file("miru.sock"),
        Some("1".to_string()),
        regular_file.into_raw_fd(),
    )
    .await;

    assert!(matches!(result, Err(ServerErr::BindUnixSocketErr(_))));
}

#[tokio::test]
async fn rejects_malformed_listen_fds() {
    let dir = test_dirs::temp("testing").unwrap();
    let listen_fds = Some("one".to_string());

    let result = acquire_unix_socket_listener(&dir.file("miru.sock"), listen_fds, NO_FD).await;

    let Err(ServerErr::BindUnixSocketErr(err)) = result else {
        panic!("expected BindUnixSocketErr, got {result:?}");
    };
    assert_eq!(err.source.kind(), std::io::ErrorKind::InvalidData);
}

#[tokio::test]
async fn reports_an_unbindable_socket() {
    let dir = test_dirs::temp("testing").unwrap();
    let missing_dir = dir.subdir("missing");

    let result = acquire_unix_socket_listener(&missing_dir.file("miru.sock"), None, NO_FD).await;

    assert!(matches!(result, Err(ServerErr::BindUnixSocketErr(_))));
}

#[tokio::test]
async fn reports_a_stale_socket_it_cannot_remove() {
    let dir = test_dirs::temp("testing").unwrap();
    let socket_file = dir.file("miru.sock");
    fs::create_dir(socket_file.path()).unwrap();

    let result = acquire_unix_socket_listener(&socket_file, None, NO_FD).await;

    assert!(matches!(result, Err(ServerErr::FileSysErr(_))));
}
