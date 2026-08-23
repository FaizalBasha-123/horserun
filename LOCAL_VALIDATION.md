# Local Laptop Validation Plan (exact, for another opencode instance)

**Scope:** De-risk the CPU/data-plane parts of the "5%" on a local laptop (16GB RAM,
RTX 3050 8GB), so only the GPU-specific parts remain for AWS. The laptop's findings
(code changes, working mechanisms) are committed and carried to AWS.

**Owner / executor:** another opencode instance on the laptop. This file is the exact
runbook + verification gates.

---

## 0. Setup: solve the glibc problem FIRST (the gate)

This is the gate for everything, because the laptop will build the nodeagent.

### The problem (confirmed in code)
- `make nadeploy` builds `nodeagent` + `pod_shim` on the host (Makefile:59-67), then
  COPYs them into `deployment/na.Dockerfile` = Ubuntu 20.04 → glibc 2.31.
- If the laptop host is Ubuntu 22.04 (glibc 2.35), the built binaries reference
  glibc 2.34+ and crash inside the 20.04 container (`GLIBC_2.34 not found`).

### Versions required
| Component | glibc | How to match |
|---|---|---|
| Nodeagent container base (focal) | 2.31 | Build nodeagent/pod_shim against glibc ≤ 2.31 |
| Laptop host (Ubuntu 22.04) | 2.35 | ❌ Too new by itself |

### Resolution — OPTION (C), chosen (in-image build)
Patch `deployment/na.Dockerfile` to build `nodeagent` + `pod_shim` **inside the image**
using a Rust toolchain build stage. This:
- Removes the host-glibc coupling entirely (binary is compiled against the focal
  glibc 2.31 inside the image).
- Mirrors the `svc` build approach already in the codebase.
- Fixes the issue **permanently for both the laptop AND AWS** (correct long-term fix).

`make nadeploy` must then NOT build on the host; it stages the source + Dockerfile and
lets the Dockerfile build the binaries. Alternative options (A) build-in-20.04-container
and (B) install Ubuntu 20.04 on the laptop are recorded below for reference but are NOT
the chosen path.

> **Discipline:** never mock or hand-wave. If a build stage fails or a reference is
> unresolved, call it out explicitly and record it in the status tracker (Part F of
> `REBRAND_INFERX_TO_HORSERUN.md` / the tracker in `intention.md`).

### Laptop resource reservation
Reserve ~2 CPU + ~2GB RAM for the Linux host/container runtime; dedicate the rest
(14GB RAM, remaining cores) to the build + validation.

---

## 1. B1 — Driver bump (535→550+/570+)

**Why:** `cuda-checkpoint` fails with "Insufficient driver" below 550.

**Do:**
- Install NVIDIA driver ≥ 550 (ideally 570+) on the laptop host (via NVIDIA repo /
  `ubuntu-drivers`).
- Verify: `nvidia-smi` shows ≥550; reboot if needed.
- Patch `deployment/aws/bootstrap-host.sh:53` `nvidia-driver-535` → a 550+/570+
  package (keep in sync with laptop test).
- Commit: the `bootstrap-host.sh` driver bump.

---

## 2. B2 — cuda-checkpoint URL + checksum

**Why:** binary URL is a commented placeholder in `deployment/na.Dockerfile:42-53`;
needs a fixed, reproducible reference.

**Do:**
- Download `https://raw.githubusercontent.com/NVIDIA/cuda-checkpoint/main/bin/x86_64_Linux/cuda-checkpoint`.
- Compute SHA256 checksum; run `cuda-checkpoint --help` → record the driver-tied
  version it reports.
- On the laptop with the B1 driver, run `cuda-checkpoint --toggle` against a tiny CUDA
  process to confirm it works on the 3050.
- Patch `deployment/na.Dockerfile` to uncomment the download, pin by checksum (note:
  no version tag exists for cuda-checkpoint — releases/tags are empty, so checksum
  pinning is the honest, reproducible choice), and document the reported version.
- Commit: `deployment/na.Dockerfile` changes + a recorded checksum/version.

---

## 3. B3 — criu build from source (≥ 4.0)

**Why:** Ubuntu 20.04 apt `criu` is too old; 570+ driver integrates with CRIU ≥ 4.0.

**Do:**
- Build criu 4.x from source on Ubuntu (CPU-only, fully de-risked locally).
- Verify `criu --version` ≥ 4.0.
- Patch `deployment/na.Dockerfile` to add a criu-from-source build stage.
- Commit: `deployment/na.Dockerfile` criu stage.

---

## 4. B5 — pod_shim launch mechanism (the biggest unknown — CPU-only, test locally)

**Why:** pod_shim never auto-starts in a container (`deployment/na.Dockerfile:57-59`
bakes it into the nodeagent image, but no function-image Dockerfile injects it into
entrypoint/commands). Without it, NO pod is routable.

