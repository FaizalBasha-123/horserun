use bollard::container::{
    Config as ContainerConfig, CreateContainerOptions, InspectContainerOptions,
    ListContainersOptions, LogsOptions, RemoveContainerOptions, StartContainerOptions,
    StopContainerOptions,
};
use bollard::models::{
    DeviceRequest, HostConfig, HostConfigLogConfig, Mount, MountTypeEnum,
};
use bollard::network::{CreateNetworkOptions, InspectNetworkOptions};
use bollard::Docker;
use futures::StreamExt;
use horserunlib::obj_mgr::func_mgr::FuncSpec;
use horserunlib::resource::{NodeResources, Resources};
use services::common::{Error, Result};

// Dedicated user-defined bridge network that function containers attach to for
// NAT egress. It is created once at nodeagent startup with inter-container
// communication (ICC) disabled, so pods get outbound connectivity (DNS/HTTP)
// without being directly reachable from other tenants' containers on the same
// bridge (the same isolation property `network_mode: none` used to provide,
// minus the egress it wrongly also blocked).
pub const FUNC_NETWORK: &str = "horserun_funcnet";

// In-container path where pod_shim is bind-mounted into every function container
// (B5) so the injected launcher can start the data-plane agent.
pub const POD_SHIM_IN_CONTAINER: &str = "/usr/local/bin/pod_shim";

pub struct DockerRuntime {
    docker: Docker,
    tsot_sock_path: String,
    // Host path of the pod_shim data-plane binary that is bind-mounted into
    // every function container and launched alongside the function server (B5).
    // Defaults to the nodeagent image install path (/usr/local/bin/pod_shim);
    // overridable for host/dev runs via the constructor.
    pod_shim_path: String,
}

pub struct ContainerHandle {
    pub id: String,
}

impl DockerRuntime {
    pub fn New(tsot_sock_path: &str) -> Result<Self> {
        Self::NewWithPodShim(tsot_sock_path, "/usr/local/bin/pod_shim")
    }

    pub fn NewWithPodShim(tsot_sock_path: &str, pod_shim_path: &str) -> Result<Self> {
        let docker = Docker::connect_with_unix_defaults()
            .map_err(|e| Error::CommonError(format!("docker connect failed: {}", e)))?;
        Ok(Self {
            docker,
            tsot_sock_path: tsot_sock_path.to_owned(),
            pod_shim_path: pod_shim_path.to_owned(),
        })
    }

    // Idempotently ensures the dedicated `FUNC_NETWORK` bridge network exists so
    // function containers get NAT egress without inter-container reachability.
    // A user-defined bridge enables Docker's embedded DNS (127.0.0.11) for egress
    // name resolution, and `enable_icc=false` blocks direct pod-to-pod traffic on
    // the bridge even though all function containers share it.
    pub async fn EnsureFuncNetwork(&self) -> Result<()> {
        if self
            .docker
            .inspect_network(FUNC_NETWORK, None::<InspectNetworkOptions<&str>>)
            .await
            .is_ok()
        {
            return Ok(());
        }

        let mut options = std::collections::HashMap::new();
        options.insert(
            "com.docker.network.bridge.enable_icc".to_owned(),
            "false".to_owned(),
        );
        let config = CreateNetworkOptions::<String> {
            name: FUNC_NETWORK.to_owned(),
            driver: "bridge".to_owned(),
            // internal: false lets Docker's default NAT/MASQUERADE give the
            // network real egress via the host's routing (that's the point).
            internal: false,
            options,
            ..Default::default()
        };
        match self.docker.create_network(config).await {
            Ok(_) => {
                log::info!("created function network {}", FUNC_NETWORK);
                Ok(())
            }
            Err(e) => {
                // A concurrent creator may have won the race; treat that as
                // success rather than failing nodeagent startup.
                log::warn!("create function network {} failed (may already exist): {}", FUNC_NETWORK, e);
                Ok(())
            }
        }
    }

    fn pod_container_name(id: &str) -> String {
        format!("funcpod_{}", id)
    }

