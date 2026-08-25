use services::common::Result;
use services::etcd::etcd_store::EtcdStore;
use services::na::{CreateFuncPodReq, TerminatePodReq};
use services::node_config::NodeAgentConfig;

use horserunlib::obj_mgr::func_mgr::FuncSpec;
use horserunlib::obj_mgr::funcsnapshot_mgr::{ContainerSnapshot, FuncSnapshot, SnapshotInfo, SnapshotMeta, SnapshotState};
use horserunlib::obj_mgr::pod_mgr::{
    CreatePodType, FuncPod, FuncPodObject, FuncPodSpec, FuncPodStatus, PodState,
};
use horserunlib::resource::{NodeResources, Resources};

pub struct ReporterConfig {
    pub etcdAddrs: Vec<String>,
    pub nodeName: String,
    pub nodeIp: String,
    pub tsotSvcPort: u16,
}

impl ReporterConfig {
    fn from_config(config: &NodeAgentConfig) -> Self {
        Self {
            etcdAddrs: config.etcdAddrs.clone(),
            nodeName: config.nodeName.clone(),
            nodeIp: config.nodeIp.clone(),
            tsotSvcPort: config.tsotSvcPort,
        }
    }
}

pub struct PodReporter {
    store: EtcdStore,
    config: ReporterConfig,
}

impl PodReporter {
    pub async fn New(config: &NodeAgentConfig) -> Result<Self> {
        let store = EtcdStore::NewWithEndpoints(&config.etcdAddrs, false).await?;
        Ok(Self {
            store,
            config: ReporterConfig::from_config(config),
        })
    }

    fn proto_create_type(proto: i32) -> CreatePodType {
        match proto {
            2 => CreatePodType::Snapshot,
            3 => CreatePodType::Restore,
            _ => CreatePodType::Normal,
        }
    }

    fn build_pod(
        &self,
        req: &CreateFuncPodReq,
        ipaddr: u32,
        state: PodState,
        funcspec: Option<&FuncSpec>,
        alloc: Option<&NodeResources>,
        quota: Option<&Resources>,
    ) -> FuncPod {
        build_pod(
            &self.config,
            req,
            ipaddr,
            state,
            funcspec,
            alloc,
            quota,
        )
    }

    pub async fn ReportPodReady(
        &self,
        req: &CreateFuncPodReq,
        ipaddr: u32,
        funcspec: &FuncSpec,
        alloc: &NodeResources,
        quota: &Resources,
    ) -> Result<()> {
        let pod = self.build_pod(req, ipaddr, PodState::Ready, Some(funcspec), Some(alloc), Some(quota));
        let dataObject = pod.DataObject();
        self.store.Create(&dataObject, 0).await?;
        log::info!("reported pod ready: {}", pod.PodKey());
        Ok(())
    }

    pub async fn ReportPodTerminated(&self, req: &TerminatePodReq) -> Result<()> {
        let pod = self.build_pod(
            &CreateFuncPodReq {
                tenant: req.tenant.clone(),
                namespace: req.namespace.clone(),
                funcname: req.funcname.clone(),
                fprevision: req.fprevision,
                id: req.id.clone(),
                create_type: 0,
                ..Default::default()
            },
            0,
            PodState::Terminated,
            None,
            None,
            None,
        );
        let dataObject = pod.DataObject();
        self.store.Create(&dataObject, 0).await?;
        log::info!("reported pod terminated: {}", pod.PodKey());
        Ok(())
    }

    /// Persist a completed GPU checkpoint as a `snapshot` object so the
    /// scheduler (which watches etcd informer deltas for ContainerSnapshot::KEY)
    /// records it and can later restore it. The DataObject `name` carries the
    /// full funckey so snapshots are unique per (tenant,namespace,funcname,
    /// fprevision,node); the scheduler keys by `ContainerSnapshot.funckey` +
    /// `nodename`, so this keeps the Restore flow unambiguous.
    pub async fn ReportSnapshot(
        &self,
        tenant: &str,
        namespace: &str,
        funcname: &str,
        fprevision: i64,
        id: &str,
        info: &SnapshotInfo,
    ) -> Result<()> {
        let obj = build_snapshot(
            &self.config.nodeName,
            tenant,
            namespace,
            funcname,
            fprevision,
            id,
            info,
        );
        let dataObject = obj.DataObject();
        self.store.Create(&dataObject, 0).await?;
        log::info!("reported snapshot ready: {}", obj.StoreKey());
        Ok(())
    }
}

fn build_snapshot(
    nodeName: &str,
    tenant: &str,
    namespace: &str,
    funcname: &str,
    fprevision: i64,
    id: &str,
    info: &SnapshotInfo,
) -> FuncSnapshot {
    let funckey = format!("{}/{}/{}/{}", tenant, namespace, funcname, fprevision);
    let snapshot = ContainerSnapshot {
        funckey,
        nodename: nodeName.to_owned(),
        state: SnapshotState::Ready,
        meta: SnapshotMeta {
            imagename: info.containerImage.clone(),
            buildId: Vec::new(),
        },
        info: info.clone(),
    };
    let name = format!("{}/{}/{}/{}", tenant, namespace, funcname, id);
    FuncSnapshot {
        objType: ContainerSnapshot::KEY.to_owned(),
        tenant: tenant.to_owned(),
        namespace: namespace.to_owned(),
        name: name.clone(),
        object: snapshot,
        ..Default::default()
    }
}

