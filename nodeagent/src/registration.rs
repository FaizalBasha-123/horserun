use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tokio::sync::Notify;

use services::common::{Error, Result};
use services::etcd::etcd_store::EtcdStore;
use services::node_config::NodeAgentConfig;
use horserunlib::obj_mgr::node_mgr::{NAState, Node, NodeSpec};
use horserunlib::resource::NodeResources;

use crate::runtime::gpu_inventory;
const DATA_DIR: &str = "/opt/horserun/data";
const EPOCH_FILE: &str = "node_epoch";

pub struct NodeRegistration {
    pub closeNotify: Arc<Notify>,
    pub stop: AtomicBool,

    pub etcdAddresses: Vec<String>,
    pub node: Node,
}

impl NodeRegistration {
    pub const LEASE_TTL: i64 = 20; // seconds

    pub fn New(config: &NodeAgentConfig) -> Result<Self> {
        let node = Self::build_node(config)?;

        Ok(Self {
            closeNotify: Arc::new(Notify::new()),
            stop: AtomicBool::new(false),
            etcdAddresses: config.etcdAddrs.clone(),
            node,
        })
    }

    fn read_node_epoch() -> Result<i64> {
        let path = format!("{}/{}", DATA_DIR, EPOCH_FILE);
        match std::fs::read_to_string(&path) {
            Ok(s) => {
                let epoch: i64 = s.trim().parse().map_err(|e| {
                    Error::CommonError(format!("failed to parse node epoch from {}: {}", path, e))
                })?;
                Ok(epoch + 1)
            }
            Err(_) => Ok(1),
        }
    }

    fn persist_node_epoch(epoch: i64) -> Result<()> {
        std::fs::create_dir_all(DATA_DIR)
            .map_err(|e| Error::CommonError(format!("failed to create {}: {}", DATA_DIR, e)))?;
        let path = format!("{}/{}", DATA_DIR, EPOCH_FILE);
        std::fs::write(&path, epoch.to_string())
            .map_err(|e| Error::CommonError(format!("failed to write {}: {}", path, e)))?;
        Ok(())
    }

    fn build_node(config: &NodeAgentConfig) -> Result<Node> {
        let nodeEpoch = Self::read_node_epoch()?;
        Self::persist_node_epoch(nodeEpoch)?;

        let gpus = gpu_inventory::query_gpus()?;
        let resources = config.resources.clone();
        let maxContextPerGPU = resources.MaxContextPerGPU();

        let gpuMap = gpu_inventory::build_gpu_resource_map(&gpus, maxContextPerGPU);
        let gpuType = gpu_inventory::gpu_type(&gpus);

        let nodeResources = NodeResources::New(
            &config.nodeName,
            resources.cpu,
            resources.allocMemory,
            resources.cacheMemory,
            gpuType,
            gpuMap,
            maxContextPerGPU,
        );

        let cudaVisibleDevices = std::env::var("CUDA_VISIBLE_DEVICES").unwrap_or_default();

        let spec = NodeSpec {
            nodeEpoch,
            nodeIp: config.nodeIp.clone(),
            naIp: config.nodeIp.clone(),
            cidr: config.Cidr(),
            podMgrPort: config.podMgrPort,
            tsotSvcPort: config.tsotSvcPort,
            stateSvcPort: config.stateSvcPort,
            resources: nodeResources,
            blobStoreEnable: config.enableBlobStore,
            CUDA_VISIBLE_DEVICES: cudaVisibleDevices,
            state: NAState::NodeProxyAvailable,
        };

        let node = Node {
            objType: Node::KEY.to_owned(),
            tenant: Node::TENANT.to_owned(),
            namespace: Node::NAMESPACE.to_owned(),
            name: config.nodeName.clone(),
            object: spec,
            ..Default::default()
        };

        Ok(node)
    }

    pub async fn Process(&self) -> Result<()> {
        let store = EtcdStore::NewWithEndpoints(&self.etcdAddresses, false).await?;

        let leaseId = store.LeaseGrant(Self::LEASE_TTL).await?;

        let dataObject = self.node.DataObject();

        loop {
            if store.Create(&dataObject, leaseId).await.is_ok() {
                break;
            }

            store.LeaseKeepalive(leaseId).await?;
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }

        let closeNotify = self.closeNotify.clone();

        let handle = tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_millis(500));
            loop {
                tokio::select! {
                    _ = closeNotify.notified() => {
                        break;
                    }
                    _ = interval.tick() => {
                        let _ = store.LeaseKeepalive(leaseId).await;
                    }
                }
            }
        });

        let _ = handle.await;

        Ok(())
    }
}
