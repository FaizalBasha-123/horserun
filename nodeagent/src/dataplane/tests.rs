#![allow(dead_code)]

use std::collections::HashMap;
use std::os::fd::IntoRawFd;
use std::os::unix::io::FromRawFd;
use std::sync::Arc;
use tokio::sync::{Mutex, Notify};

use services::peer_mgr::TsotConnReq;
use services::tsot::PodRegister;
use prost::Message;
use tokio_seqpacket::UnixSeqpacket;

use crate::dataplane;

fn tsot_conn_req_bytes(dst_ip: u32, dst_port: u16) -> Vec<u8> {
    let req = TsotConnReq {
        podNamespace: [0; 64],
        dstIp: dst_ip,
        dstPort: dst_port,
        srcIp: 0x01020304,
        srcPort: 123,
    };
    const REQ_SIZE: usize = std::mem::size_of::<TsotConnReq>();
    let addr = &req as *const _ as u64 as *const u8;
    let buf = unsafe { std::slice::from_raw_parts(addr, REQ_SIZE) };
    buf.to_vec()
}

fn tsot_conn_resp_ok() -> Vec<u8> {
    // TsotConnResp { errcode: u32 } with #[repr(C)] -> 4 bytes, ok=0.
    vec![0u8, 0, 0, 0]
}

fn tsot_conn_resp_reject() -> Vec<u8> {
    // errcode = Reject (1)
    vec![1u8, 0, 0, 0]
}

#[tokio::test(flavor = "multi_thread")]
async fn test_dataplane_fd_handoff() {
    // ---- build nodeagent-side components ----
    let pod_table = dataplane::pod_table::PodTable::New();
    let pods: Arc<Mutex<HashMap<String, u32>>> = Arc::new(Mutex::new(HashMap::new()));
    let pod_ip: u32 = 0x0A010301; // 10.1.3.1
    pods.lock().await.insert("testpod".to_owned(), pod_ip);

    let sock_path = std::env::temp_dir()
        .join(format!("horserun-test-{}.sock", std::process::id()));
    let sock_path = sock_path.to_str().unwrap().to_owned();
    let mut pod_socket =
        dataplane::tsot_pod_socket::TsotPodSocket::New(&sock_path, pod_table.clone(), pods.clone())
            .await
            .unwrap();
    let pod_socket_task = tokio::spawn(async move {
        let _ = pod_socket.Run().await;
    });

    // Pick a free tcp port for the muxer.
    let probe = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mux_port = probe.local_addr().unwrap().port();
    drop(probe);

    let muxer = dataplane::tsot_muxer::TsotMuxer::New(
        &format!("127.0.0.1:{}", mux_port),
        pod_table.clone(),
    )
    .await
    .unwrap();
    let muxer_task = tokio::spawn(async move {
        let _ = muxer.Run().await;
    });

    // ---- fake pod shim: register, then wait for a handed-off connection ----
    let registered = Arc::new(Notify::new());
    let got_conn = Arc::new(Notify::new());
    let got_conn2 = got_conn.clone();
    let registered2 = registered.clone();
    let sock_path2 = sock_path.clone();
    let pod_ip2 = pod_ip;

    let shim_task = tokio::spawn(async move {
        let sock = UnixSeqpacket::connect(&sock_path2).await.unwrap();
        let mut reg = Vec::new();
        PodRegister {
            pod_id: "testpod".to_owned(),
        }
        .encode(&mut reg)
        .unwrap();
        sock.send(&reg).await.unwrap();

        registered2.notify_waiters();

        // Recv PodConnect + ancillary fd.
        let mut data_buf = [0u8; 1024];
        let mut anc_buf = [0u8; 128];
        let mut bufs = [std::io::IoSliceMut::new(&mut data_buf)];
        let (n, ancillary) = sock
            .recv_vectored_with_ancillary(&mut bufs, &mut anc_buf)
            .await
            .unwrap();
        assert!(n > 0, "expected a PodConnect payload");
        assert!(!ancillary.is_truncated(), "ancillary must not be truncated");

        // Extract the handed-off fd, transferring ownership out of the OwnedFd.
        let mut fd = None;
        for msg in ancillary.into_messages() {
            if let tokio_seqpacket::ancillary::OwnedAncillaryMessage::FileDescriptors(fds) = msg {
                if let Some(owned) = fds.into_iter().next() {
                    fd = Some(owned.into_raw_fd());
                    break;
                }
            }
        }
        let fd = fd.expect("expected an ScmRights fd in PodConnect");

        // Wrap the fd as a TcpStream (we own it via OwnedFd now).
        let std_stream = unsafe { std::net::TcpStream::from_raw_fd(fd) };
        std_stream.set_nonblocking(true).unwrap();
        let stream = tokio::net::TcpStream::from_std(std_stream).unwrap();
        let mut buf = [0u8; 64];
        stream.readable().await.unwrap();
        let read = stream.try_read(&mut buf).unwrap();
        assert!(read > 0, "expected bytes on the handed-off connection");
        assert_eq!(&buf[..read], b"hello-from-gateway");
        got_conn2.notify_waiters();
    });

    // ---- fake gateway ----
    registered.notified().await; // wait until the pod has registered
    let gw = tokio::net::TcpStream::connect(("127.0.0.1", mux_port))
        .await
        .unwrap();

    // Send raw TsotConnReq targeting the registered pod.
    let req = tsot_conn_req_bytes(pod_ip2, 9000);
    gw.writable().await.unwrap();
    gw.try_write(&req).unwrap();

    // Read raw TsotConnResp (4 bytes, ok=0).
    let mut resp_buf = [0u8; 4];
    let mut off = 0;
    while off < 4 {
        gw.readable().await.unwrap();
        match gw.try_read(&mut resp_buf[off..]) {
            Ok(0) => panic!("gateway connection closed early"),
            Ok(c) => off += c,
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(e) => panic!("read resp: {}", e),
        }
    }
    assert_eq!(&resp_buf[..], &tsot_conn_resp_ok()[..], "expected Ok response");

    // Now send payload bytes; they must be echoed to the handed-off fd.
    gw.writable().await.unwrap();
    gw.try_write(b"hello-from-gateway").unwrap();

    // Wait for the shim to confirm receipt.
    tokio::time::timeout(std::time::Duration::from_secs(5), got_conn.notified())
        .await
        .expect("shim did not receive the handed-off bytes in time");

    pod_socket_task.abort();
    muxer_task.abort();
    shim_task.abort();
    let _ = std::fs::remove_file(&sock_path);
}

