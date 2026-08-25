use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;

use services::common::{Error, Result};
use services::tsot::{PodConnect, PodRegister};
use prost::Message;
use tokio_seqpacket::UnixSeqpacket;
use tokio_seqpacket::UnixSeqpacketListener;

use super::pod_table::{PodHandle, PodTable};

// The nodeagent-side seqpacket acceptor. It binds the per-pod TSOT socket path
// (tsotSocketPath) and waits for each function pod's shim to connect and send a
// PodRegister. Once registered, the pod's ip is mapped to the connected
// seqpacket socket in the shared PodTable so the muxer can pass function
// connections (as file descriptors) to it.
pub struct TsotPodSocket {
    listener: UnixSeqpacketListener,
    pod_table: PodTable,
    // pod id -> virtual ip (host-order u32), owned by NodeAgentSvc.
    pods: Arc<Mutex<HashMap<String, u32>>>,
    sock_path: String,
}

impl TsotPodSocket {
    pub async fn New(
        sock_path: &str,
        pod_table: PodTable,
        pods: Arc<Mutex<HashMap<String, u32>>>,
    ) -> Result<Self> {
        // Remove a stale socket file left by a previous crash.
        if std::path::Path::new(sock_path).exists() {
            let _ = std::fs::remove_file(sock_path);
        }
        let listener = UnixSeqpacketListener::bind(sock_path)
            .map_err(|e| Error::CommonError(format!("bind tsot socket {}: {}", sock_path, e)))?;
        Ok(Self {
            listener,
            pod_table,
            pods,
            sock_path: sock_path.to_owned(),
        })
    }

    pub async fn Run(&mut self) -> Result<()> {
        log::info!(
            "tsot pod socket accepting on {}",
            self.sock_path
        );
        loop {
            let sock = match self.listener.accept().await {
                Ok(s) => s,
                Err(e) => {
                    log::error!("tsot pod socket accept error: {}", e);
                    continue;
                }
            };
            let pod_table = self.pod_table.clone();
            let pods = self.pods.clone();
            tokio::spawn(async move {
                if let Err(e) = handle_pod_connection(sock, pod_table, pods).await {
                    log::warn!("tsot pod registration failed: {:?}", e);
                }
            });
        }
    }
}

async fn handle_pod_connection(
    sock: UnixSeqpacket,
    pod_table: PodTable,
    pods: Arc<Mutex<HashMap<String, u32>>>,
) -> Result<()> {
    // Receive one PodRegister datagram. PodRegister is tiny, well under a disk
    // page, so a single recv with a generous buffer is sufficient. Seqpacket
    // preserves datagram boundaries, so one datagram == one proto message.
    let mut buf = [0u8; 4096];
    let n = sock
        .recv(&mut buf)
        .await
        .map_err(|e| Error::CommonError(format!("recv PodRegister: {}", e)))?;
    let register = PodRegister::decode(&buf[..n])
        .map_err(|e| Error::CommonError(format!("decode PodRegister: {}", e)))?;

    let ip = {
        let pods = pods.lock().await;
        match pods.get(&register.pod_id) {
            Some(ip) => *ip,
            None => {
                return Err(Error::CommonError(format!(
                    "no ip allocated for pod {}",
                    register.pod_id
                )));
            }
        }
    };

    let handle = PodHandle {
        sock: Some(Arc::new(sock)),
        pod_id: register.pod_id.clone(),
    };
    pod_table.Register(ip, handle).await;
    log::info!(
        "registered pod dataplane: {} ip={} (total={})",
        register.pod_id,
        ip,
        pod_table.Len().await
    );
    Ok(())
}

// Re-exported so the muxer can build PodConnect messages with the same framing
// helpers used here.
#[allow(dead_code)]
pub fn build_pod_connect(msg_id: u64, addr: u32, port: u32) -> Vec<u8> {
    use prost::Message;
    let mut buf = Vec::new();
    PodConnect {
        msg_id,
        addr,
        port,
    }
    .encode(&mut buf)
    .expect("encode PodConnect");
    buf
}
