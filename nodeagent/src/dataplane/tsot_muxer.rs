use std::io::IoSlice;
use std::os::fd::AsRawFd;

use services::common::{Error, Result};
use services::peer_mgr::{TsotConnReq, TsotConnResp, TsotErrCode};
use services::tsot::PodConnect;
use tokio::net::{TcpListener, TcpStream};
use tokio_seqpacket::ancillary::AncillaryMessageWriter;

use super::pod_table::PodTable;

// A monotonically increasing id used to correlate each hand-off; purely
// informational on the shim side for this V1.
static MSG_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

// The nodeagent-side TSOT data-plane entry point. The gateway connects here
// (nodeIp:tsotSvcPort), sends a raw TsotConnReq, and expects a raw TsotConnResp.
// On success the accepted TCP connection's file descriptor is handed to the
// target pod's shim over its seqpacket socket, so the function server can
// serve the gateway's request.
pub struct TsotMuxer {
    listener: TcpListener,
    pod_table: PodTable,
}

impl TsotMuxer {
    pub async fn New(addr: &str, pod_table: PodTable) -> Result<Self> {
        let addr = addr
            .parse::<std::net::SocketAddr>()
            .map_err(|e| Error::CommonError(format!("invalid tsot addr {}: {}", addr, e)))?;
        let listener = TcpListener::bind(addr)
            .await
            .map_err(|e| Error::CommonError(format!("bind tsot {}: {}", addr, e)))?;
        Ok(Self {
            listener,
            pod_table,
        })
    }

    pub async fn Run(&self) -> Result<()> {
        log::info!("tsot muxer listening on {}", self.listener.local_addr()?);
        loop {
            let (stream, peer) = match self.listener.accept().await {
                Ok(x) => x,
                Err(e) => {
                    log::error!("tsot muxer accept error: {}", e);
                    continue;
                }
            };
            let pod_table = self.pod_table.clone();
            tokio::spawn(async move {
                if let Err(e) = handle_conn(stream, pod_table).await {
                    log::warn!("tsot conn from {} failed: {:?}", peer, e);
                }
            });
        }
    }
}

// Mirror image of the gateway's WriteConnReq/ReadConnResp byte loops. Reads a
// raw TsotConnReq, routes to the pod's dataplane socket, and replies with a raw
// TsotConnResp.
async fn handle_conn(stream: TcpStream, pod_table: PodTable) -> Result<()> {
    let req = read_conn_req(&stream).await?;

    let target = pod_table.Lookup(req.dstIp).await;

    // Resolve the pod's registered data-plane socket; reserve-only entries
    // (sock == None) and unknown ips are rejected.
    let sock = match &target {
        Some(handle) => handle.sock.as_ref(),
        None => None,
    };

    let resp = match (&target, sock) {
        (Some(handle), Some(sock)) => {
            let msg_id = MSG_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let fd = stream.as_raw_fd();

            let connect = PodConnect {
                msg_id,
                addr: req.dstIp,
                port: req.dstPort as u32,
            };
            if let Err(e) = send_pod_connect(sock, &connect, fd).await {
                log::warn!(
                    "failed to hand connection to pod {} (ip={}): {:?}",
                    handle.pod_id,
                    req.dstIp,
                    e
                );
                TsotConnResp {
                    errcode: TsotErrCode::Reject as u32,
                }
            } else {
                log::debug!(
                    "routed conn to pod {} ip={} port={} msgId={}",
                    handle.pod_id,
                    req.dstIp,
                    req.dstPort,
                    msg_id
                );
                TsotConnResp {
                    errcode: TsotErrCode::Ok as u32,
                }
            }
        }
        (Some(handle), None) => {
            log::warn!(
                "tsot conn to pod {} (ip={}) rejected: not yet registered",
                handle.pod_id,
                req.dstIp
            );
            TsotConnResp {
                errcode: TsotErrCode::Reject as u32,
            }
        }
        (None, _) => {
            log::warn!("tsot conn rejected: no pod registered for ip {}", req.dstIp);
            TsotConnResp {
                errcode: TsotErrCode::Reject as u32,
            }
        }
    };

    write_conn_resp(&stream, resp).await?;

    // The socket stays alive on the shim side (via the dup'd fd) and on the
    // gateway side (its own fd); dropping our handle only closes our reference.
    drop(stream);
    Ok(())
}

async fn read_conn_req(stream: &TcpStream) -> Result<TsotConnReq> {
    const REQ_SIZE: usize = std::mem::size_of::<TsotConnReq>();
    let mut readBuf = [0u8; REQ_SIZE];
    let mut offset = 0;

    while offset < REQ_SIZE {
        stream.readable().await?;
        let cnt = stream.try_read(&mut readBuf[offset..])?;
        if cnt == 0 {
            return Err(Error::CommonError("tsot conn closed before req read".to_owned()));
        }
        offset += cnt;
    }

    let req = unsafe { *(&readBuf[0] as *const _ as u64 as *const TsotConnReq) };
    Ok(req)
}

async fn write_conn_resp(stream: &TcpStream, resp: TsotConnResp) -> Result<()> {
    const RESP_SIZE: usize = std::mem::size_of::<TsotConnResp>();
    let addr = &resp as *const _ as u64 as *const u8;
    let buf = unsafe { std::slice::from_raw_parts(addr, RESP_SIZE) };
    let mut offset = 0;

    while offset < RESP_SIZE {
        stream.writable().await?;
        let cnt = stream.try_write(&buf[offset..])?;
        offset += cnt;
    }
    Ok(())
}

async fn send_pod_connect(
    sock: &tokio_seqpacket::UnixSeqpacket,
    connect: &PodConnect,
    fd: std::os::fd::RawFd,
) -> Result<()> {
    use prost::Message;
    let mut payload = Vec::new();
    connect.encode(&mut payload).map_err(|e| {
        Error::CommonError(format!("encode PodConnect: {}", e))
    })?;

    let mut ancillary_buf = [0u8; 64];
    let mut ancillary = AncillaryMessageWriter::new(&mut ancillary_buf);
    // SAFETY: `fd` is the raw fd of the accepted, still-open TCP stream; it is
    // valid for the duration of this call. Passing it via SCM_RIGHTS duplicates
    // the underlying socket into the receiver's address space.
    let borrowed = unsafe { std::os::fd::BorrowedFd::borrow_raw(fd) };
    ancillary
        .add_fds(&[borrowed])
        .map_err(|e| Error::CommonError(format!("add_fds: {}", e)))?;

    let bufs = [IoSlice::new(&payload)];
    sock.send_vectored_with_ancillary(&bufs, &mut ancillary)
        .await
        .map_err(|e| Error::CommonError(format!("send PodConnect: {}", e)))?;
    Ok(())
}