#[tokio::test(flavor = "multi_thread")]
async fn test_dataplane_rejects_unknown_pod() {
    let pod_table = dataplane::pod_table::PodTable::New();
    let pods: Arc<Mutex<HashMap<String, u32>>> = Arc::new(Mutex::new(HashMap::new()));

    let sock_path = std::env::temp_dir()
        .join(format!("horserun-test-reject-{}.sock", std::process::id()));
    let sock_path = sock_path.to_str().unwrap().to_owned();
    let mut pod_socket =
        dataplane::tsot_pod_socket::TsotPodSocket::New(&sock_path, pod_table.clone(), pods.clone())
            .await
            .unwrap();
    let pod_socket_task = tokio::spawn(async move {
        let _ = pod_socket.Run().await;
    });

    let probe = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mux_port = probe.local_addr().unwrap().port();
    drop(probe);
    let muxer = dataplane::tsot_muxer::TsotMuxer::New(
        &format!("127.0.0.1:{}", mux_port),
        pod_table.clone(),
    )
    .await
    .unwrap();
    let muxer_task = tokio::spawn(async move {
        let _ = muxer.Run().await;
    });

    // Gateway targets an ip no pod is registered for -> expect Reject.
    let gw = tokio::net::TcpStream::connect(("127.0.0.1", mux_port))
        .await
        .unwrap();
    let req = tsot_conn_req_bytes(0x0A0A0A0A, 9000); // not in pod table
    gw.writable().await.unwrap();
    gw.try_write(&req).unwrap();

    let mut resp_buf = [0u8; 4];
    let mut off = 0;
    while off < 4 {
        gw.readable().await.unwrap();
        match gw.try_read(&mut resp_buf[off..]) {
            Ok(0) => panic!("gateway connection closed early"),
            Ok(c) => off += c,
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(e) => panic!("read resp: {}", e),
        }
    }
    assert_eq!(&resp_buf[..], &tsot_conn_resp_reject()[..], "expected Reject");

    pod_socket_task.abort();
    muxer_task.abort();
    let _ = std::fs::remove_file(&sock_path);
}

#[tokio::test(flavor = "multi_thread")]
async fn test_cni_index_lookup() {
    // The CRI/CNI index maps a pod's CRI sandbox ids to its virtual ip.
    use crate::dataplane::pod_table::CniIndex;
    let idx = CniIndex::New();
    let ip: u32 = 0x0A010301;
    idx.Insert("sandbox-uid-1".to_owned(), ip).await;
    idx.Insert("container-abc".to_owned(), ip).await;

    assert_eq!(idx.Lookup("sandbox-uid-1").await, Some(ip));
    assert_eq!(idx.Lookup("container-abc").await, Some(ip));
    assert_eq!(idx.Lookup("missing").await, None);

    idx.Remove("sandbox-uid-1").await;
    assert_eq!(idx.Lookup("sandbox-uid-1").await, None);
    assert_eq!(idx.Lookup("container-abc").await, Some(ip));
}
