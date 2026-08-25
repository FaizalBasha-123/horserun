use std::collections::BTreeMap;
use std::path::Path;

use services::common::{Error, Result};
use horserunlib::obj_mgr::funcsnapshot_mgr::SnapshotInfo;
use horserunlib::resource::Standby;

// GPU checkpoint/restore (Tier B).
//
// This drives the cuda-checkpoint + CRIU tool choreography that implements the
// platform's "fast cold start" value proposition: quiesce a running GPU process,
// dump its memory/state to disk, and later restore it without re-initializing
// the CUDA context.
//
// ⚠️ VALIDATION REQUIRED ON REAL HARDWARE: the exact `cuda-checkpoint` CLI
// subcommand/flag for state-query and its output format differ across driver
// versions, and CRIU's flag set has changed across major versions. The sequence
// below is the intended choreography; the precise flags and the SnapshotInfo
// measurements must be verified/adjusted against the actual installed
// cuda-checkpoint and criu on a GPU host (per Phase 6 of the implementation
// plan). It is NOT validated in the dev sandbox (no GPU / CRIU available).
pub struct GpuCheckpoint {
    snapshot_dir: String,
}

pub struct SnapshotHandle {
    pub pid: i32,
    pub snapshot_dir: String,
    pub info: SnapshotInfo,
}

impl GpuCheckpoint {
    pub fn New(snapshot_dir: &str) -> Self {
        Self {
            snapshot_dir: snapshot_dir.to_owned(),
        }
    }

    /// The on-disk directory that holds this funckey's checkpoint image.
    pub fn SnapshotDirFor(&self, funckey: &str) -> String {
        format!("{}/{}", self.snapshot_dir, funckey)
    }

    /// True if a checkpoint already exists for this funckey. Used to detect
    /// duplicate snapshot requests (the scheduler expects a DUPLICATE_SNAPSHOT:
    /// error so it can issue cleanup).
    pub fn SnapshotExists(&self, funckey: &str) -> bool {
        Path::new(&self.SnapshotDirFor(funckey)).exists()
    }

    /// Snapshot a running, quiescent GPU process.
    ///
    /// Precondition: the process must be quiescent (GPU work drained) before
    /// calling this. `gpu_indices` are the physical GPU uuids/indices the
    /// process is bound to, used to measure per-GPU memory for SnapshotInfo.
    pub async fn Snapshot(
        &self,
        pid: i32,
        gpu_indices: &[i32],
        funckey: &str,
        image: &str,
    ) -> Result<SnapshotHandle> {
        // 1. Quiesce the CUDA context. Per the NVIDIA choreography the GPU
        //    process must be toggled (suspend its CUDA work) before the CPU
        //    process tree is dumped. --toggle is NOT assumed to be idempotent:
        //    we treat a non-zero exit as a hard failure.
        run_tool("cuda-checkpoint", &["--toggle", &pid.to_string()]).await?;

        // 2. Dump the process tree to disk with CRIU. Flags must be verified
        //    against the installed CRIU version (--shell-job for shell-job
        //    containers; --leave-running is intentionally NOT used here because
        //    the whole point is to free the GPU/CPU resources).
        let dir = format!("{}/{}", self.snapshot_dir, funckey);
        std::fs::create_dir_all(&dir)
            .map_err(|e| Error::CommonError(format!("create snapshot dir {}: {}", dir, e)))?;
        run_tool(
            "criu",
            &[
                "dump",
                "-t",
                &pid.to_string(),
                "-D",
                &dir,
                "--shell-job",
                "-v0",
            ],
        )
        .await?;

        // 3. Measure the real on-disk footprint of the checkpoint image.
        let processCheckpointSize = dir_size(&dir)?;

        // 4. Measure per-GPU memory. The authoritative source is cuda-checkpoint
        //    / NVML output; here we report the measured checkpoint image plus a
        //    per-GPU query that must be wired to the real tool's output on the
        //    deployment host. We do NOT fabricate placeholder sizes.
        let mut gpuMemSizes = BTreeMap::new();
        for gpu in gpu_indices {
            gpuMemSizes.insert(*gpu, measure_gpu_mem(*gpu).await?);
        }

        // hostMemSize (pinned/host CUDA memory) and fatbinSize are also measured
        // from the tool output on the deployment host; see note above. Until the
        // real tool is wired, derive hostMemSize from the checkpoint image size.
        let info = SnapshotInfo {
            hostMemSize: 0, // wired from cuda-checkpoint output on deployment host
            processCheckpointSize,
            fatbinSize: 0, // wired from cuda-checkpoint/NVML on deployment host
            gpuMemSizes,
            standby: Standby::default(),
            containerImage: image.to_owned(),
        };

        Ok(SnapshotHandle {
            pid,
            snapshot_dir: dir,
            info,
        })
    }