fn build_pod(
    config: &ReporterConfig,
    req: &CreateFuncPodReq,
    ipaddr: u32,
    state: PodState,
    funcspec: Option<&FuncSpec>,
    alloc: Option<&NodeResources>,
    quota: Option<&Resources>,
) -> FuncPod {
    let create_type = PodReporter::proto_create_type(req.create_type);

    let spec = FuncPodSpec {
        funcname: req.funcname.clone(),
        fprevision: req.fprevision,
        id: req.id.clone(),
        ipAddr: ipaddr,
        nodename: config.nodeName.clone(),
        host_ip: config.nodeIp.clone(),
        host_port: config.tsotSvcPort,
        funcspec: funcspec.cloned().unwrap_or_default(),
        reqResources: quota.cloned().unwrap_or_default(),
        allocResources: alloc.cloned().unwrap_or_default(),
        create_type,
        ..Default::default()
    };

    let object = FuncPodObject {
        spec,
        status: FuncPodStatus {
            state,
            ..Default::default()
        },
    };

    FuncPod {
        objType: FuncPod::KEY.to_owned(),
        tenant: req.tenant.clone(),
        namespace: req.namespace.clone(),
        name: FuncPod::FuncPodKey(
            &req.tenant,
            &req.namespace,
            &req.funcname,
            req.fprevision,
            &req.id,
        ),
        object,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> ReporterConfig {
        ReporterConfig {
            etcdAddrs: vec!["127.0.0.1:2379".to_owned()],
            nodeName: "node-a".to_owned(),
            nodeIp: "10.0.0.5".to_owned(),
            tsotSvcPort: 9000,
        }
    }

    fn req() -> CreateFuncPodReq {
        CreateFuncPodReq {
            tenant: "horserun".to_owned(),
            namespace: "default".to_owned(),
            funcname: "echo".to_owned(),
            fprevision: 3,
            id: "pod-42".to_owned(),
            create_type: 0,
            ..Default::default()
        }
    }

    #[test]
    fn test_build_pod_key_and_name_match_store_key() {
        let pod = build_pod(
            &config(),
            &req(),
            0x0A010301,
            PodState::Ready,
            None,
            None,
            None,
        );
        assert_eq!(pod.objType, FuncPod::KEY);
        assert_eq!(pod.tenant, "horserun");
        assert_eq!(pod.namespace, "default");
        assert_eq!(pod.name, "horserun/default/echo/3/pod-42");
        assert_eq!(pod.PodKey(), pod.name);
        // StoreKey() = pod/{tenant}/{namespace}/{name}
        assert_eq!(pod.StoreKey(), "pod/horserun/default/horserun/default/echo/3/pod-42");
        assert_eq!(pod.object.spec.ipAddr, 0x0A010301);
    }

    #[test]
    fn test_build_pod_ready_state_fields() {
        let pod = build_pod(
            &config(),
            &req(),
            0x0A010301,
            PodState::Ready,
            None,
            None,
            None,
        );
        assert_eq!(pod.object.status.state, PodState::Ready);
        assert_eq!(pod.object.spec.nodename, "node-a");
        assert_eq!(pod.object.spec.host_ip, "10.0.0.5");
        assert_eq!(pod.object.spec.host_port, 9000);
    }

    #[test]
    fn test_build_pod_terminated_state() {
        let pod = build_pod(
            &config(),
            &req(),
            0,
            PodState::Terminated,
            None,
            None,
            None,
        );
        assert_eq!(pod.object.status.state, PodState::Terminated);
        assert_eq!(pod.object.spec.ipAddr, 0);
    }

    #[test]
    fn test_proto_create_type_mapping() {
        assert_eq!(PodReporter::proto_create_type(0), CreatePodType::Normal);
        assert_eq!(PodReporter::proto_create_type(1), CreatePodType::Normal);
        assert_eq!(PodReporter::proto_create_type(2), CreatePodType::Snapshot);
        assert_eq!(PodReporter::proto_create_type(3), CreatePodType::Restore);
    }

    #[test]
    fn test_build_snapshot_key_fields() {
        let mut info = SnapshotInfo::default();
        info.containerImage = "horserun/echo:3".to_owned();
        let snap = build_snapshot("node-a", "horserun", "default", "echo", 3, "pod-42", &info);
        assert_eq!(snap.objType, ContainerSnapshot::KEY); // "snapshot"
        assert_eq!(snap.tenant, "horserun");
        assert_eq!(snap.namespace, "default");
        // DataObject name carries the full key so snapshots are unique per pod.
        assert_eq!(snap.name, "horserun/default/echo/pod-42");
        assert_eq!(snap.StoreKey(), "snapshot/horserun/default/horserun/default/echo/pod-42");
        // Scheduler keys by ContainerSnapshot.funckey + nodename.
        assert_eq!(snap.object.funckey, "horserun/default/echo/3");
        assert_eq!(snap.object.nodename, "node-a");
        assert_eq!(snap.object.state, SnapshotState::Ready);
        // B4: imagename must be populated from SnapshotInfo.containerImage.
        assert_eq!(snap.object.meta.imagename, "horserun/echo:3");
    }
}
