use services::tsot_cni::tsot_cni_service_server::TsotCniService;
pub use services::tsot_cni::tsot_cni_service_server::TsotCniServiceServer;
use services::tsot_cni::{
    GetPodSandboxAddrReq, GetPodSandboxAddrResp, RemovePodSandboxReq, RemovePodSandboxResp,
};

use crate::dataplane::pod_table::{CniIndex, PodTable};

// Implements the TsotCniService surface used by the bare-metal/CRI deployment
// variant, where a real CNI plugin (invoked by kubelet, not by this codebase)
// queries pod -> virtual-ip mappings. The Docker-in-Docker path does not need
// this service; it is kept here for the CRI variant and stays in sync with the
// shared CniIndex populated by ProxyService.
pub struct TsotCniSvc {
    pub cni_index: CniIndex,
    pub pod_table: PodTable,
}

impl TsotCniSvc {
    pub fn New(cni_index: CniIndex, pod_table: PodTable) -> Self {
        Self {
            cni_index,
            pod_table,
        }
    }

    async fn resolve_ip(&self, req: &GetPodSandboxAddrReq) -> Option<u32> {
        // CRI identifiers: pod_uid and container_id are the most stable; the
        // CniIndex was keyed on these at sandbox-creation time.
        if let Some(ip) = self.cni_index.Lookup(&req.pod_uid).await {
            return Some(ip);
        }
        if !req.container_id.is_empty() {
            if let Some(ip) = self.cni_index.Lookup(&req.container_id).await {
                return Some(ip);
            }
        }
        None
    }
}

#[tonic::async_trait]
impl TsotCniService for TsotCniSvc {
    async fn get_pod_sandbox_addr(
        &self,
        request: tonic::Request<GetPodSandboxAddrReq>,
    ) -> std::result::Result<tonic::Response<GetPodSandboxAddrResp>, tonic::Status> {
        let req = request.into_inner();
        match self.resolve_ip(&req).await {
            Some(ip) => Ok(tonic::Response::new(GetPodSandboxAddrResp {
                error: String::new(),
                ip_addr: ip,
            })),
            None => Ok(tonic::Response::new(GetPodSandboxAddrResp {
                error: format!(
                    "no sandbox ip for pod_uid={} container={}",
                    req.pod_uid, req.container_id
                ),
                ip_addr: 0,
            })),
        }
    }

    async fn remove_pod_sandbox(
        &self,
        request: tonic::Request<RemovePodSandboxReq>,
    ) -> std::result::Result<tonic::Response<RemovePodSandboxResp>, tonic::Status> {
        let req = request.into_inner();
        self.cni_index.Remove(&req.pod_uid).await;
        if !req.container_id.is_empty() {
            self.cni_index.Remove(&req.container_id).await;
        }
        Ok(tonic::Response::new(RemovePodSandboxResp {
            error: String::new(),
        }))
    }
}
