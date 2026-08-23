# Horserun on AWS GPU — Deployment Runbook

End-to-end bring-up of the Horserun platform on a single AWS GPU instance, from a
fresh Ubuntu host to a running stack with the default model imported.

## Layout

```
deployment/aws/
├── README.md                 # this file
├── bootstrap-host.sh         # one-time host preparation
├── build_images.sh           # build the horserun docker images (svc/dash/db)
├── deploy.sh                 # full bring-up: build -> make run -> healthcheck -> import
├── import_default_model.sh   # import config/Qwen2.5-Coder-0.5B.json into the catalog
└── terraform/                # minimal infra-as-code (EC2 + SG + data volume)
```

## Prerequisites

- An AWS account with a GPU-enabled instance type, e.g. `g4dn.2xlarge`
  (8 vCPUs, 1×T4 16GB) or `g5.2xlarge` (8 vCPUs, 1×A10G 24GB).
- Ubuntu 22.04 (jammy) AMI (matching `lsb_release -sr` assumptions).
- Terraform CLI (only if you use `terraform/`).
- A local `secrets.env` file created from the repo root `.env.example`
  (see "Secrets" below). Not strictly required for a local/dev bring-up
  because compose falls back to built-in defaults, but **required** for any
  deployment exposed beyond a trusted network.

## Quick start

```sh
# On your workstation, once
cd horserun
cp .env.example secrets.env        # fill in real values, chmod 600
chmod 600 secrets.env

# On the fresh AWS GPU host (transfer repo + secrets.env there first)
sudo bash deployment/aws/bootstrap-host.sh
./deployment/aws/deploy.sh
```

`deploy.sh` will:
1. Run `build_images.sh` (wraps `make svcdeploy`, `make dash`, `make db`).
2. Run `make run` (source `secrets.env` first so overrides apply).
3. Wait for the API gateway healthcheck on `:4000`.
4. Run `import_default_model.sh` to import the Qwen2.5-Coder-0.5B model spec.

## Secrets

Never commit real secrets. Create `secrets.env` from `.env.example` and source
it before running `make run`:

```sh
set -a; source secrets.env; set +a; make run
```

`make run` writes a transient `.env` for `docker compose` that interpolates the
override values (falling back to built-in defaults for anything unset), then
removes it. `secrets.env` and `.env` are both gitignored.

Generate strong values:

```sh
openssl rand -hex 16   # for the *_DB_PASSWORD and KEYCLOAK_CLIENT_SECRET
uuidgen                # for HORSERUN_ADMIN_APIKEY
```

## Resource sizing for small instances

The compose defaults (`PLATFORM_CPUS=20`, `NA_CPUS=20`, `PROXY_CPUS=20`) are
tuned for large on-prem boxes (60 vCPUs total). On an 8-vCPU AWS instance set
these in `secrets.env` so the sum stays under the host vCPU count, e.g.:

```sh
PLATFORM_CPUS=2
NA_CPUS=2
PROXY_CPUS=2
PROXY_ALLOC_MEMORY=8Gi
PROXY_ALLOC_MEMORY_2M=2Gi
PROXY_CACHE_MEMORY=2Gi
PROXY_ALLOC_CPU=4
```

## Terraform (optional)

Minimal infrastructure-as-code: one EC2 instance, one security group, one EBS
data volume. See `terraform/README.md` (or the `variables.tf` comments) for
inputs. By default it does **not** build or run anything on the host; you still
run `bootstrap-host.sh` and `deploy.sh` on the instance afterwards.

## Known gaps

1. `horserun/horserun_na:${NA_VERSION}` (nodeagent) is built from source via
   `make nadeploy` (`deployment/na.Dockerfile`), with nodeagent + pod_shim compiled
   in-image (option C) so the binaries ABI-match the focal runtime. The
   `cuda-checkpoint` binary is downloaded and SHA256-pinned, and CRIU 4.0 is built
   from source. GPU checkpoint/restore correctness (cuda-checkpoint + CUDA state +
   the restored-pod data-plane wiring) still needs validation on a real GPU host.
2. Stripe billing is metering-only by default (`ENFORCE_BILLING=false`) until
   real keys are set in `secrets.env`.
3. No CI/registry push flow — images are built directly on the target host
   (matches the existing Makefile's local-build design). A registry-based flow
   is a follow-up if reproducible/faster redeploys are needed.
4. The Keycloak `horserun` realm is imported at startup from `horserun-realm.json`
   (`--import-realm`); `deploy.sh` adds the VM's detected IP to the `infer_client`
   redirect allow-list so login works regardless of the launch-time public IP.
   For browser access the dashboard's `KEYCLOAK_URL` falls back to
   `http://<LOCAL_IP>:1260/authn` — set `KEYCLOAK_URL` (and `HORSERUN_APIGW_ADDR`)
   in `secrets.env` to the public-facing host if accessing over a public IP.

## Firewall / security

`bootstrap-host.sh` configures UFW to allow only SSH and the service ports the
stack actually needs (4000, 1250, 1260, 2379, 5431-5433). Harden further for
production per `AGENTS.md`:

- Keep the Postgres ports (5431-5433) and etcd (2379/2380) **closed** to the
  public internet.
- Consider fronting 4000/1250 with Cloudflare and restricting the SG to
  Cloudflare's published IP ranges.
- Disable SSH password auth and use keys only.
