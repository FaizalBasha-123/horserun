use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;

use services::common::{Error, Result};
use services::na::node_agent_service_server::NodeAgentService;
use services::na::{
    CreateFuncPodReq, CreateFuncPodResp, CreatePodType, ReadPodLogReq, ReadPodLogResp,
    RemoveSnapshotReq, RemoveSnapshotResp, ResumePodReq, ResumePodResp, TerminatePodReq,
    TerminatePodResp,
};

use horserunlib::obj_mgr::func_mgr::FuncSpec;
use horserunlib::resource::{NodeResources, Resources};

use crate::dataplane::pod_table::PodTable;
use crate::pod_reporter::PodReporter;
use crate::runtime::cidr_alloc::CidrAlloc;
use crate::runtime::docker::DockerRuntime;
use crate::runtime::gpu_checkpoint::GpuCheckpoint;

pub struct NodeAgentSvc {
    pub docker: DockerRuntime,
    pub cidr_alloc: Arc<Mutex<CidrAlloc>>,
    pub pods: Arc<Mutex<HashMap<String, u32>>>, // pod id -> allocated virtual ip
    pub pod_table: PodTable,
    pub pod_reporter: Arc<PodReporter>,
    pub gpu_checkpoint: GpuCheckpoint,
}

impl NodeAgentSvc {
    pub fn New(
        docker: DockerRuntime,
        cidr_alloc: Arc<Mutex<CidrAlloc>>,
        pod_reporter: PodReporter,
        snapshot_dir: &str,
        pod_table: PodTable,
    ) -> Self {
        Self {
            docker,
            cidr_alloc,
            pods: Arc::new(Mutex::new(HashMap::new())),
            pod_table,
            pod_reporter: Arc::new(pod_reporter),
            gpu_checkpoint: GpuCheckpoint::New(snapshot_dir),
        }
    }

    fn deserialize_funcspec(raw: &str) -> Result<FuncSpec> {
        serde_json::from_str::<FuncSpec>(raw)
            .map_err(|e| Error::CommonError(format!("invalid funcspec: {}", e)))
    }

    fn deserialize_alloc(raw: &str) -> Result<NodeResources> {
        serde_json::from_str::<NodeResources>(raw)
            .map_err(|e| Error::CommonError(format!("invalid alloc_resources: {}", e)))
    }

    fn deserialize_quota(raw: &str) -> Result<Resources> {
        serde_json::from_str::<Resources>(raw)
            .map_err(|e| Error::CommonError(format!("invalid resource_quota: {}", e)))
    }

    async fn terminate_pod_inner(&self, req: &TerminatePodReq) -> Result<()> {        let id = req.id.clone();
        let _ = self.docker.StopPod(&id).await;
        let _ = self.docker.RemovePod(&id).await;
        if let Some(ip) = self.pods.lock().await.remove(&id) {
            // Release the data-plane entry too, so the muxer no longer routes
            // connections to a dead pod's socket and the IP can be reused.
            self.pod_table.Unregister(ip).await;
            self.cidr_alloc.lock().await.Release(ip);
        }
        let _ = self.pod_reporter.ReportPodTerminated(req).await;
        Ok(())
    }

    pub async fn ReconcileRunningPods(&self) -> Result<()> {
        let running = self.docker.ListRunningPods().await?;
        if running.is_empty() {
            return Ok(());
        }
        let mut pods = self.pods.lock().await;
        let mut cidr = self.cidr_alloc.lock().await;
        let mut count = 0usize;
        for (id, ip) in running {
            // Skip pods already tracked from a live in-process create.
            if pods.contains_key(&id) {
                continue;
            }
            // Re-mark the container's label IP as allocated (exactly this ip, so
            // the allocator and the pods map stay in sync), and restore the
            // id -> ip mapping so terminate/release still work after restart.
            if let Err(e) = cidr.Reserve(ip, &id) {
                log::warn!(
                    "reconcile pod {} ip={} not reservable (skipping): {:?}",
                    id,
                    ip,
                    e
                );
                continue;
            }
            pods.insert(id.clone(), ip);
            count += 1;
            log::info!("reconciled running pod {} ip={}", id, ip);
        }
        log::info!("startup reconciliation: restored {} running pods", count);
        Ok(())
    }