    // Builds the bind mounts for a function container: the spec's own mounts,
    // plus the nodeagent's TSOT seqpacket socket (so pod_shim can connect and
    // register) and the pod_shim binary itself (so the injected launcher can
    // run it). Shared by CreatePod and CreateRestoreContainer (B5/B6).
    fn build_pod_mounts(&self, spec: &FuncSpec) -> Vec<Mount> {
        let mut mounts: Vec<Mount> = spec
            .mounts
            .iter()
            .map(|m| Mount {
                target: Some(m.mountpath.clone()),
                source: Some(m.hostpath.clone()),
                typ: Some(MountTypeEnum::BIND),
                read_only: None,
                consistency: None,
                bind_options: None,
                volume_options: None,
                tmpfs_options: None,
            })
            .collect();

        // TSOT seqpacket socket (bind-mounted at the same absolute path so the
        // shim's connect() resolves).
        mounts.push(Mount {
            target: Some(self.tsot_sock_path.clone()),
            source: Some(self.tsot_sock_path.clone()),
            typ: Some(MountTypeEnum::BIND),
            read_only: None,
            consistency: None,
            bind_options: None,
            volume_options: None,
            tmpfs_options: None,
        });

        // pod_shim binary (read-only).
        mounts.push(Mount {
            target: Some(POD_SHIM_IN_CONTAINER.to_owned()),
            source: Some(self.pod_shim_path.clone()),
            typ: Some(MountTypeEnum::BIND),
            read_only: Some(true),
            consistency: None,
            bind_options: None,
            volume_options: None,
            tmpfs_options: None,
        });

        mounts
    }

    // Builds the shared HostConfig (func network, GPU device requests, memory /
    // cpu quota, log config) for a function container. Shared by CreatePod and
    // CreateRestoreContainer.
    fn build_host_config(
        &self,
        spec: &FuncSpec,
        alloc: &NodeResources,
        quota: &Resources,
        mounts: Vec<Mount>,
    ) -> HostConfig {
        let device_requests = build_device_requests(alloc);
        let mut host_config = HostConfig {
            mounts: if mounts.is_empty() {
                None
            } else {
                Some(mounts)
            },
            network_mode: Some(FUNC_NETWORK.to_owned()),
            device_requests: if device_requests.is_empty() {
                None
            } else {
                Some(device_requests)
            },
            memory: Some(quota.memory.saturating_mul(1024 * 1024) as i64),
            nano_cpus: Some(quota.cpu.saturating_mul(1_000_000) as i64),
            log_config: Some(HostConfigLogConfig {
                typ: Some("json-file".to_owned()),
                config: None,
            }),
            ..Default::default()
        };
        if spec.resources.cacheMemory > 0 {
            host_config.memory_reservation =
                Some(spec.resources.cacheMemory.saturating_mul(1024 * 1024) as i64);
        }
        host_config
    }

    pub async fn CreatePod(
        &self,
        spec: &FuncSpec,
        alloc: &NodeResources,
        quota: &Resources,
        id: &str,
        ip: u32,
    ) -> Result<ContainerHandle> {
        let name = Self::pod_container_name(id);

        let env: Vec<String> = spec
            .envs
            .iter()
            .map(|(k, v)| format!("{}={}", k, v))
            .collect();

        let mounts: Vec<Mount> = self.build_pod_mounts(spec);

        let host_config = self.build_host_config(spec, alloc, quota, mounts);

        // B5: inject the pod_shim launcher. If either spec.entrypoint or
        // spec.commands is non-empty, wrap them so pod_shim starts in the
        // background before the function server runs. When the spec provides
        // neither (image-default entrypoint/cmd), the image's own command is
        // left intact and pod_shim is not injected (the pod is still created;
        // it simply won't register a data-plane endpoint).
        let mut config = ContainerConfig::<String> {
            image: Some(spec.image.clone()),
            env: if env.is_empty() {
                None
            } else {
                Some(env)
            },
            cmd: if spec.commands.is_empty() {
                None
            } else {
                Some(spec.commands.clone())
            },
            entrypoint: if spec.entrypoint.is_empty() {
                None
            } else {
                Some(spec.entrypoint.clone())
            },
            host_config: Some(host_config),
            ..Default::default()
        };
        inject_pod_shim(
            &self.docker,
            &mut config,
            &spec.image,
            id,
            &self.tsot_sock_path,
            POD_SHIM_IN_CONTAINER,
        )
        .await;
        let ip_addr = ip;
        config.labels = Some({
            let mut m = std::collections::HashMap::new();
            m.insert("funcid".to_owned(), id.to_owned());
            m.insert("podip".to_owned(), ip_addr.to_string());
            m
        });

        let options = Some(CreateContainerOptions {
            name,
            platform: None,
        });

        let resp = self
            .docker
            .create_container(options, config)
            .await
            .map_err(Error::BollardErr)?;

        self.docker
            .start_container(&resp.id, None::<StartContainerOptions<String>>)
            .await
            .map_err(Error::BollardErr)?;

        Ok(ContainerHandle { id: resp.id })
    }