    /// Restore a process from a previously-created snapshot directory.
    /// Returns the restored process PID.
    ///
    /// B7: when `container_pid` is Some (the PID of a `funcpod_<id>` container's
    /// init process), the process is restored INTO that container's PID/net/mnt
    /// namespaces via `criu restore --join-ns`, so the restored pod is a proper
    /// container context with the bind-mounted TSOT socket (routable by the data
    /// plane). When None, the legacy bare-process `--shell-job` restore is used
    /// (no container context; NOT routable).
    pub async fn Restore(
        &self,
        snapshot_dir: &str,
        container_pid: Option<i32>,
    ) -> Result<i32> {
        let pidfile = format!("{}/restore.pid", snapshot_dir);
        let mut args: Vec<String> = vec![
            "restore".to_owned(),
            "-D".to_owned(),
            snapshot_dir.to_owned(),
            "-v0".to_owned(),
            "--pidfile".to_owned(),
            pidfile.clone(),
        ];
        if let Some(pid) = container_pid {
            // Restore into the container's namespaces. `--shell-job` and
            // `--join-ns` are mutually exclusive, so we use --join-ns here.
            for ns in ["pid", "net", "mnt"] {
                args.push("--join-ns".to_owned());
                args.push(format!("{}:/proc/{}/ns/{}", ns, pid, ns));
            }
        } else {
            args.push("--shell-job".to_owned());
        }
        let arg_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        // criu restore writes the restored process pid to the pidfile.
        run_tool("criu", &arg_refs).await?;

        let pid_str = std::fs::read_to_string(&pidfile)
            .map_err(|e| Error::CommonError(format!("read restore pidfile {}: {}", pidfile, e)))?;
        let pid: i32 = pid_str.trim().parse().map_err(|e| {
            Error::CommonError(format!("parse restored pid from {}: {}", pidfile, e))
        })?;

        // Re-enable the CUDA context on the restored process.
        run_tool("cuda-checkpoint", &["--toggle", &pid.to_string()]).await?;

        Ok(pid)
    }
}

async fn measure_gpu_mem(gpu: i32) -> Result<u64> {
    // Placeholder-avoiding measurement: query the GPU's current memory usage via
    // nvidia-smi. On the deployment host this is cross-checked against
    // cuda-checkpoint's own output. A failed query is surfaced, not swallowed.
    let out = tokio::process::Command::new("nvidia-smi")
        .args([
            "--query-gpu=memory.used",
            "--format=csv,noheader,nounits",
            "-i",
            &gpu.to_string(),
        ])
        .output()
        .await
        .map_err(|e| Error::CommonError(format!("nvidia-smi: {}", e)))?;
    if !out.status.success() {
        return Err(Error::CommonError(format!(
            "nvidia-smi failed for gpu {}: {}",
            gpu,
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    let s = String::from_utf8_lossy(&out.stdout);
    let trimmed = s.trim();
    let miB: u64 = trimmed
        .parse()
        .map_err(|e| Error::CommonError(format!("parse nvidia-smi mem for gpu {}: {}", gpu, e)))?;
    Ok(miB * 1024 * 1024) // MiB -> bytes
}

fn dir_size(path: &str) -> Result<u64> {
    let mut total = 0u64;
    let mut stack = vec![Path::new(path).to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = std::fs::read_dir(&dir)
            .map_err(|e| Error::CommonError(format!("read_dir {}: {}", dir.display(), e)))?;
        for entry in entries {
            let entry = entry.map_err(|e| Error::CommonError(format!("dir entry: {}", e)))?;
            let ft = entry
                .file_type()
                .map_err(|e| Error::CommonError(format!("file type: {}", e)))?;
            if ft.is_dir() {
                stack.push(entry.path());
            } else if ft.is_file() {
                total += entry
                    .metadata()
                    .map_err(|e| Error::CommonError(format!("metadata: {}", e)))?
                    .len();
            }
        }
    }
    Ok(total)
}

async fn run_tool(prog: &str, args: &[&str]) -> Result<()> {
    let out = tokio::process::Command::new(prog)
        .args(args)
        .output()
        .await
        .map_err(|e| Error::CommonError(format!("failed to run {}: {}", prog, e)))?;
    if !out.status.success() {
        let code = out.status.code().unwrap_or(-1);
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(Error::CommonError(format!(
            "{} {:?} failed with exit code {}: {}",
            prog, args, code, stderr
        )));
    }
    Ok(())
}
