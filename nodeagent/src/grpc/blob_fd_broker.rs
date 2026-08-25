use std::collections::HashMap;
use std::io::IoSlice;
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use tokio_seqpacket::UnixSeqpacket;
use tokio_seqpacket::UnixSeqpacketListener;
use tokio_seqpacket::ancillary::AncillaryMessageWriter;

use services::common::{Error, Result};

// How long an un-returned lease is held before the reaper force-closes its
// memfds. Guards against a consumer that connects, receives a lease, and dies
// without sending the matching BlobBlockReturn messages (would otherwise leak
// fds indefinitely).
pub const LEASE_TIMEOUT: Duration = Duration::from_secs(30);

// One block buffer (a memfd) leased out for a single read_file request.
pub struct LeaseBlock {
    pub fd: OwnedFd,
    pub block_idx: u64,
    pub offset: i64,
    pub data_size: u64,
    pub returned: bool,
}

struct LeaseEntry {
    created: Instant,
    blocks: Vec<LeaseBlock>,
    returned: usize,
}

#[derive(Default)]
pub(crate) struct BrokerState {
    // rkey (a fresh correlation token, e.g. uuid v4) -> lease.
    leases: HashMap<Vec<u8>, LeaseEntry>,
}

// The BlobService fd broker. It owns the memfds backing each block of a
// read_file response and hands them to the consumer (a genuinely separate
// process) over a Unix seqpacket socket via SCM_RIGHTS, so the consumer can
// mmap them in its own address space. `rkey` is a correlation token, NOT a
// memory key; `svc_addr` in BlobReadFileResp carries this socket's path.
//
// This reuses the exact FD-passing mechanism already proven in
// dataplane/tsot_muxer.rs (SCM_RIGHTS over tokio_seqpacket).
//
// The broker handle is shareable (Arc) and is what BlobSvc holds to register
// leases and mark blocks returned. `New` also returns the bound listener, which
// is handed to `run_acceptor` (the long-lived accept loop) in the caller.
pub struct BlobFdBroker {
    state: Arc<Mutex<BrokerState>>,
    sock_path: String,
}

impl BlobFdBroker {
    pub async fn New(sock_path: &str) -> Result<(Arc<BlobFdBroker>, UnixSeqpacketListener)> {
        if std::path::Path::new(sock_path).exists() {
            let _ = std::fs::remove_file(sock_path);
        }
        let listener = UnixSeqpacketListener::bind(sock_path)
            .map_err(|e| Error::CommonError(format!("bind blob fd broker {}: {}", sock_path, e)))?;
        let broker = Arc::new(BlobFdBroker {
            state: Arc::new(Mutex::new(BrokerState::default())),
            sock_path: sock_path.to_owned(),
        });
        Ok((broker, listener))
    }

    pub fn sock_path(&self) -> &str {
        &self.sock_path
    }

    pub(crate) fn state(&self) -> Arc<Mutex<BrokerState>> {
        self.state.clone()
    }

    // Register a lease (a set of block memfds) keyed by a fresh rkey. The fds
    // are owned here until every block is returned or the lease is reaped.
    pub async fn RegisterLease(&self, rkey: Vec<u8>, blocks: Vec<LeaseBlock>) {
        let mut state = self.state.lock().await;
        state.leases.insert(
            rkey,
            LeaseEntry {
                created: Instant::now(),
                blocks,
                returned: 0,
            },
        );
    }

    // Called by the read_file drain task when a BlobBlockReturn arrives. When
    // the last outstanding block is returned, the lease (and its memfds) is
    // dropped.
    pub async fn MarkReturned(&self, rkey: &[u8], block_idx: u64) {
        let mut state = self.state.lock().await;
        if let Some(lease) = state.leases.get_mut(rkey) {
            let mut found = false;
            for b in lease.blocks.iter_mut() {
                if b.block_idx == block_idx && !b.returned {
                    b.returned = true;
                    found = true;
                    break;
                }
            }
            if found {
                lease.returned += 1;
                if lease.returned >= lease.blocks.len() {
                    state.leases.remove(rkey);
                }
            }
        }
    }
}

// The long-lived accept loop. Owns the bound listener (accept needs &mut) and
// runs a background reaper that force-closes leases after LEASE_TIMEOUT.
pub(crate) async fn run_acceptor(
    mut listener: UnixSeqpacketListener,
    state: Arc<Mutex<BrokerState>>,
) -> Result<()> {
    let reaper_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(LEASE_TIMEOUT);
        loop {
            interval.tick().await;
            let now = Instant::now();
            let mut state = reaper_state.lock().await;
            state
                .leases
                .retain(|_rkey, lease| now.duration_since(lease.created) < LEASE_TIMEOUT);
        }
    });

    loop {
        let sock = match listener.accept().await {
            Ok(s) => s,
            Err(e) => {
                log::error!("blob fd broker accept error: {}", e);
                continue;
            }
        };
        let state = state.clone();
        tokio::spawn(async move {
            if let Err(e) = handle_handoff(sock, state).await {
                log::warn!("blob fd broker handoff failed: {:?}", e);
            }
        });
    }
}

// One connection = one rkey lookup = one fd handoff. The client sends the rkey
// as a single datagram; the broker replies with the block metadata and attaches
// one memfd (SCM_RIGHTS) per block, in order.
async fn handle_handoff(sock: UnixSeqpacket, state: Arc<Mutex<BrokerState>>) -> Result<()> {
    let mut rkey_buf = [0u8; 64];
    let n = sock
        .recv(&mut rkey_buf)
        .await
        .map_err(|e| Error::CommonError(format!("recv rkey: {}", e)))?;
    let rkey = rkey_buf[..n].to_vec();

    let blocks = {
        let state = state.lock().await;
        match state.leases.get(&rkey) {
            Some(lease) => {
                let mut blocks = Vec::with_capacity(lease.blocks.len());
                for b in &lease.blocks {
                    blocks.push((b.block_idx, b.offset, b.data_size, b.fd.as_raw_fd()));
                }
                blocks
            }
            None => {
                return Err(Error::CommonError(format!(
                    "no blob lease for rkey ({} bytes)",
                    rkey.len()
                )));
            }
        }
    };

    // Encode block metadata: [u32 count][count * (u64 idx, i64 offset, u64 size)].
    let mut payload = Vec::with_capacity(4 + blocks.len() * 24);
    payload.extend_from_slice(&(blocks.len() as u32).to_le_bytes());
    for (idx, offset, size, _fd) in &blocks {
        payload.extend_from_slice(&idx.to_le_bytes());
        payload.extend_from_slice(&offset.to_le_bytes());
        payload.extend_from_slice(&size.to_le_bytes());
    }

    let mut ancillary_buf = [0u8; 4096];
    let mut ancillary = AncillaryMessageWriter::new(&mut ancillary_buf);
    for (_, _, _, raw_fd) in &blocks {
        // SAFETY: each raw_fd is the live memfd held by the broker's lease for
        // the duration of this call; SCM_RIGHTS duplicates it into the consumer.
        let borrowed = unsafe { std::os::fd::BorrowedFd::borrow_raw(*raw_fd) };
        ancillary
            .add_fds(&[borrowed])
            .map_err(|e| Error::CommonError(format!("add_fd: {}", e)))?;
    }

    let bufs = [IoSlice::new(&payload)];
    sock.send_vectored_with_ancillary(&bufs, &mut ancillary)
        .await
        .map_err(|e| Error::CommonError(format!("send block fds: {}", e)))?;

    Ok(())
}