    // B6: create the `funcpod_<id>` container that will hold a restored process.
    // It runs pod_shim (so the pod registers a data-plane endpoint and is
    // routable) with a placeholder `sleep infinity` command so its PID/net/mnt
    // namespaces stay alive long enough for `criu restore --join-ns` (B7) to
    // restore the snapshotted process tree INTO this container context.
    pub async fn CreateRestoreContainer(
        &self,
        spec: &FuncSpec,
        alloc: &NodeResources,
        quota: &Resources,
        id: &str,
        ip: u32,
    ) -> Result<ContainerHandle> {
        let name = Self::pod_container_name(id);

        let env: Vec<String> = spec
            .envs
            .iter()
            .map(|(k, v)| format!("{}={}", k, v))
            .collect();

        let mounts: Vec<Mount> = self.build_pod_mounts(spec);
        let host_config = self.build_host_config(spec, alloc, quota, mounts);

        let mut config = ContainerConfig::<String> {
            image: Some(spec.image.clone()),
            env: if env.is_empty() {
                None
            } else {
                Some(env)
            },
            // Placeholder command keeps the container alive while criu restores
            // INTO its namespaces; the pod_shim launcher (injected below)
            // registers the pod on the data plane in the meantime.
            cmd: Some(vec!["sleep".to_owned(), "infinity".to_owned()]),
            entrypoint: None,
            host_config: Some(host_config),
            ..Default::default()
        };
        inject_pod_shim(
            &self.docker,
            &mut config,
            &spec.image,
            id,
            &self.tsot_sock_path,
            POD_SHIM_IN_CONTAINER,
        )
        .await;

        config.labels = Some({
            let mut m = std::collections::HashMap::new();
            m.insert("funcid".to_owned(), id.to_owned());
            m.insert("podip".to_owned(), ip.to_string());
            m
        });

        let options = Some(CreateContainerOptions {
            name,
            platform: None,
        });

        let resp = self
            .docker
            .create_container(options, config)
            .await
            .map_err(Error::BollardErr)?;

        self.docker
            .start_container(&resp.id, None::<StartContainerOptions<String>>)
            .await
            .map_err(Error::BollardErr)?;

        Ok(ContainerHandle { id: resp.id })
    }

    pub async fn StopPod(&self, id: &str) -> Result<()> {
        let name = Self::pod_container_name(id);
        self.docker
            .stop_container(&name, Some(StopContainerOptions { t: 10 }))
            .await
            .map_err(Error::BollardErr)?;
        Ok(())
    }

    pub async fn RestartPod(&self, id: &str) -> Result<()> {
        let name = Self::pod_container_name(id);
        self.docker
            .start_container(&name, None::<StartContainerOptions<String>>)
            .await
            .map_err(Error::BollardErr)?;
        Ok(())
    }

    pub async fn RemovePod(&self, id: &str) -> Result<()> {
        let name = Self::pod_container_name(id);
        self.docker
            .remove_container(
                &name,
                Some(RemoveContainerOptions {
                    force: true,
                    ..Default::default()
                }),
            )
            .await
            .map_err(Error::BollardErr)?;
        Ok(())
    }