    // Handles CreatePodType::Snapshot: checkpoint an already-running Normal pod,
    // measure its SnapshotInfo, and publish a `snapshot` object so the scheduler
    // records it (via etcd informer delta) and can later restore it.
    async fn handle_snapshot(
        &self,
        req: &CreateFuncPodReq,
        alloc: &NodeResources,
    ) -> std::result::Result<tonic::Response<CreateFuncPodResp>, tonic::Status> {
        let funckey = format!("{}/{}/{}/{}", req.tenant, req.namespace, req.funcname, req.fprevision);

        // Duplicate-snapshot detection: the scheduler matches this exact error
        // prefix and issues a cleanup message.
        if self.gpu_checkpoint.SnapshotExists(&funckey) {
            return Ok(tonic::Response::new(CreateFuncPodResp {
                error: format!("DUPLICATE_SNAPSHOT: snapshot already exists for {}", funckey),
                ipaddress: 0,
            }));
        }

        let pid = match self.docker.GetContainerPid(&req.id).await {
            Ok(pid) => pid,
            Err(e) => {
                return Ok(tonic::Response::new(CreateFuncPodResp {
                    error: format!("{:?}", e),
                    ipaddress: 0,
                }))
            }
        };

        let gpu_indices: Vec<i32> = alloc.gpus.map.keys().copied().collect();

        // The container image is recorded on the snapshot (B4) so the scheduler
        // knows which image a restored pod must launch.
        let spec = match Self::deserialize_funcspec(&req.funcspec) {
            Ok(s) => s,
            Err(e) => {
                return Ok(tonic::Response::new(CreateFuncPodResp {
                    error: format!("{:?}", e),
                    ipaddress: 0,
                }))
            }
        };

        let handle = match self
            .gpu_checkpoint
            .Snapshot(pid, &gpu_indices, &funckey, &spec.image)
            .await
        {
            Ok(h) => h,
            Err(e) => {
                return Ok(tonic::Response::new(CreateFuncPodResp {
                    error: format!("{:?}", e),
                    ipaddress: 0,
                }))
            }
        };

        log::info!(
            "snapshotted pod {} pid={} dir={} checkpointSize={}",
            req.id,
            pid,
            handle.snapshot_dir,
            handle.info.processCheckpointSize
        );

        if let Err(e) = self
            .pod_reporter
            .ReportSnapshot(
                &req.tenant,
                &req.namespace,
                &req.funcname,
                req.fprevision,
                &req.id,
                &handle.info,
            )
            .await
        {
            log::error!(
                "failed to report snapshot {} (rolling back checkpoint): {:?}",
                req.id,
                e
            );
            let _ = std::fs::remove_dir_all(&handle.snapshot_dir);
            return Ok(tonic::Response::new(CreateFuncPodResp {
                error: format!("{:?}", e),
                ipaddress: 0,
            }));
        }

        // The snapshotted pod retains its allocated virtual ip.
        let ip = self.pods.lock().await.get(&req.id).copied().unwrap_or(0);
        Ok(tonic::Response::new(CreateFuncPodResp {
            error: String::new(),
            ipaddress: ip,
        }))
    }

