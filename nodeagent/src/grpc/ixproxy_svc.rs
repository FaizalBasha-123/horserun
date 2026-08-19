use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;

use ixshare::common::{Error, Result};
use ixshare::na::ix_proxy_service_server::IxProxyService;
pub use ixshare::na::ix_proxy_service_server::IxProxyServiceServer;
use ixshare::na::{CreatePodSandboxReq, CreatePodSandboxResp, RemovePodSandboxReq, RemovePodSandboxResp};

use crate::dataplane::pod_table::{CniIndex, PodHandle, PodTable};
use crate::runtime::cidr_alloc::CidrAlloc;

// Implements the IxProxyService gRPC surface used by the CRI/CNI deployment
// variant. The Docker-in-Docker path routes function connections through the
// raw TSOT muxer instead, but this service keeps the same virtual-ip
// allocator/table in sync so a pod allocated here is routable.
pub struct IxProxySvc {
    pub cidr_alloc: Arc<Mutex<CidrAlloc>>,
    pub pod_table: PodTable,
    pub pods: Arc<Mutex<HashMap<String, u32>>>,
    pub cni_index: CniIndex,
}

impl IxProxySvc {
    pub fn New(
        cidr_alloc: Arc<Mutex<CidrAlloc>>,
        pod_table: PodTable,
        pods: Arc<Mutex<HashMap<String, u32>>>,
        cni_index: CniIndex,
    ) -> Self {
        Self {
            cidr_alloc,
            pod_table,
            pods,
            cni_index,
        }
    }

    async fn allocate_ip(&self, pod_id: &str, uid: &str) -> Result<u32> {
        let ip = self.cidr_alloc.lock().await.Allocate(pod_id)?;
        self.pods.lock().await.insert(pod_id.to_owned(), ip);
        if !uid.is_empty() {
            self.cni_index.Insert(uid.to_owned(), ip).await;
        }
        self.cni_index.Insert(pod_id.to_owned(), ip).await;
        Ok(ip)
    }

    async fn release_ip(&self, pod_id: &str) -> Result<()> {
        let mut pods = self.pods.lock().await;
        let ip = pods
            .remove(pod_id)
            .ok_or_else(|| Error::CommonError(format!("no ip allocated for pod {}", pod_id)))?;
        self.pod_table.Unregister(ip).await;
        self.cni_index.Remove(pod_id).await;
        self.cidr_alloc.lock().await.Release(ip);
        Ok(())
    }
}

#[tonic::async_trait]
impl IxProxyService for IxProxySvc {
    async fn create_pod_sandbox(
        &self,
        request: tonic::Request<CreatePodSandboxReq>,
    ) -> std::result::Result<tonic::Response<CreatePodSandboxResp>, tonic::Status> {
        let req = request.into_inner();
        let pod_id = if req.id.is_empty() { &req.uid } else { &req.id };
        let uid = req.uid.clone();

        let ip = match self.allocate_ip(pod_id, &uid).await {
            Ok(ip) => ip,
            Err(e) => {
                return Ok(tonic::Response::new(CreatePodSandboxResp {
                    error: format!("{:?}", e),
                    ipaddr: 0,
                }))
            }
        };

        // Reserve the ip in the data-plane table. The pod's shim will later
        // connect and replace this placeholder with its seqpacket socket via
        // PodRegister.
        self.pod_table
            .Register(
                ip,
                PodHandle {
                    sock: None,
                    pod_id: pod_id.clone(),
                },
            )
            .await;

        log::info!("create_pod_sandbox {} ip={}", pod_id, ip);
        Ok(tonic::Response::new(CreatePodSandboxResp {
            error: String::new(),
            ipaddr: ip as i32,
        }))
    }

    async fn remove_pod_sandbox(
        &self,
        request: tonic::Request<RemovePodSandboxReq>,
    ) -> std::result::Result<tonic::Response<RemovePodSandboxResp>, tonic::Status> {
        let req = request.into_inner();
        let pod_id = req.uid;
        match self.release_ip(&pod_id).await {
            Ok(()) => Ok(tonic::Response::new(RemovePodSandboxResp {
                error: String::new(),
            })),
            Err(e) => Ok(tonic::Response::new(RemovePodSandboxResp {
                error: format!("{:?}", e),
            })),
        }
    }
}
