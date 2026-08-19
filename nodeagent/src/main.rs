#![allow(dead_code)]
#![allow(non_snake_case)]
#![allow(non_camel_case_types)]
#![allow(non_upper_case_globals)]
// Functions returning `ixshare::common::Result` use the shared `common::Error`
// enum, which is deliberately a single rich error type (184+ bytes) reused
// across the workspace. Boxing it would require changing the shared library,
// which is out of scope here; keep `-D warnings` clean by scoping this lint to
// the nodeagent crate only.
#![allow(clippy::result_large_err)]

mod blobstore;
mod dataplane;
mod grpc;
mod pod_reporter;
mod registration;
mod runtime;

use std::env;
use std::sync::Arc;
use tokio::sync::Mutex;

use ixshare::common::Result;
use ixshare::na::node_agent_service_server::NodeAgentServiceServer;
use ixshare::node_config::{NodeAgentConfig, NODE_CONFIG};
use log::LevelFilter;
use simple_logging::log_to_stderr;

use grpc::node_agent_svc::NodeAgentSvc;
use pod_reporter::PodReporter;
use registration::NodeRegistration;
use runtime::cidr_alloc::CidrAlloc;
use runtime::docker::DockerRuntime;

pub const RUN_SERVICE: &str = "RUN_SERVICE";

// Tier-A file-backed blob store root (ENALBE_BLOB deployments). The SPDK
// variant would use a different backing store; this keeps it functional without
// the proprietary driver.
pub const BLOB_ROOT: &str = "/opt/horserun/blob";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunService {
    NodeAgent,
    IxProxy,
    NodeAgentAll,
}

fn parse_run_service() -> RunService {
    match env::var(RUN_SERVICE) {
        Ok(v) => match v.as_str() {
            "NodeAgent" => RunService::NodeAgent,
            "IxProxy" => RunService::IxProxy,
            "NodeAgentAll" => RunService::NodeAgentAll,
            other => {
                log::error!("invalid environment variable {} -> {}", RUN_SERVICE, other);
                std::process::exit(1);
            }
        },
        Err(_) => {
            log::info!("{} not set, defaulting to NodeAgentAll", RUN_SERVICE);
            RunService::NodeAgentAll
        }
    }
}

fn ensure_log_dir() -> Result<()> {
    std::fs::create_dir_all("/opt/horserun/log").map_err(|e| {
        ixshare::common::Error::CommonError(format!(
            "failed to create /opt/horserun/log: {}",
            e
        ))
    })?;
    Ok(())
}

