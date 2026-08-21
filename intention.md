# intention.md — AWS Demo & Pitch-Deck Capture Plan

> Living document. Updated as we execute. The goal: deploy Horserun on a single AWS
> GPU VM as a **live technical demo** (NOT "production" — we avoid over-claiming) and
> capture real screenshots that prove the 4 enterprise claims for a pitch deck.

## 1. Purpose

Deploy the Horserun platform on a **single AWS GPU VM** and capture **real, un-mocked
screenshots** (not staged mockups) that prove the moat:

> **"Serverless, easy-to-deploy inference for AI models — like Vercel for complete
> inference."**

The deck must show the platform is **serverless**, **fast/easy to deploy**, **affordable**,
and delivers **complete inference**.

## 2. What enterprises want → our proof

| Enterprise want | Proof in demo | Screenshot source |
|---|---|---|
| **Low setup time** | One command (`deploy.sh`) builds + runs the full stack in minutes | deploy.sh terminal output |
| **Working faster** | On-demand pod creation / scheduling speed | dashboard pod list + deploy timing |
| **Lower cost** | Cost slide: single VM, run-only-during-demo | cost table (manual slide) |
| **Serverless** | Function pods created on-demand, terminated when idle | `pod_list.html` / `node_list.html` lifecycle |
| **90% efficiency / complete inference** | A real model returns a result through the gateway | inference / chat response |

## 3. VM to launch (Terraform)