**Do (option (a), chosen):**
- Design the mechanism: nodeagent sets the func container entrypoint/command to run
  `pod_shim <pod_id> <tsot_socket_path>` alongside the function server (merge carefully
  so the function still runs).
- Implement in `nodeagent/src/runtime/docker.rs` (entrypoint/command construction;
  see the existing `entrypoint:`/`cmd:` construction at docker.rs:171-179, 373, 414, 447).
- Test with a tiny CPU workload / mock on the laptop:
  1. Start nodeagent (with Docker), create a func pod container.
  2. Confirm `pod_shim` connects to the TSOT seqpacket socket.
  3. Confirm it sends `PodRegister` and `PodTable.Register(ip, handle)` fires
     (`nodeagent/src/dataplane/tsot_pod_socket.rs:70-111` — NOTE: the plan's original
     path was `nodeagent/src/tsot_pod_socket.rs`; the file actually lives under
     `nodeagent/src/dataplane/`).
  4. Open a connection through the muxer and confirm it routes end-to-end (fd hand-off).
- Commit: `nodeagent/src/runtime/docker.rs` + any function-image Dockerfile/Makefile
  changes.

---

## 5. B7 — in-container criu dump/restore mechanics (CPU-side)

**Why:** current criu restore runs as a bare `--shell-job` process in the nodeagent's
namespace (`nodeagent/src/runtime/gpu_checkpoint.rs:122-137`), not inside the
container — so routing can't work.

**Do:**
- First test criu alone (no cuda-checkpoint, no GPU) with a non-GPU process:
  dump/restore inside a container's PID/net/mnt namespaces.
- Validate the namespace choreography: dump the process tree in-container, restore it
  back into the container context.
- Adjust `nodeagent/src/runtime/gpu_checkpoint.rs` Snapshot/Restore flags for
  in-container restore.
- Commit: `nodeagent/src/runtime/gpu_checkpoint.rs` flag/namespace changes.

---

## 6. B4 + B6 — Rust code changes (compile + unit test locally)

**Do:**
- **B4:** populate `SnapshotInfo.containerImage` / `SnapshotMeta.imagename` at snapshot
  time (`nodeagent/src/pod_reporter.rs` `build_snapshot` at :142, currently
  `imagename: String::new()` at :157; `nodeagent/src/runtime/gpu_checkpoint.rs`
  `containerImage: String::new()` at :110).
- **B6:** rework `handle_restore` (`nodeagent/src/grpc/node_agent_svc.rs:207-273`) to
  restore into a `funcpod_<id>` container context, then ensure
  `pod_table.Register(ip, handle)` fires so the restored pod is routable. (The current
  KNOWN GAP is documented in the comment at `node_agent_svc.rs:201-205`.)
- Run: `cargo build --workspace`, `cargo test -p nodeagent`,
  `cargo clippy -p nodeagent --no-deps -- -D warnings` (the `nodeagent-check` gate in
  the Makefile).
- Test B6's PodTable wiring locally (CPU) without a real GPU.
- Commit: the Rust changes.

---

## 7. What to commit (the deliverable)

Every change above must be committed so AWS builds from a fixed tree:
- `deployment/na.Dockerfile` (cuda-checkpoint + checksum, criu stage, in-image build)
- `deployment/aws/bootstrap-host.sh` (driver bump)
- `nodeagent/src/runtime/docker.rs` (B5 pod_shim mechanism)
- `nodeagent/src/runtime/gpu_checkpoint.rs` (B7 criu flags)
- `nodeagent/src/grpc/node_agent_svc.rs` (B6 restore)
- `nodeagent/src/pod_reporter.rs` (B4 metadata)
- Any new function-image Dockerfile for pod_shim injection

---

## 8. What's deferred to AWS (GPU-specific only)

- **B8:** scheduler↔nodeagent GPU accounting against the L4 (3050 ≠ L4, VRAM/arch differ).
- **B9:** full GPU snapshot→restore (cuda-checkpoint + CUDA state) + the host-hang risk
  (upstream issue #53) — must be proven on the real L4 with the vLLM/Qwen workload. Also
  the compose full-stack build + the 4 core screenshots + EBS data-volume mount.

---

## Honest bottom line

- **Local is high-value** for B1, B2, B3, B5, B7 (CPU-side), B4/B6 (compile/test) —
  free, fast, and de-risks the highest-unknown (B5 pod_shim) which needs zero GPU.
- **The glibc mismatch must be solved first** (in-image build, option C) — otherwise the
  nodeagent binary won't even start in the 20.04 container.
- **Full GPU checkpoint/restore (B9) + B8 cannot be validated locally** (3050 ≠ L4) —
  those remain on AWS.