async fn run_node_agent(nodeConfig: &NodeAgentConfig) -> Result<()> {
    // Node registration keeps a lease alive on etcd; run it in the background.
    let registration = NodeRegistration::New(nodeConfig)?;
    let registration = Arc::new(registration);
    let reg = registration.clone();
    tokio::spawn(async move {
        if let Err(e) = reg.Process().await {
            log::error!("node registration failed: {:?}", e);
        }
    });

    let cidr_alloc = Arc::new(Mutex::new(CidrAlloc::New(&nodeConfig.Cidr())?));
    let docker = DockerRuntime::New(&nodeConfig.tsotSocketPath)?;
    // Ensure the function bridge network exists before any pod is created so
    // containers get NAT egress (Fix 2). Non-fatal on failure: create_pod will
    // surface a missing-network error if it is genuinely required.
    if let Err(e) = docker.EnsureFuncNetwork().await {
        log::warn!("EnsureFuncNetwork failed (continuing): {:?}", e);
    }
    let pod_reporter = PodReporter::New(nodeConfig).await?;

    // Data-plane pod table, shared between the nodeagent control plane, the
    // TSOT pod socket/muxer, and the IxProxy/CNI services.
    let pod_table = dataplane::pod_table::PodTable::New();

    let svc = NodeAgentSvc::New(
        docker,
        cidr_alloc.clone(),
        pod_reporter,
        &nodeConfig.snapshotDir,
        pod_table.clone(),
    );

    if let Err(e) = svc.ReconcileRunningPods().await {
        log::warn!("startup pod reconciliation failed: {:?}", e);
    }

    // Data-plane (Phase 4): the TSOT seqpacket acceptor and the raw-TCP muxer
    // that hands function connections to pods as file descriptors.
    let pods = svc.pods.clone();
    let cni_index = dataplane::pod_table::CniIndex::New();

    // CNI service (Phase 5) on its own dedicated port, for the CRI variant.
    {
        let cni_index = cni_index.clone();
        let pod_table = pod_table.clone();
        let nodeIp = nodeConfig.nodeIp.clone();
        let tsotCniPort = nodeConfig.tsotCniPort;
        tokio::spawn(async move {
            if let Err(e) = run_tsot_cni_server(&nodeIp, tsotCniPort, cni_index, pod_table).await {
                log::error!("tsot cni server failed: {:?}", e);
            }
        });
    }

    {
        let mut pod_socket = match dataplane::tsot_pod_socket::TsotPodSocket::New(
            &nodeConfig.tsotSocketPath,
            pod_table.clone(),
            pods.clone(),
        )
        .await
        {
            Ok(s) => s,
            Err(e) => {
                log::error!("failed to start tsot pod socket: {:?}", e);
                return Err(e);
            }
        };
        tokio::spawn(async move {
            if let Err(e) = pod_socket.Run().await {
                log::error!("tsot pod socket run failed: {:?}", e);
            }
        });
    }

    let muxer_addr = format!("{}:{}", nodeConfig.nodeIp, nodeConfig.tsotSvcPort);
    let muxer = match dataplane::tsot_muxer::TsotMuxer::New(&muxer_addr, pod_table.clone()).await {
        Ok(m) => m,
        Err(e) => {
            log::error!("failed to start tsot muxer: {:?}", e);
            return Err(e);
        }
    };
    tokio::spawn(async move {
        if let Err(e) = muxer.Run().await {
            log::error!("tsot muxer run failed: {:?}", e);
        }
    });

    let ixproxy = grpc::ixproxy_svc::IxProxySvc::New(
        cidr_alloc,
        pod_table.clone(),
        pods.clone(),
        cni_index.clone(),
    );

    let addr = format!("{}:{}", nodeConfig.nodeIp, nodeConfig.podMgrPort);
    let addr = addr
        .parse::<std::net::SocketAddr>()
        .map_err(|e| ixshare::common::Error::CommonError(format!("invalid listen addr {}: {}", addr, e)))?;

    let mut server = tonic::transport::Server::builder();
    let router = server
        .add_service(NodeAgentServiceServer::new(svc))
        .add_service(grpc::ixproxy_svc::IxProxyServiceServer::new(ixproxy));

    // Tier-A BlobService (file backend) when blob store is enabled.
    let router = if nodeConfig.enableBlobStore {
        let store: std::sync::Arc<dyn blobstore::BlobStore> = std::sync::Arc::new(
            blobstore::file_backend::FileBlobStore::New(BLOB_ROOT),
        );
        // Blob fd broker: hands block memfds to consumers over a Unix-domain
        // socket (SCM_RIGHTS), so a separate process can mmap them itself.
        let broker_path = ixshare::consts::BLOB_FD_BROKER_SOCKET_PATH;
        if let Some(parent) = std::path::Path::new(broker_path).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let (broker, broker_listener) =
            grpc::blob_fd_broker::BlobFdBroker::New(broker_path)
                .await
                .map_err(|e| {
                    ixshare::common::Error::CommonError(format!("blob fd broker: {:?}", e))
                })?;
        let broker_state = broker.state();
        tokio::spawn(async move {
            if let Err(e) =
                grpc::blob_fd_broker::run_acceptor(broker_listener, broker_state).await
            {
                log::error!("blob fd broker run failed: {:?}", e);
            }
        });
        let blob_svc = grpc::blob_svc::BlobSvc::New(store, broker);
        log::info!("blob service enabled (file backend root {})", BLOB_ROOT);
        router.add_service(grpc::blob_svc::BlobServiceServer::new(blob_svc))
    } else {
        router
    };

    log::info!("nodeagent gRPC server listening on {}", addr);
    router
        .serve(addr)
        .await
        .map_err(|e| {
            ixshare::common::Error::CommonError(format!("gRPC server error: {}", e))
        })?;

    Ok(())
}

// Starts the TsotCniService gRPC server used by the CRI/CNI deployment variant,
// on its own dedicated port (tsotCniPort). The Docker-in-Docker path does not
// require it, so failures here are logged and non-fatal.
async fn run_tsot_cni_server(
    nodeIp: &str,
    tsotCniPort: u16,
    cni_index: dataplane::pod_table::CniIndex,
    pod_table: dataplane::pod_table::PodTable,
) -> Result<()> {
    let cni_svc = grpc::tsot_cni_svc::TsotCniSvc::New(cni_index, pod_table);

    let addr = format!("{}:{}", nodeIp, tsotCniPort);
    let addr = addr
        .parse::<std::net::SocketAddr>()
        .map_err(|e| ixshare::common::Error::CommonError(format!("invalid cni listen addr {}: {}", addr, e)))?;

    log::info!("tsot cni gRPC server listening on {}", addr);
    tonic::transport::Server::builder()
        .add_service(grpc::tsot_cni_svc::TsotCniServiceServer::new(cni_svc))
        .serve(addr)
        .await
        .map_err(|e| {
            ixshare::common::Error::CommonError(format!("tsot cni gRPC server error: {}", e))
        })?;

    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    ensure_log_dir()?;
    log_to_stderr(LevelFilter::Info);

    let run_service = parse_run_service();
    log::info!("nodeagent selected mode: {:?}", run_service);

    let nodeConfig = NodeAgentConfig::New(&NODE_CONFIG);
    nodeConfig.SetCidr(&NODE_CONFIG.cidr);

    match run_service {
        RunService::NodeAgent | RunService::NodeAgentAll => {
            run_node_agent(&nodeConfig).await?;
        }
        RunService::IxProxy => {
            // The IxProxy data plane (TSOT muxer + pod socket) is started as part
            // of run_node_agent; a standalone IxProxy-only mode is not separately
            // wired in this V1.
            log::info!("IxProxy data plane runs within the NodeAgent mode");
        }
    }

    Ok(())
}
