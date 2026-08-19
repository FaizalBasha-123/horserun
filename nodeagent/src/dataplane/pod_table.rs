use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use tokio_seqpacket::UnixSeqpacket;

// A pod's data-plane endpoint. `sock` is None while the ip is merely reserved
// (e.g. by IxProxyService::create_pod_sandbox) and becomes Some once the pod's
// shim connects and sends a PodRegister over the TSOT seqpacket socket. The
// socket is wrapped in Arc because the muxer may hand multiple connections to
// the same pod concurrently (UnixSeqpacket I/O is safe via shared &self).
#[derive(Clone)]
pub struct PodHandle {
    pub sock: Option<Arc<UnixSeqpacket>>,
    pub pod_id: String,
}

// A secondary index for the CRI/CNI path: maps a pod's sandbox identifier
// (the CRI pod_uid and/or container_id) to its virtual ip. This lets the
// kubelet-invoked CNI plugin query the ip for a sandbox by its CRI ids. It is
// kept in sync with the primary (ip -> handle) table by IxProxyService.
#[derive(Clone, Default)]
pub struct CniIndex {
    inner: Arc<RwLock<HashMap<String, u32>>>,
}

impl CniIndex {
    pub fn New() -> Self {
        Self {
            inner: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn Insert(&self, key: String, ip: u32) {
        self.inner.write().await.insert(key, ip);
    }

    pub async fn Remove(&self, key: &str) {
        self.inner.write().await.remove(key);
    }

    pub async fn Lookup(&self, key: &str) -> Option<u32> {
        self.inner.read().await.get(key).copied()
    }
}

// Maps a pod's virtual ip (host-order u32) to its data-plane endpoint.
// Shared between the TSOT pod-socket acceptor, the TSOT muxer, and the
// IxProxy gRPC service.
#[derive(Clone, Default)]
pub struct PodTable {
    inner: Arc<RwLock<HashMap<u32, PodHandle>>>,
}

impl PodTable {
    pub fn New() -> Self {
        Self {
            inner: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn Register(&self, ip: u32, handle: PodHandle) {
        self.inner.write().await.insert(ip, handle);
    }

    pub async fn Unregister(&self, ip: u32) -> Option<PodHandle> {
        self.inner.write().await.remove(&ip)
    }

    pub async fn Lookup(&self, ip: u32) -> Option<PodHandle> {
        self.inner.read().await.get(&ip).cloned()
    }

    pub async fn Len(&self) -> usize {
        self.inner.read().await.len()
    }
}