    pub async fn ReadLog(&self, id: &str) -> Result<String> {
        let name = Self::pod_container_name(id);
        let options = Some(LogsOptions::<String> {
            follow: false,
            stdout: true,
            stderr: true,
            since: 0,
            until: 0,
            tail: "all".to_owned(),
            timestamps: false,
        });
        let mut stream = self.docker.logs(&name, options);
        let mut buf = String::new();
        while let Some(item) = stream.next().await {
            match item {
                Ok(output) => buf.push_str(&output.to_string()),
                Err(e) => return Err(Error::BollardErr(e)),
            }
        }
        Ok(buf)
    }

    pub async fn GetContainerPid(&self, id: &str) -> Result<i32> {
        let name = Self::pod_container_name(id);
        let resp = self
            .docker
            .inspect_container(&name, Some(InspectContainerOptions { size: false }))
            .await
            .map_err(Error::BollardErr)?;
        let pid = resp
            .state
            .and_then(|s| s.pid)
            .ok_or_else(|| Error::CommonError(format!("container {} has no pid", id)))?;
        Ok(pid as i32)
    }

    pub async fn ListRunningPods(&self) -> Result<Vec<(String, u32)>> {
        let mut filters = std::collections::HashMap::new();
        filters.insert("label", vec!["funcid"]);
        let options = Some(ListContainersOptions {
            all: false,
            limit: None,
            size: false,
            filters,
        });
        let containers = self
            .docker
            .list_containers::<&str>(options)
            .await
            .map_err(Error::BollardErr)?;
        let mut pods: Vec<(String, u32)> = Vec::new();
        for c in containers {
            let id = match c.labels.as_ref().and_then(|m| m.get("funcid")) {
                Some(v) => v.clone(),
                None => continue,
            };
            let ip = match c
                .labels
                .as_ref()
                .and_then(|m| m.get("podip"))
                .and_then(|v| v.parse::<u32>().ok())
            {
                Some(ip) => ip,
                None => continue,
            };
            pods.push((id, ip));
        }
        Ok(pods)
    }
}

// Shell-quote an argument for inclusion in a `sh -c` string (single quotes,
// escaping embedded single quotes). Used by inject_pod_shim to build the
// container launcher without risking shell injection from pod id / socket path.
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