    // Handles CreatePodType::Restore: restore a previously-created checkpoint as
    // a ready pod, allocate its virtual ip, and report it ready so the scheduler
    // sees a standby/ready pod.
    //
    // B6: unlike the original bare-process restore, this creates a real
    // `funcpod_<id>` container (with pod_shim, so the pod registers a data-plane
    // endpoint and is routable) and restores the snapshotted process tree INTO
    // that container's PID/net/mnt namespaces (see GpuCheckpoint::Restore, B7).
    // The full GPU snapshot/restore correctness (cuda-checkpoint + CUDA state)
    // is validated on AWS (B9); this wires the container + data-plane context.
    async fn handle_restore(
        &self,
        req: &CreateFuncPodReq,
        alloc: &NodeResources,
        quota: &Resources,
    ) -> std::result::Result<tonic::Response<CreateFuncPodResp>, tonic::Status> {
        let funckey = format!("{}/{}/{}/{}", req.tenant, req.namespace, req.funcname, req.fprevision);
        let snapshot_dir = self.gpu_checkpoint.SnapshotDirFor(&funckey);

        if !self.gpu_checkpoint.SnapshotExists(&funckey) {
            return Ok(tonic::Response::new(CreateFuncPodResp {
                error: format!("no snapshot found for funckey {}", funckey),
                ipaddress: 0,
            }));
        }

        let spec = match Self::deserialize_funcspec(&req.funcspec) {
            Ok(s) => s,
            Err(e) => {
                return Ok(tonic::Response::new(CreateFuncPodResp {
                    error: format!("{:?}", e),
                    ipaddress: 0,
                }))
            }
        };

        // Allocate the virtual pod ip for the restored pod before restoring, so a
        // failure to allocate aborts early (mirrors the Normal path).
        let ip = match self.cidr_alloc.lock().await.Allocate(&req.id) {
            Ok(ip) => ip,
            Err(e) => {
                return Ok(tonic::Response::new(CreateFuncPodResp {
                    error: format!("{:?}", e),
                    ipaddress: 0,
                }))
            }
        };

        // Insert id -> ip BEFORE creating the container so pod_shim's PodRegister
        // (sent as soon as the container starts) resolves the ip and registers
        // the data-plane endpoint. Roll back on any later failure.
        self.pods.lock().await.insert(req.id.clone(), ip);

        // Create the funcpod container that holds the restored process and
        // registers a routable data-plane endpoint via pod_shim (B6).
        let handle = match self
            .docker
            .CreateRestoreContainer(&spec, alloc, quota, &req.id, ip)
            .await
        {
            Ok(h) => h,
            Err(e) => {
                self.pods.lock().await.remove(&req.id);
                self.cidr_alloc.lock().await.Release(ip);
                return Ok(tonic::Response::new(CreateFuncPodResp {
                    error: format!("{:?}", e),
                    ipaddress: 0,
                }));
            }
        };

        // Resolve the container's init PID so criu can restore INTO its
        // PID/net/mnt namespaces.
        let container_pid = match self.docker.GetContainerPid(&req.id).await {
            Ok(pid) => pid,
            Err(e) => {
                self.pods.lock().await.remove(&req.id);
                let _ = self.docker.RemovePod(&req.id).await;
                self.cidr_alloc.lock().await.Release(ip);
                return Ok(tonic::Response::new(CreateFuncPodResp {
                    error: format!("{:?}", e),
                    ipaddress: 0,
                }));
            }
        };

        let restored_pid = match self
            .gpu_checkpoint
            .Restore(&snapshot_dir, Some(container_pid))
            .await
        {
            Ok(pid) => pid,
            Err(e) => {
                self.pods.lock().await.remove(&req.id);
                let _ = self.docker.RemovePod(&req.id).await;
                self.cidr_alloc.lock().await.Release(ip);
                return Ok(tonic::Response::new(CreateFuncPodResp {
                    error: format!("{:?}", e),
                    ipaddress: 0,
                }));
            }
        };

        log::info!(
            "restored pod {} container={} restored_pid={} ip={}",
            req.id,
            handle.id,
            restored_pid,
            ip
        );

        // The restored pod is a ready pod in a container context; report it ready
        // so the scheduler/gateway informers observe it.
        if let Err(e) = self.pod_reporter.ReportPodReady(req, ip, &spec, alloc, quota).await {
            log::error!("failed to report restored pod ready {}: {:?}", req.id, e);
            self.pods.lock().await.remove(&req.id);
            self.pod_table.Unregister(ip).await;
            let _ = self.docker.RemovePod(&req.id).await;
            self.cidr_alloc.lock().await.Release(ip);
            return Ok(tonic::Response::new(CreateFuncPodResp {
                error: format!("{:?}", e),
                ipaddress: 0,
            }));
        }

        Ok(tonic::Response::new(CreateFuncPodResp {
            error: String::new(),
            ipaddress: ip,
        }))
    }
}