- **Region:** `us-east-1`
- **Instance:** `g6.xlarge` — **NVIDIA L4 24GB**, 4 vCPU, 16 GiB RAM, **~$0.81/hr**
  on-demand. Chosen as the budget sweet spot: newest practical generation (2024),
  best $/perf (cheaper than g4dn successor & g5.xlarge), 24GB VRAM (3× the default
  Qwen2.5-Coder-0.5B's 8GB need). CUDA compute capability 8.9 → compatible with the
  nodeagent base `nvidia/cuda:12.5.1`.
  - **Upgrade path:** `g6e.xlarge` (L40S 48GB, ~$1.86/hr) — same generation, 2× VRAM,
    for larger models (up to ~13B). Not needed for the default demo.
- **AMI:** Ubuntu 22.04 x86_64 (default lookup in `deployment/aws/terraform/main.tf`)
- **EBS data volume:** 200 GB gp3 (mounted at `/opt/horserun`)
- **Security group:** SSH(22) + 4000 (gateway) + 1250 (dashboard) + 1260 (Keycloak)
- **Terraform inputs needed:** `key_name`, `subnet_id`

## 4. Launch + bootstrap sequence

1. Commit the repo's pending changes (rebrand + nodeagent) first — see §7.
2. `cd deployment/aws/terraform && terraform init && terraform apply`
   - provide `key_name`, `subnet_id`, (optionally) `instance_type`
3. `ssh` into the instance with `key_name`
4. Transfer the repo + `secrets.env` to the instance
5. `sudo bash deployment/aws/bootstrap-host.sh` → **reboot the instance**
6. `./deployment/aws/deploy.sh` (build → run → healthcheck `:4000` → import
   Qwen2.5-Coder-0.5B)

## 5. The remaining "5%" (GPU checkpoint/restore) — STRETCH GOAL, non-blocking

- **Decision:** checkpoint/restore is a **stretch screenshot**, NOT a blocker. The core
  4 claims are provable without it. Keep it **in scope but AFTER** the core deploy so the
  deck isn't blocked.

### Research findings (verified 2026-08-20) — drive the implementation:

- **`cuda-checkpoint` URL is known & pinnable** (no tag — raw repo binary):
  `https://raw.githubusercontent.com/NVIDIA/cuda-checkpoint/main/bin/x86_64_Linux/cuda-checkpoint`
- **Driver requirement:** `cuda-checkpoint` needs **display driver ≥ 550** (below 550 →
  "Insufficient driver"). `bootstrap-host.sh` installs **nvidia-driver-535 = TOO OLD**.
  **MUST bump to 550+ (ideally 570+) on the VM** for checkpoint to work. This is a new,
  previously-unflagged blocker.
- **GPU-family agnostic** — works on both consumer (RTX 3050) and data-center (T4/A10G/
  L4/L40S) GPUs; gated by driver version, not GPU family.
- **The genuinely hard part is containerized checkpoint** (PID/mount namespace mismatch
  + a known host-hang when killing a restored process). This is the real code gap to solve.

### If attempted on the VM (after core deploy):

1. **Bump driver to ≥ 550** in `deployment/aws/bootstrap-host.sh` (nvidia-driver-535 →
   550+, ideally 570+ line).
2. **Fill the `cuda-checkpoint` download URL** in `deployment/na.Dockerfile:42-53`
   (use the known raw URL; verify arch = x86_64_Linux).
3. Build `criu` from source (Ubuntu 20.04 apt version may be too old; target CRIU ≥ 4.0).
4. Fix the restored-pod data-plane gap in `nodeagent/src/grpc/node_agent_svc.rs`
   (`handle_restore`: restore must re-create the `funcpod_<id>` container + TSOT socket),
   and handle the container PID/mount-namespace + restored-process-teardown concerns.
5. `make nadeploy` → test snapshot/resume on a real GPU workload.

- **Payoff:** pod **snapshotted → resumed** = powerful serverless cold-start proof.
- Do NOT let this delay the core demo / deck.

## 6. Exact screenshots to capture (real, not mocked)

1. **Low setup time:** full `deploy.sh` output — build → run → "API gateway is healthy"
   → "Deploy complete."
2. **Serverless stack up:** `docker compose ps` / dashboard home showing svc + dashboard
   + postgres + nodeagent + keycloak running.
3. **Serverless pod lifecycle:** dashboard `pod_list.html` — a pod created on-demand, then
   terminated when idle; plus `node_list.html` showing registered nodes.
4. **Complete inference:** a real inference/chat result through the gateway (`/catalog` →
   an endpoint → response). Qwen2.5-Coder-0.5B.
5. **Easy deploy surface:** Keycloak login (`:1260`) + admin dashboard (`:1250`) showing the
   model catalog.
6. **Affordable (manual slide):** cost table — instance $/hr, "demo runs only during pitch,"
   shutdown between sessions.

## 7. Pre-req gate BEFORE AWS

- **Commit the repo** — there are ~99 uncommitted changes (rebrand + nodeagent) in the
  working tree. The VM must build from a complete tree.
- Have `secrets.env` with real values (`openssl rand -hex 16` for DB/Keycloak passwords,
  `uuidgen` for `HORSERUN_ADMIN_APIKEY`).
- Lower CPU sizing for the **4-vCPU g6.xlarge** instance in `secrets.env` (defaults are
  20 CPUs/service, tuned for large on-prem boxes):
  ```
  PLATFORM_CPUS=2
  NA_CPUS=2
  PROXY_CPUS=2
  PROXY_ALLOC_MEMORY=8Gi
  PROXY_ALLOC_MEMORY_2M=2Gi
  PROXY_CACHE_MEMORY=2Gi
  PROXY_ALLOC_CPU=4
  ```
  (g6.xlarge = 4 vCPU / 16 GiB RAM — keep total allocated CPUs ≤ 3–4 and RAM within 16 GiB.)
- **Network posture:** demo runs behind a **trusted/private network** (compose falls back to
  built-in defaults; no real secrets exposed). If exposed publicly, set real secrets and
  harden per `AGENTS.md` (Cloudflare in front of 4000/1250 restricted to Cloudflare IPs).

## 8. Post-demo teardown (save cost)

- Shut down the instance when not demoing (`aws ec2 stop-instances`) to stop the hourly GPU
  charge.
- After the deck is done: `terraform destroy` (or delete the instance + EBS volume) so no
  lingering resources accumulate AWS cost.

## 9. Definition of done

- The 4 enterprise claims are provable from **real screenshots** captured on the AWS VM.
- Deck can show: one-command deploy, serverless pod lifecycle, working inference, cost slide.
- (Stretch) checkpoint/restore screenshot if stable.
- VM torn down / stopped after capture to control cost.