// B5: inject the pod_shim data-plane launcher into a function container's
// entrypoint/command so the shim starts in the background (registering this pod
// on the TSOT seqpacket socket) before the function server runs.
//
// The launcher is: `sh -c "/usr/local/bin/pod_shim <pod_id> <sock> & exec <orig...>"`
// where `<orig...>` is the effective entrypoint+cmd the function would otherwise
// run. The effective program is resolved in this priority order:
//   1. spec.entrypoint (already in config.entrypoint) + spec.commands (config.cmd)
//   2. if spec.entrypoint is empty, the image's default Config.Entrypoint
//      (resolved via inspect_image) + spec.commands as its args
//   3. if the image has no entrypoint either, spec.commands as the program + args
//
// If neither spec nor image defines an entrypoint/cmd, injection is skipped and
// the image's default command is left intact (the pod is still created, but it
// won't register a data-plane endpoint).
async fn inject_pod_shim(
    docker: &Docker,
    config: &mut ContainerConfig<String>,
    image: &str,
    pod_id: &str,
    sock_path: &str,
    pod_shim_in_container: &str,
) {
    let spec_entrypoint = config.entrypoint.take().unwrap_or_default();
    let spec_cmd = config.cmd.take().unwrap_or_default();

    // Resolve the effective entrypoint: spec entrypoint, else the image's
    // default. If the spec provides an entrypoint, that overrides the image's.
    let effective_entrypoint: Vec<String> = if !spec_entrypoint.is_empty() {
        spec_entrypoint
    } else if !spec_cmd.is_empty() {
        // The spec supplies only commands (the vLLM-style case: commands are
        // args to the image's ENTRYPOINT). Resolve the image's entrypoint.
        match docker.inspect_image(image).await {
            Ok(meta) => meta
                .config
                .and_then(|c| c.entrypoint)
                .filter(|e| !e.is_empty())
                .unwrap_or_default(),
            Err(_) => {
                // Image not inspectable (e.g. not yet pulled). Fall back to
                // treating commands[0] as the program so the pod still starts.
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };

    let program: Vec<String> = if !effective_entrypoint.is_empty() {
        let mut p = effective_entrypoint;
        p.extend(spec_cmd.iter().cloned());
        p
    } else if !spec_cmd.is_empty() {
        // No image entrypoint available: commands[0] is the program, the rest
        // are its args.
        spec_cmd
    } else {
        // Nothing to wrap: leave the image's default command intact.
        config.entrypoint = None;
        config.cmd = None;
        return;
    };

    let shim_launch = format!(
        "{} {} {} &",
        shell_quote(pod_shim_in_container),
        shell_quote(pod_id),
        shell_quote(sock_path)
    );
    let exec_program = program
        .iter()
        .map(|s| shell_quote(s))
        .collect::<Vec<_>>()
        .join(" ");
    let script = format!("{}; exec {}", shim_launch, exec_program);

    config.entrypoint = Some(vec!["sh".to_owned(), "-c".to_owned()]);
    config.cmd = Some(vec![script]);
}

fn build_device_requests(alloc: &NodeResources) -> Vec<DeviceRequest> {
    if alloc.gpus.map.is_empty() {
        return Vec::new();
    }
    let device_ids: Vec<String> = alloc
        .gpus
        .map
        .keys()
        .map(|i| i.to_string())
        .collect();
    vec![DeviceRequest {
        driver: Some("nvidia".to_owned()),
        count: None,
        device_ids: Some(device_ids),
        capabilities: Some(vec![vec!["gpu".to_owned()]]),
        options: None,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    // Integration test that requires a REAL Docker daemon, so it is ignored by
    // default. Run explicitly on a Docker-enabled CI runner with:
    //   cargo test -p nodeagent -- --ignored test_funcnet_isolation_and_egress
    //
    // Verifies Fix 2: on the `horserun_funcnet` bridge,
    //   (a) container A cannot reach container B's port (ICC disabled), and
    //   (b) a container can resolve/reach an external host (egress works).
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn test_funcnet_isolation_and_egress() {
        let docker = Docker::connect_with_unix_defaults()
            .expect("docker daemon not reachable; this test requires a real Docker host");

        let rt = DockerRuntime::New("/tmp/horserun-test-blob.sock").unwrap();
        rt.EnsureFuncNetwork().await.expect("EnsureFuncNetwork failed");

        // Verify the network carries the ICC-disabled bridge option.
        let net = docker
            .inspect_network(FUNC_NETWORK, None::<InspectNetworkOptions<&str>>)
            .await
            .expect("funcnet must exist after EnsureFuncNetwork");
        assert_eq!(net.driver.as_deref(), Some("bridge"));
        assert_eq!(
            net.options
                .as_ref()
                .and_then(|o| o.get("com.docker.network.bridge.enable_icc")),
            Some(&"false".to_owned()),
            "funcnet must have inter-container communication disabled"
        );

        let run_name = format!("funcnet-test-{}", std::process::id());
        // Container A: a long-lived TCP listener on port 5555.
        let a_name = format!("{}-a", run_name);
        let a_cfg = ContainerConfig::<String> {
            image: Some("alpine:latest".to_owned()),
            cmd: Some(vec![
                "sh".to_owned(),
                "-c".to_owned(),
                "nc -l -p 5555".to_owned(),
            ]),
            host_config: Some(HostConfig {
                network_mode: Some(FUNC_NETWORK.to_owned()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let a = docker
            .create_container(
                Some(CreateContainerOptions { name: a_name.clone(), platform: None }),
                a_cfg,
            )
            .await
            .expect("create container A");
        docker
            .start_container(&a.id, None::<StartContainerOptions<String>>)
            .await
            .expect("start container A");
        // Give A a moment to bind its listener.
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;

        // Discover A's address on the funcnet.
        let a_inspect = docker
            .inspect_container(&a.id, Some(InspectContainerOptions { size: false }))
            .await
            .expect("inspect container A");
        let a_ip = a_inspect
            .network_settings
            .and_then(|ns| ns.networks)
            .and_then(|n| n.get(FUNC_NETWORK).cloned())
            .and_then(|ep| ep.ip_address)
            .expect("container A must have an IP on funcnet");

        // Container B: try to reach A's port (must FAIL: ICC disabled).
        let b_name = format!("{}-b", run_name);
        let b_cfg = ContainerConfig::<String> {
            image: Some("alpine:latest".to_owned()),
            cmd: Some(vec![
                "sh".to_owned(),
                "-c".to_owned(),
                format!("timeout 2 nc -z {} 5555; echo exit=$?", a_ip),
            ]),
            host_config: Some(HostConfig {
                network_mode: Some(FUNC_NETWORK.to_owned()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let b = docker
            .create_container(
                Some(CreateContainerOptions { name: b_name.clone(), platform: None }),
                b_cfg,
            )
            .await
            .expect("create container B");
        docker
            .start_container(&b.id, None::<StartContainerOptions<String>>)
            .await
            .expect("start container B");
        let b_logs = wait_and_logs(&docker, &b.id).await;
        assert!(
            b_logs.contains("exit=1") || b_logs.contains("exit=2"),
            "container B must NOT reach container A on funcnet (ICC disabled), logs: {}",
            b_logs
        );

        // Container C: egress check — reach an external host's DNS port.
        let c_name = format!("{}-c", run_name);
        let c_cfg = ContainerConfig::<String> {
            image: Some("alpine:latest".to_owned()),
            cmd: Some(vec![
                "sh".to_owned(),
                "-c".to_owned(),
                "nc -z 1.1.1.1 53; echo exit=$?".to_owned(),
            ]),
            host_config: Some(HostConfig {
                network_mode: Some(FUNC_NETWORK.to_owned()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let c = docker
            .create_container(
                Some(CreateContainerOptions { name: c_name.clone(), platform: None }),
                c_cfg,
            )
            .await
            .expect("create container C");
        docker
            .start_container(&c.id, None::<StartContainerOptions<String>>)
            .await
            .expect("start container C");
        let c_logs = wait_and_logs(&docker, &c.id).await;
        assert!(
            c_logs.contains("exit=0"),
            "container C must have egress on funcnet, logs: {}",
            c_logs
        );

        // Cleanup.
        for id in [&a.id, &b.id, &c.id] {
            let _ = docker
                .stop_container(id, Some(bollard::container::StopContainerOptions { t: 1 }))
                .await;
            let _ = docker
                .remove_container(
                    id,
                    Some(bollard::container::RemoveContainerOptions {
                        force: true,
                        ..Default::default()
                    }),
                )
                .await;
        }
    }

    #[test]
    fn test_shell_quote_basic_and_escaping() {
        // Plain arguments are wrapped in single quotes.
        assert_eq!(shell_quote("pod-42"), "'pod-42'");
        assert_eq!(shell_quote("/usr/local/bin/pod_shim"), "'/usr/local/bin/pod_shim'");
        // Embedded single quotes must be escaped so they cannot break out of the
        // quoting and inject shell syntax (security: pod id / socket path).
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
        // Spaces stay inside a single quote.
        assert_eq!(shell_quote("a b"), "'a b'");
    }

    async fn wait_and_logs(docker: &Docker, id: &str) -> String {
        use futures::StreamExt;
        let _ = docker
            .wait_container(id, None::<bollard::container::WaitContainerOptions<String>>)
            .next()
            .await;
        let mut stream = docker.logs(
            id,
            Some(LogsOptions::<String> {
                follow: false,
                stdout: true,
                stderr: true,
                since: 0,
                until: 0,
                tail: "all".to_owned(),
                timestamps: false,
            }),
        );
        let mut buf = String::new();
        while let Some(item) = stream.next().await {
            if let Ok(output) = item {
                buf.push_str(&output.to_string());
            }
        }
        buf
    }
}