#[tonic::async_trait]
impl NodeAgentService for NodeAgentSvc {
    async fn create_func_pod(
        &self,
        request: tonic::Request<CreateFuncPodReq>,
    ) -> std::result::Result<tonic::Response<CreateFuncPodResp>, tonic::Status> {
        let req = request.into_inner();

        let create_type: CreatePodType = CreatePodType::from_i32(req.create_type)
            .unwrap_or(CreatePodType::Normal);

        let spec = match Self::deserialize_funcspec(&req.funcspec) {
            Ok(s) => s,
            Err(e) => {
                return Ok(tonic::Response::new(CreateFuncPodResp {
                    error: format!("{:?}", e),
                    ipaddress: 0,
                }))
            }
        };
        let alloc = match Self::deserialize_alloc(&req.alloc_resources) {
            Ok(a) => a,
            Err(e) => {
                return Ok(tonic::Response::new(CreateFuncPodResp {
                    error: format!("{:?}", e),
                    ipaddress: 0,
                }))
            }
        };
        let quota = match Self::deserialize_quota(&req.resource_quota) {
            Ok(q) => q,
            Err(e) => {
                return Ok(tonic::Response::new(CreateFuncPodResp {
                    error: format!("{:?}", e),
                    ipaddress: 0,
                }))
            }
        };

        match create_type {
            CreatePodType::Snapshot => {
                return self.handle_snapshot(&req, &alloc).await;
            }
            CreatePodType::Restore => {
                return self.handle_restore(&req, &alloc, &quota).await;
            }
            CreatePodType::Normal => {}
        }

        // Process cleanup terminate_pods sequentially (ordering matters relative to new pod's
        // resource allocation, matching caller expectations).
        for tp in &req.terminate_pods {
            if let Err(e) = self.terminate_pod_inner(tp).await {
                log::warn!("terminate_pod cleanup failed for {}: {:?}", tp.id, e);
            }
        }

        // Allocate the virtual pod IP from the node cidr BEFORE creating the container, so a
        // failure to allocate aborts early.
        let ip = match self.cidr_alloc.lock().await.Allocate(&req.id) {
            Ok(ip) => ip,
            Err(e) => {
                return Ok(tonic::Response::new(CreateFuncPodResp {
                    error: format!("{:?}", e),
                    ipaddress: 0,
                }))
            }
        };

        let handle = match self.docker.CreatePod(&spec, &alloc, &quota, &req.id, ip).await {
            Ok(h) => h,
            Err(e) => {
                self.cidr_alloc.lock().await.Release(ip);
                return Ok(tonic::Response::new(CreateFuncPodResp {
                    error: format!("{:?}", e),
                    ipaddress: 0,
                }));
            }
        };

        self.pods.lock().await.insert(req.id.clone(), ip);
        log::info!(
            "created func pod {} container={} ip={}",
            req.id,
            handle.id,
            ip
        );

        // Persist the pod (ipAddr + Ready) to etcd so the scheduler/gateway informers
        // observe it and can lease + route to it. On failure, roll back the container,
        // the IP allocation, and the in-memory pod map.
        if let Err(e) = self
            .pod_reporter
            .ReportPodReady(&req, ip, &spec, &alloc, &quota)
            .await
        {
            log::error!(
                "failed to report pod ready {} (rolling back): {:?}",
                req.id,
                e
            );
            let _ = self.docker.StopPod(&req.id).await;
            let _ = self.docker.RemovePod(&req.id).await;
            self.pods.lock().await.remove(&req.id);
            self.cidr_alloc.lock().await.Release(ip);
            return Ok(tonic::Response::new(CreateFuncPodResp {
                error: format!("{:?}", e),
                ipaddress: 0,
            }));
        }

        Ok(tonic::Response::new(CreateFuncPodResp {
            error: String::new(),
            ipaddress: ip,
        }))
    }

    async fn terminate_pod(
        &self,
        request: tonic::Request<TerminatePodReq>,
    ) -> std::result::Result<tonic::Response<TerminatePodResp>, tonic::Status> {
        let req = request.into_inner();
        match self.terminate_pod_inner(&req).await {
            Ok(()) => Ok(tonic::Response::new(TerminatePodResp {
                error: String::new(),
            })),
            Err(e) => Ok(tonic::Response::new(TerminatePodResp {
                error: format!("{:?}", e),
            })),
        }
    }

    async fn resume_pod(
        &self,
        request: tonic::Request<ResumePodReq>,
    ) -> std::result::Result<tonic::Response<ResumePodResp>, tonic::Status> {
        let req = request.into_inner();
        // Normal-equivalent restart for now: stop then start the existing container.
        match self.docker.RestartPod(&req.id).await {
            Ok(()) => Ok(tonic::Response::new(ResumePodResp {
                error: String::new(),
            })),
            Err(e) => Ok(tonic::Response::new(ResumePodResp {
                error: format!("{:?}", e),
            })),
        }
    }

    async fn read_pod_log(
        &self,
        request: tonic::Request<ReadPodLogReq>,
    ) -> std::result::Result<tonic::Response<ReadPodLogResp>, tonic::Status> {
        let req = request.into_inner();
        match self.docker.ReadLog(&req.id).await {
            Ok(log) => Ok(tonic::Response::new(ReadPodLogResp {
                error: String::new(),
                log,
            })),
            Err(e) => Ok(tonic::Response::new(ReadPodLogResp {
                error: format!("{:?}", e),
                log: String::new(),
            })),
        }
    }

    async fn remove_snapshot(
        &self,
        request: tonic::Request<RemoveSnapshotReq>,
    ) -> std::result::Result<tonic::Response<RemoveSnapshotResp>, tonic::Status> {
        let req = request.into_inner();
        let dir = self.gpu_checkpoint.SnapshotDirFor(&req.funckey);
        if !std::path::Path::new(&dir).exists() {
            return Ok(tonic::Response::new(RemoveSnapshotResp {
                error: format!("no snapshot found for funckey {}", req.funckey),
            }));
        }
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => {
                log::info!("removed snapshot {} ({} bytes)", req.funckey, dir);
                Ok(tonic::Response::new(RemoveSnapshotResp {
                    error: String::new(),
                }))
            }
            Err(e) => Ok(tonic::Response::new(RemoveSnapshotResp {
                error: format!("{:?}", e),
            })),
        }
    }
}
