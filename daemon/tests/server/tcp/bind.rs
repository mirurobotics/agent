// internal crates
use super::*;

#[tokio::test]
async fn binds_ipv4_loopback_with_os_assigned_port() {
    let (listener, port) = tcp::bind(0).await.unwrap();
    let addr = listener.local_addr().unwrap();
    assert_eq!(addr.ip(), Ipv4Addr::LOCALHOST);
    assert_eq!(addr.port(), port);
    assert_ne!(port, 0);
}

#[tokio::test]
async fn binds_requested_port() {
    for _ in 0..8 {
        let (probe, port) = tcp::bind(0).await.unwrap();
        drop(probe);

        let Ok((listener, bound)) = tcp::bind(port).await else {
            continue;
        };
        assert_eq!(bound, port);
        assert_eq!(listener.local_addr().unwrap().port(), port);
        return;
    }
    panic!("could not rebind a port this process just released");
}

#[tokio::test]
async fn errors_when_port_in_use() {
    let (_taken, port) = tcp::bind(0).await.unwrap();

    let err = tcp::bind(port).await.expect_err("port is already bound");
    assert!(matches!(err, ServerErr::BindTcpListenerErr(_)));
    assert!(err.to_string().contains(&format!("127.0.0.1:{port}")));
}
