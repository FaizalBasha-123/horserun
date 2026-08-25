# InferX → Horserun Rebrand — Complete Change Map

> **SINGLE SOURCE OF TRUTH** for the full `inferx` → `horserun` platform rename.
>
> This is a **coordinated multi-layer refactor, NOT a `sed` find-and-replace.** The
> name `inferx` appears in **~2300 raw occurrences across ~404 files**, in multiple
> case variants, spanning **5 functional layers**. Many references are **semantic
> identifiers with cross-layer dependencies** — changing one side of a coupling
> group without the other silently breaks auth, tenant isolation, DB queries, or
> container scheduling.
>
> **Rule for every session:** read this file before touching ANY file that contains
> `inferx`. Never rename one side of a coupling group alone. Use Part D (execution
> order) and Part F (status tracker) to know where to resume. Never re-derive this
> map from scratch — it is already exhaustive and verified.
>
> **Baseline (captured 2026-08-17):**
> - `inferx` (lowercase): **2072** occurrences
> - `InferX` (title case): **205** occurrences
> - `INFERX` / `INFERX_` (upper case): **64** occurrences
> - `inferx_admin`: **137** occurrences
> - Files containing `inferx`: **404**
>
> **On-disk rename (2026-08-25, post-rebrand):** the internal crate/module
> directories `ixshare/` and `ixctl/` were renamed to `services/` and `ctl/`
> on disk, and the `ixshare` crate → `services`, `ixctl` bin → `ctl`, the
> `ixmeta` proto package/module → `meta`, and the `ixproxy`/`IxProxy` gRPC
> service → `proxy`/`Proxy` (RUN_SERVICE string contract: `IxProxy` → `Proxy`).
> All `ixshare/src/...` and `ixctl/...` line citations below now map to
> `services/...` and `ctl/...` on disk; all `ixshare::` → `services::`,
> `crate::ixmeta` → `crate::meta`, `IxMetaService` → `MetaService`,
> `IxProxyService` → `ProxyService`. The citations themselves are preserved
> as the historical change map.

---

## Part A — Target mapping (the "what everything becomes")

| Old | New | Layer |
|---|---|---|
| `inferx` (tenant / namespace string literal) | `horserun` | Rust, dashboard, k8s |
| `inferx_admin` / `inferxadmin` (admin username) | `horserun_admin` | Rust, dashboard, Keycloak |
| `InferX` (product/branding) | `Horserun` | docs, dashboard UI, README |
| `inferxlib` (Rust crate + dir) | `horserunlib` | Cargo, Rust source |
| `/opt/inferx` (host filesystem root) | `/opt/horserun` | Rust consts, compose, Makefile, k8s, scripts, config JSONs |
| `inferx/inferx_*` (Docker images) | `horserun/horserun_*` | compose, Makefile, k8s |
| `inferx_platform` / `inferx_na` / `inferx_proxy` / `inferx_dashboard` (containers) | `horserun_*` | compose |
| realm `inferx` (Keycloak) | `horserun` | realm JSON, compose, k8s, ixctl, nodeconfig, dashboard |
| `inferx-realm.json` (filename) | `horserun-realm.json` | repo root |
| `inferx.net` / `*.inferx.io` domains | `horserun.upcraftsolutions.com` | Rust consts, k8s ingress, dashboard, nodeconfig, realm, docs |
| `inferx_revenue_share_pct` (DB column) | `horserun_revenue_share_pct` | SQL + Rust |
| `X-Inferx-Timeout` (HTTP header) | `X-Horserun-Timeout` | dashboard JS + Python |
| `createInferxInferenceController` (JS global) | `createHorserunInferenceController` | dashboard JS + templates |
| `inferx-gateway` (service.name) | `horserun-gateway` | Rust metrics |
| `INFERX_*` env vars (e.g. `INFERX_ADMIN_APIKEY`) | `HORSERUN_*` | compose, Makefile, .env, k8s, Rust, dashboard |
| `inferx` Docker runtime (daemon.json) + `/opt/inferx/bin/inferx` binary | `horserun` / `/opt/horserun/bin/horserun` | daemon.json, script |
| `script/inferx_clean.sh` (filename) | `script/horserun_clean.sh` | script |

---

## Part B — Cross-layer dependency groups (the critical "if X → then Y" matrix)

> **NEVER change one side of a group alone.** These are verified coupling groups.
> A partial change is worse than no change — it produces silent runtime failures.

### Group 1 — Platform tenant string `"inferx"`
The internal platform tenant. Renaming the value changes the persisted tenant key
in etcd/object-store and the URL paths the dashboard hits.

- **Rust consts (all = `"inferx"`):** `ixshare/src/gateway/gw_obj_repo.rs:63`,
  `http_gateway.rs:122`, `http_gw.rs:47`, `http_gw_external.rs:22`,
  `scheduler/scheduler_handler.rs:107`, `state_svc/admission.rs:29`
  (companion `PLATFORM_SHARED_NAMESPACE = "endpoint"` at :64/:123/:23/:48/:108/:30).
- **Hardcoded literals in Rust:** `func_agent_mgr.rs:398`
  (`worker.physical_tenant == "inferx"`), `external_endpoint.rs:740`
  (`"owned_by": "inferx"`), `http_gateway.rs:4750` (`"owned_by": "inferx"`),
  `http_gw.rs:2406` + `admission.rs:507/513` + `scheduler_handler.rs:6210/6222/6227` (tests).
- **Dashboard `"inferx"` tenant passed to gateway API:** `app.py:6347, 6363, 6487,
  6543, 6584, 6585, 6597, 8953` (produce `/func/.../inferx/endpoint/...` and
  `/objects/funcstatus/inferx/endpoint/...`).
- **Dashboard tenant literals:** `app.py:9090` (`"tenant": "inferx"`),
  `app.py:9094` (`"func_tenant": "inferx"`), `endpoint_detail.html:532`
  (`('inferx' if is_admin_view else ...)`), `admin_skill_template_create.html:113/125`.
- **Gateway backend:** a `horserun` tenant with the same `endpoint` funcs must
  exist, else endpoint listing/detail pages break.
- **Note:** the gateway creates this tenant at runtime via `CreateOnboardTenant`
  (`http_gw.rs:1291`) and `CreateOnboardNamespace` (`:1296`), so no SQL seed
  migration is needed for the tenant itself — just change the constant + all
  literals consistently.

### Group 2 — Admin identity `inferx_admin` / `inferxadmin`
Exact-string username matches. Renaming requires the Keycloak realm user to exist
with the new name, and every checker to match.

- **Rust:** `ixshare/src/gateway/auth_layer.rs:301`
  (`pub const INERX_ADMIN: &str = "inferx_admin";` — note the misspelled `INERX`),
  used at `auth_layer.rs:335, 367, 1025`.
- **Dashboard:** `app.py:1190` (`username in ('inferx_admin','inferxadmin')`),
  `app.py:1247` (`session['username'] == 'inferx_admin'`), plus `is_inferx_admin_user`
  at `app.py:1188` and `has_inferx_admin_role` at `app.py:1225`.
- **Templates:** `base.html:934` (`username === 'inferx_admin'`),
  `admin.html` `is_inferx_admin_user(roles)` JS mirror (~line 3077, comment says
  "Match dashboard/app.py::has_inferx_admin_role()").
- **Keycloak:** the admin user(s) in the realm must be created with the new name.
- **System-tenant admin model (functional part of this):** `app.py:1233`
  (`tenant == 'system'`), `base.html:740`, `admin.html:4235`, `admin.html:7674`
  (`IsAdmin(roles, "system", "")`).

### Group 3 — Keycloak realm name `inferx`
Must match in EVERY consumer or auth breaks.

- **Realm file:** `inferx-realm.json:3` (`"realm": "inferx"`), roles
  `"default-roles-inferx"` at `:51, :349`, account/admin console base URLs at
  `:402/:407/:433/:438/:632/:637`. Filename itself must be renamed.
- **compose:** `docker-compose.yml:229`, `docker-compose_blob.yml:234`
  (`KEYCLOAK_REALM_NAME=inferx`).
- **k8s:** `k8s/dashboard.yaml:26`, `k8s/dashboard-nb.yaml:26`, `k8s1/dashboard.yaml:26`
  (`KEYCLOAK_REALM_NAME` name; value `"inferx"` at :27), and `k8s/gateway.yaml:41`, `k8s1/gateway.yaml:39`
  (`KEYCLOAK_REALM`).
- **Rust:** `ixctl/main.rs:128` and `:134` (`"{}/realms/inferx/..."`).
- **nodeconfig:** `node.json:44`, `node1.json:44`, `node3.json:44`, `node4.json:44`,
  `node_blob.json:45` (`"realm": "inferx"`).
- **Dashboard:** `app.py:244` (`KEYCLOAK_REALM_NAME` default `"inferx"`).
- **Docs:** `doc/keycloak.md:19` (token URL `realms/inferx`).
- **Keycloak quickstart guide (MANUAL setup, NOT the imported realm file):**
  `k8s1/KEYCLOAK_QUICKSTART.md:36,41` client ID `inferx_client`, `:23` password `inferx!`.
  This realm/client is created by hand per the guide. Rename client `inferx_client` → `horserun_client`
  and the `inferx!` password. NOTE: `inferx_client` is NOT present in `inferx-realm.json` (0 matches)
  — it is a separately-created client, distinct from the `infer_client` used in compose/k8s.

### Group 4 — DB column `inferx_revenue_share_pct`
Renamed together or the gateway SQLx query fails at runtime.

- **SQL:** `dashboard/sql/secret.sql:220`, `dashboard/sql/migrate_skills.sql:31`.
- **Rust SELECTs (by name):** `ixshare/src/gateway/secret.rs:2169, 2228, 2512`
  (`s.inferx_revenue_share_pct::FLOAT8 AS inferx_revenue_share_pct`).
- **Rust struct fields:** `ixshare/src/gateway/secret.rs:286, 317, 425`
  (`pub inferx_revenue_share_pct: f64`).
- **Greenfield deploy (no data):** edit the CREATE TABLE / migration files directly.
  No ALTER migration needed.

### Group 5 — HTTP header `X-Inferx-Timeout`
Client and server must use the identical header name.

- **JS:** `dashboard/static/inference.js:1335, 1455, 1536`.
- **Python:** `dashboard/app.py:10766` (reads header), plus helper
  `parse_inferx_timeout_seconds` at `app.py:10434`.

### Group 6 — JS global `createInferxInferenceController`
Renaming the global requires updating all call sites.

- **Definition:** `dashboard/static/inference.js:1752`
  (`window.createInferxInferenceController = createInferenceController`).
- **Call sites:** `dashboard/templates/func.html:862, 1399`,
  `func_user.html:1066`, `endpoint_detail.html:542`.

### Group 7 — Annotation / domain keys
Kubernetes-style keys the scheduler writes as pod annotations.

- **Rust consts:** `inferxlib/src/obj_mgr/func_mgr.rs:28`
  (`FUNCPOD_TYPE = "funcpod_type.inferx.io"`), `:29`
  (`FUNCPOD_FUNCNAME = "func_name.inferx.io"`), `ixshare/src/consts.rs:17`
  (`AnnotationNodeMgrNode = "node.inferx.net"`).
- **Consumed at:** `ixshare/src/scheduler/scheduler_handler.rs:5017, 5021`
  (write pod annotations for K8s).
- **Domain `model.inferx.net`:** `dashboard/app.py:8056`
  (`"https://model.inferx.net/funccall/{tenant}/{namespace}/{funcname}/v1"`),
  `integration/opencode.json:8` (baseURL — must match app.py template string).
- **`service.name`:** `ixshare/src/gateway/metrics.rs:48`
  (`"inferx-gateway"`).

### Group 8 — Host filesystem root `/opt/inferx`
The single largest rename. Changing it requires every mount, every cp/rm, every
config path to change atomically, or containers lose config/bin/logs.

- **Rust path constants:** `ixshare/src/consts.rs:42` (BASE_DIR), `:56`
  (TSOT_SOCKET_PATH), `:57` (TSOT_GW_SOCKET_PATH); `ixshare/src/node_config.rs:31`
  (SNAPSHOT_DIR), `:32` (KB_DIR), `:177` (`/opt/inferx/config/node.json`);
  `ixshare/src/gateway/http_gateway.rs:125` (SKILLS_ROOT_DIR); `inferxlib/src/print.rs:71-73,190`;
  `ixshare/src/print.rs:241-243,532`; `svc/svc_main.rs:48` (panic.log).
- **nodeconfig:** `node.json/node1.json/node3.json/node4.json:18,19,30`;
  `node_blob.json:18,19,31` (`tsotSocketPath`, `tsotGwSocketPath`, `snapshotDir`).
- **compose volumes:** `docker-compose.yml:16,30,44,50,54,99,100,135-143,201-210,260`.
- **compose_blob:** additionally `:12` (`/opt/inferx/:/opt/inferx/` for spdk) and
  active `/opt/inferx/bin` at `:143,:206`.
- **Makefile `/opt/inferx` paths:** `:21,22,64,79,80,126-128,169,170,183,195,269,282,295,313,331,347,363,381,400`
  (170, 282, 400 are commented-out `rm /opt/inferx/log/*.log` lines — still rename for consistency).
- **Makefile staging dir (NOT a host path):** `:27,31` (`./target/svc/inferx/config`) — the `inferx`
  here is the build-context subdir copied into the svc image via `COPY inferx/ /opt/inferx/`
  (`deployment/svc.Dockerfile:50`). Rename `inferx/` → `horserun/` in the `target/svc` staging dir
  and the Dockerfile COPY together.
- **k8s / k8s1 hostPaths:** all nodeagent/ixproxy/gateway/dashboard/scheduler/
  statesvc/binary-updater yaml (see Part C).
- **config JSONs:** **158 files** contain only `"hostpath": "/opt/inferx/cache"`.
- **config/models.txt:** 187 occurrences of `/opt/inferx/bin/ixctl`.
- **scripts:** `script/inferx_clean.sh:3,4`; `deployment/aws/bootstrap-host.sh:78-81`;
  `ixctl_logging_config.yaml:8,19`; `onenode_logging_config.yaml:8,19`;
  `doc/daemon.json:8`.
- **Dashboard paths:** `app.py:288` (KNOWLEDGEBASE_DIR), `:289` (SKILLS_DIR),
  `:536` (CATALOG_ALLOWED_MOUNT_HOSTPATH_PREFIXES — security allow-list prefix;
  MUST match the actual mounts or catalog deploys are rejected),
  `import_model_catalog.py:10,94` (cache path).

### Group 9 — Docker image + container names
Build tags, compose images, and k8s image refs must all agree. Since images are
built locally (self-hosted/ECR), retagging works, but every `image:` must change.

- **Makefile build tags:** `:33` (platform), `:41` (hfdownload), `:49` (util),
  `:58` (util_slim), `:87-88` (dashboard), `:107-108`/`:115-116` (spdk), `:136` (postgres).
- **compose:** `docker-compose.yml:3,18,32,64,105,156,223`; `docker-compose_blob.yml`
  `:3,15,30,44,76,115,165,228`.
- **k8s/k8s1:** all `image: inferx/inferx_*` refs (see Part C).
- **container_name / service keys:** `inferx_platform`, `inferx_nodeagent`,
  `inferx_ixproxy`, `inferx_na`, `inferx_proxy`, `inferx_dashboard`.
- **Dockerfile FROM:** `deployment/spdk2.Dockerfile:2` (`FROM inferx/spdk-container:v0.1.0`).
- **config JSONs (image refs):** `config/inferx-bundle1.json`
  (`inferx/inferx-bundle:v0.1.0`), `config/inferx-RAG-bundle-Qwen3.6-35B-A3B-FP8.json`
  (`inferx/inferx-bundle:v0.19.0`), `config/whisper-tiny.json`
  (`inferx/vllm-openai-sound:gemma4`).
- **VLLM image whitelist values (dashboard envs, a DISTINCT image family — not `inferx/inferx_*`):**
  `inferx/vibevoice:v0.1.0` (k8s/dashboard.yaml:47, k8s/dashboard-nb.yaml:47, k8s1/dashboard.yaml:43)
  and `inferx/inferx-ocr:v0.1.0` (k8s/dashboard.yaml:48, k8s/dashboard-nb.yaml:48, k8s1/dashboard.yaml:44).
  Rename to `horserun/vibevoice` / `horserun/horserun-ocr` (or `horserun/inferx-ocr` per target mapping).

### Group 10 — Env vars `INFERX_*`
Rename the env-var NAME everywhere it is read + everywhere it is deployed.

- **Rust reads:** `ixshare/src/node_config.rs:453` (`INFERX_ADMIN_APIKEY`),
  `:111` (`INFERX_ENDPOINT_FUNC_DEFAULT_POLICY`), `:131` (`INFERX_TENANT_POLICY`),
  `ixshare/src/gateway/session.rs:533` (`INFERX_PUBLIC_API_BASE_URL`),
  `ixshare/src/print.rs:41` (`INFERX_VERBOSE_LOG`).
- **Dashboard reads:** `app.py:277` (`INFERX_APIGW_ADDR`), `:278`
  (`INFERX_ADMIN_APIKEY`), `:281` (`INFERX_PUBLIC_API_BASE_URL`),
  `:285,286,290,349,459` (various `INFERX_*` gpu/function mapping envs).
- **Deploy:** `docker-compose.yml:73,232,233`; `docker-compose_blob.yml`;
  `Makefile:157,161`; `.env.example:30,40`; `k8s/gateway.yaml:51`,
  `k8s/inferx_debugone.yaml:44`, `k8s1/gateway.yaml:47`, `k8s1/dashboard.yaml:66`;
  `dashboard/templates/admin.html`; `deployment/aws/import_default_model.sh:28-29`;
  `deployment/aws/deploy.sh:22,44`.
- **Additional k8s env vars (dashboard/gateway/scheduler):** `INFERX_APIGW_ADDR`
  (k8s/dashboard.yaml:32, k8s/dashboard-nb.yaml:32, k8s1/dashboard.yaml:32),
  `INFERX_GPU_RESOURCE_LOOKUP_JSON` (k8s/dashboard.yaml:36, k8s/dashboard-nb.yaml:36),
  `INFERX_VLLM_IMAGE_WHITELIST` (k8s/dashboard.yaml:38, k8s/dashboard-nb.yaml:38, k8s1/dashboard.yaml:34
  — values include the `inferx/vibevoice` + `inferx/inferx-ocr` images, see Group 9),
  `INFERX_FUNCTION_MAPPINGS` (k8s1/dashboard.yaml:45),
  `INFERX_PUBLIC_API_BASE_URL` empty default (k8s/dashboard.yaml:34; the non-empty one is
  k8s/dashboard-nb.yaml:34/35 = `https://dev1.inferx.net`, see C.8 domains),
  `INFERX_TENANT_POLICY` (k8s1/gateway.yaml:66), `INFERX_ENDPOINT_FUNC_DEFAULT_POLICY`
  (k8s1/scheduler.yaml:43).
- **Config struct fields / functions containing `inferx` (Rust identifiers):**
  `node_config.rs` (`inferxAdminApikey` :310/453/518, `inferxTenantPolicy`
  :315/489/523, `inferxEndpointFuncDefaultPolicy` :549/611/621, `InferxTenantPolicy`,
  `resolve_inferx_*` :110/130, `inferx_endpoint_func_default_policy` :113/1170-1171/1264,
  `inferx_tenant_policy` :133/1174/1265, tests :1316/1460/1471); consumed at
  `scheduler_handler.rs:4462`, `http_gw.rs:1306`.

---

## Part C — Exhaustive per-file/line inventory

> Organized by layer. Category tags: **[S]** semantic (functional identifier),
> **[P]** filesystem path, **[I]** image/container, **[B]** branding/cosmetic,
> **[E]** env-var, **[D]** domain.

### C.1 — Rust crates (`inferxlib/`, `ixshare/`, `ixctl/`, `svc/`, root `Cargo.toml`)

**Crate rename `inferxlib` → `horserunlib` [S]:**
- `inferxlib/Cargo.toml:2` — `name = "inferxlib"`
- `Cargo.toml:7` — `inferxlib = { path = "./inferxlib" }`
- `ixshare/Cargo.toml:11` — `inferxlib = { path = "../inferxlib" }`
- Directory `inferxlib/` → `horserunlib/`
- **142 occurrences of `inferxlib::` across 44 files** — ALL `use` paths and inline
  paths in `ixctl/` (14 files: apikey, command, create, delete, get, grant, list,
  main, namespaceusers, object_client, revoke, roles, tenantusers, update) and
  `ixshare/src/` (30 files: common, etcd/*, gateway/*, metastore/*, node_config,
  scheduler/*, state_svc/*). **Must all change or nothing compiles.**
- `.vscode/settings.json:5` — `"inferxlib/Cargo.toml"` (linked rust project).

**`PLATFORM_TENANT = "inferx"` consts [S]** (Group 1): see Part B Group 1.
**`inferx_admin` [S]** (Group 2): see Part B Group 2.
**Annotation keys [S]** (Group 7): see Part B Group 7.
**Realm paths [S]** (Group 3): `ixctl/main.rs:128,134`.
**`INFERX_*` env reads [E]** (Group 10): see Part B Group 10.
**Rust identifiers containing `inferx` [S]** (Group 10): see Part B Group 10.

**Host paths in Rust [P]** (Group 8): see Part B Group 8. Full list:
- `ixshare/src/consts.rs:42,43,44,56,57`
- `ixshare/src/node_config.rs:31,32,177`
- `ixshare/src/gateway/http_gateway.rs:125`
- `inferxlib/src/print.rs:71,72,73,190`
- `ixshare/src/print.rs:241,242,243,532`
- `svc/svc_main.rs:48` (and commented `:42`)

**Other Rust hardcoded `"inferx"` [S/B]:**
- `ixshare/src/consts.rs:20` — `DefaultNodeMgrNodeNameSpace = "inferx"` (not cross-referenced in Rust)
- `ixctl/command.rs:248`, `ixctl/create.rs:46` — CLI help text [B]
- `ixshare/src/gateway/metrics.rs:48` — `service.name = "inferx-gateway"` [S]
- DB column `inferx_revenue_share_pct` in `ixshare/src/gateway/secret.rs:286,317,425,2169,2228,2512` [S] (Group 4)

### C.2 — Keycloak (`inferx-realm.json`)
- File rename: `inferx-realm.json` → `horserun-realm.json`
- `:3` realm name; `:51,:349` `default-roles-inferx`; `:402,:407,:433,:438` account console
  (`/realms/inferx/account/*`); `:632,:637` admin console (`/admin/inferx/console/*`); `:538,:539`
  `inferx.net:8000` redirectUris/webOrigins [S/D]
- All consumers in Group 3.

### C.3 — Database SQL (`dashboard/sql/`)
- `secret.sql:220`, `migrate_skills.sql:31` — column `inferx_revenue_share_pct` [S] (Group 4)
- `billing.sql:160`, `migrate_endpoints.sql:54`, `migrate_user_profile.sql:15,16` — comments only [B]
- **No inferx in:** audit.sql, kv.sql, migrate_apikey_hash.sql, migrate_external_endpoint.sql,
  migrate_functions.sql, migrate_model_catalog.sql, migrate_tenant_credit_payment_ref_uniq.sql,
  migrate_tenant_profile.sql, migrate_tenant_quota_carry.sql, migrate_token_billing.sql,
  migrate_usage_*.sql, migrate_useronboard.sql.

### C.4 — Dashboard Python (`dashboard/app.py`, `import_model_catalog.py`)
**Tenant `"inferx"` literals [S]** (Group 1): `app.py:6347,6363,6487,6543,6584,6585,6597,8953,9090,9094`.
**Admin identity [S]** (Group 2): `app.py:1188,1190,1201,1225,1233,1247`.
**Env vars [E]** (Group 10): `app.py:277,278,281,285,286,290,349,459`.
**Host paths [P]** (Group 8): `app.py:288,289,536`; `import_model_catalog.py:10,94`.
**Domains [D]:** `app.py:8056` (`model.inferx.net`), `app.py:12908` (letsencrypt cert
  `/etc/letsencrypt/live/inferx.net/...`), `app.py:73` (Slack `inferxcommunity`),
  `app.py:9937` (GitHub `inferx-net/inferx`).
**HTTP header [S]** (Group 5): `app.py:10434` (`parse_inferx_timeout_seconds`), `app.py:10766`.
**InferXAgent route/template [B]:** `app.py:9311` (`def InferXAgent()`), `app.py:9328`
  (`"inferx_agent.html"`).
**Branding [B]:** `app.py:107,111` (User-Agent), `:8023,8025,8048` (opencode provider `inferx`),
  `:10189-10191,10256-10258,10276-10278,8424-8426,8620-8622,10894` (titles/keywords/Stripe product),
  `:11754,12676,8673` (downloaded filenames `inferx-opencode-*`), `:8702,8810,8857` (tenant display).
**Admin-check call sites (function names, pure refactor):** `app.py:210,212,214,219,1342,1353,
  4217,4567,4591,4610,5451,5452,5455,5520,5552,6225,8356,8358,8361,9568,9580,9608,9638,9665,
  10052,10053,10058,10146,10159,10160,10184,10201,10244,10253,11448,11687,11718,11929,12001,12044,
  12208,12209,12316,12392,12445,12472,12585,12595,12611,12755,12764,12774,12777`.

### C.5 — Dashboard templates & static
**Username literal [S]** (Group 2): `base.html:934`.
**Tenant literals [S]** (Group 1): `endpoint_detail.html:532`, `admin_skill_template_create.html:113,125`.
**JS global [S]** (Group 6): `inference.js:1752` + `func.html:862,1399`, `func_user.html:1066`, `endpoint_detail.html:542`.
**HTTP header [S]** (Group 5): `inference.js:1335,1455,1536`.
**Domains [D]:** `func_list.html:311`, `func_create.html:385` (`https://inferx.net/...`),
  `nginx.conf:73,79,80` (commented cert paths), `skill_create.html:375` (GitHub link).
**`is_inferx_admin` / `dashboard_is_inferx_admin` template gating [B]:** base.html, admin.html,
  catalog_list.html, catalog_detail.html, func.html, func_user.html, func_list.html,
  endpoint_*.html, endpoints_list.html, skill_*.html, pod_list.html, _admin_token_usage.html
  (see exploration notes for line ranges). NOTE: `_openrouter_listing.html` and
  `admin_skill_templates.html` do NOT contain a literal `inferx` (they use `func_tenant`/`func_namespace`
  variables only) — excluded from the inventory.
**`inferx_agent.html` template [B]:** `app.py:9328` + `templates/inferx_agent.html:436,447`
  (rename file + reference together; also `skill_list.html:504` `url_for('prefix.InferXAgent')`).
**Display text [B]:** `_client_setup.html:315,349,350` (`$INFERX_API_KEY`), `entry.html:7,124`,
  `signup.html:111,129`, `help.html:124,127`, `func.html`, `admin.html` (many).
**Env var [E]:** `admin.html` (`INFERX_ADMIN_APIKEY` display, `DASHBOARD_IS_INFERX_ADMIN`).
**System-tenant admin [S]** (Group 2): `base.html:740`, `admin.html:4235,7674`.
**grafana:** `grafana/InferX.json` (rename file) + `:749` title `InferX`.
**static:** `inference.js` (above); `logo.svg`, `favicon.svg`, `button.gif` are binary assets [B].

### C.6 — compose / blob
**Images [I]** (Group 9): `docker-compose.yml:3,18,32,64,105,156,223`.
**Container/service names [I]:** `:5,20,34,48,63,66,104,107,155,158,225,251,264`.
**Host paths [P]** (Group 8): `:16,30,44,50,54,99,100,135-143,201-210,260` (+ commented 15,103,133-134,142).
**Env [E]:** `:73,229,230,232,233`.
**compose_blob differences:** spdk `:2-13` (`inferx/spdk-container2`, `/opt/inferx/:/opt/inferx/`),
  active `/opt/inferx/bin` `:143,:206`, images `:3,15,30,44,76,115,165,228`.

### C.7 — Makefile
**Image tags [I]** (Group 9): `:33,35,41,44,48,49,52,53,57,58,65,69,70-71,87-88,91,92-93,107-108,115-116,119,120-123,136,138,141`
  (adds commented pushes `:35,:138`, Dockerfile filenames `inferx_util*.Dockerfile` `:48,:57`,
  `docker login -u inferx` `:52,:69,:91,:119`, hfdownload run image `:65`, image rm `:87,:107,:115`).
**Host paths [P]** (Group 8): `:21,22,64,79,80,126-128,169,170,183,195,269,282,295,313,331,347,363,381,400`
  (`:27,31` are the `./target/svc/inferx` staging dir, NOT `/opt/inferx` — see Group 8).
**Staging dir [P/I]:** `:27,31` `./target/svc/inferx/config` (paired with svc.Dockerfile:50 `COPY inferx/`).
**pkill inferx [B]:** `:144,175`.
**Env echo [E]** (Group 10): `:157,161`.
**k8s resource refs:** `:221,244` (`inferx-dashboard`), `:406,407` (`inferx-kb-pvc`, binary-updater).

### C.8 — k8s/ and k8s1/ YAML
**Images [I]** (Group 9): `inferx/inferx_na:${VERSION}` (ixproxy*, nodeagent*),
  `inferx/inferx_platform:${VERSION}` (gateway/statesvc/scheduler), `inferx/inferx_postgres:${VERSION}`
  (db-*), `inferx/inferx_dashboard:${VERSION}`, `inferx/inferx_util:v0.1.0` (billing jobs),
  `inferx/inferx_util:v0.2.0` (inferx-cache-copy), `inferx/inferx_bin:${VERSION}` (binary-updater),
  `inferx/inferx_docling_svc:v0.1.0`, `inferx/spdk-container2:v0.1.0`, `inferx/inferx_one:*`.
  (Exact file:line lists captured in exploration; search `image: inferx/` in k8s/ + k8s1/.)
**Host paths [P]** (Group 8): `opt-inferx-*` volumes + hostPaths in nodeagent/ixproxy/gateway/
  dashboard/scheduler/statesvc/binary-updater; `HF_HOME: "/opt/inferx/cache"` (gateway.yaml:38);
  `./svc /opt/inferx/config/node.json` command (gateway/statesvc/scheduler).
**Env [E]:** `INFERX_ADMIN_APIKEY` (gateway.yaml:51, inferx_debugone.yaml:44, k8s1/gateway.yaml:47,
  k8s1/dashboard.yaml:66), `KEYCLOAK_REALM_NAME`/`KEYCLOAK_REALM` (Group 3),
  `INFERX_PUBLIC_API_BASE_URL` (dashboard-nb.yaml:35; empty in k8s/dashboard.yaml:34),
  plus the dashboard/gateway/scheduler vars: `INFERX_APIGW_ADDR` (dashboards :32),
  `INFERX_GPU_RESOURCE_LOOKUP_JSON` (dashboards :36), `INFERX_VLLM_IMAGE_WHITELIST` (dashboards
  :38/:34, values = `inferx/vibevoice` + `inferx/inferx-ocr`, see Group 9),
  `INFERX_FUNCTION_MAPPINGS` (k8s1/dashboard.yaml:45), `INFERX_TENANT_POLICY`
  (k8s1/gateway.yaml:66), `INFERX_ENDPOINT_FUNC_DEFAULT_POLICY` (k8s1/scheduler.yaml:43).
**Resource names [I/B]:** `inferx-dashboard`, `inferx-ingress`, `inferx-kb-pvc`,
  `inferx-knowledgebase-pvc`, `inferx-cache-pvc`, `inferx-cache-backup-manual`, `inferx-binary-updater`,
  `inferx_debugone`, `inferx_debug`, `inferx_one`, `inferx_one_blob`, `inferx-bin` volume,
  `opt-inferx-kb`, nodeSelector labels `inferx_nodeType`, `inferx_storage`, values `inferx_blob`/`inferx_file`.
  - **Resource-name nuance (file vs resource):** `inferx_one.yaml` / `inferx_one_blob.yaml` are FILE
    names; the actual DaemonSet + Service in BOTH files are named `inferx-one`
    (k8s/inferx_one.yaml:4,29,109; k8s/inferx_one_blob.yaml:4,29,116). Rename file AND resource together.
  - **Dangling claimName:** `inferx-kb-pvc` is only a *referenced* claimName
    (k8s/gateway.yaml:78, k8s/dashboard.yaml:66, k8s/nodeagent.yaml:156,317); the actual PVC object is
    `inferx-knowledgebase-pvc` (k8s/inferx-kb-pvc.yaml:4, k8s1/inferx-kb-pvc.yaml:4). Real codebase
    inconsistency — rename both in lockstep or the PVC claim breaks.
**Domains [D]:** `dev1.inferx.net` (tls-dev1-cert.yaml:9, ingress.yaml:18/21, dashboard-nb.yaml:35),
  `brad.sun@inferx.net` (tls-dev1-classissuer.yaml:8), secretName `dev1-inferx-net-tls`.

### C.9 — deployment/ (Dockerfiles, entrypoints, aws)
- `svc.Dockerfile:50` `COPY inferx/ /opt/inferx/` [P/I]
- `svc-entrypoint.sh:9` `/opt/inferx/log/core.na.%e.%p` [P]
- `one.Dockerfile:14-15`, `llava.Dockerfile:9-10` `/opt/inferx/config/` copies [P]
- `spdk.Dockerfile:37`, `spdk.script:5,10` `/opt/inferx/config/nvme_bdev_all.json` [P]
- `spdk2.Dockerfile:2` `FROM inferx/spdk-container:v0.1.0` [I]
- `deployment/aws/bootstrap-host.sh:78-81` `/opt/inferx` tree, `:89,90` "InferX API gateway/dashboard" [P/B]
- `deployment/aws/build_images.sh:7-11,23,26,29,33` comments/log lines [B]
- `deployment/aws/import_default_model.sh:28-29` `INFERX_APIGW_ADDR`/`INFERX_ADMIN_APIKEY` [E]
- `deployment/aws/deploy.sh:22,44` `INFERX_APIGW_ADDR` [E]
- `deployment/aws/README.md:12,93` [B]
- `deployment/aws/terraform/*.tf` — resource names `inferx`, `inferx-sg`, `inferx_data`, tags
  `inferx`/`inferx-data`, desc "InferX...", "/opt/inferx" in variables.tf:30 [P/B/I]
- `deployment/aws/README.md` etc. [B]

### C.10 — Docs, scripts, misc
- `README.md` — oosmetrics badge `inferx-net/inferx`, `inferx.net`, github links, product name [B]
- `doc/home.md` — **symlink to `../README.md`** (do NOT create a duplicate; content auto-follows)
- `doc/keycloak.md:5,10,19` (`inferx.net:8000`, `realms/inferx`) [D/S]
- `doc/funcpolicy-priority-case-summary.md:33,39,55,56,60,86,96` (`inferx/endpoint`) [S]
- `doc/daemon.json:7,8` — Docker runtime `inferx` → `/opt/inferx/bin/inferx` [S/P]
- `MCP_ENDPOINT.md:3` product name [B]
- `script/inferx_clean.sh` — rename file; `:3` PARENT_DIR, `:4` INFERX_BIN, `:6` pkill, `:11` echo [P/B]
- `config/models.txt` — 187× `/opt/inferx/bin/ixctl`; **note:** env vars are `INFX_*`/`IFERX_*`
  which are NOT the literal substring `inferx` (handled separately) [P]
- `config/*.json` — **158 files** only `/opt/inferx/cache` hostpath [P]; 3 special files with image
  refs (see Group 9); 2 filenames `inferx-bundle1.json`, `inferx-RAG-bundle-*.json`
- `integration/opencode.json:6,8` — provider `inferx`, baseURL `model.inferx.net` [D/B]
- `ixctl_logging_config.yaml:8,19`, `onenode_logging_config.yaml:8,19` — `/opt/inferx/log/*.log` [P]
- `.vscode/settings.json:5` — `inferxlib/Cargo.toml` [S]
- `test/` — many scripts/Dockerfiles/doc refs (see file inventory in Part F)

---

## Part D — Execution order & verification gates

> Do phases in this order. Each phase MUST pass its verification gate before the
> next begins. A fresh session resumes from the first incomplete phase in Part F.

### Phase 1 — Rust crates + semantic constants
**Scope:** Groups 1, 2, 3 (Rust side), 7, 8 (Rust consts), 10 (Rust side); crate rename.
**Actions:**
1. `git mv inferxlib horserunlib`; edit `inferxlib/Cargo.toml:2`, `Cargo.toml:7`, `ixshare/Cargo.toml:11`.
2. Replace all `inferxlib::` → `horserunlib::` (142× across 44 files).
3. Change `PLATFORM_TENANT` value + all `"inferx"` tenant literals (Group 1 Rust side).
4. Change `inferx_admin` (Group 2 Rust side) + annotation keys (Group 7) + realm URLs (Group 3 Rust side).
5. Change `/opt/inferx` Rust path consts (Group 8 Rust side) + `INFERX_*` env reads (Group 10 Rust side).
6. Rename Rust identifiers containing `inferx` (Group 10) — careful: these are struct fields/functions
   referenced across files.
**Verify:** `cargo +stable build --bin svc --bin ixctl` and `cargo build` (workspace) pass clean.
**Definition of done:** `grep -r "inferxlib" --include=*.rs .` = 0; `cargo build` = 0 errors.

### Phase 2 — Keycloak realm
**Scope:** Group 3 (realm file + all consumers).
**Actions:** rename `inferx-realm.json` → `horserun-realm.json`; change realm name, roles,
console base URLs, redirectUris/webOrigins; update `KEYCLOAK_REALM_NAME`/`KEYCLOAK_REALM` in
compose/blob/k8s; update `ixctl/main.rs` realm paths (Phase 1 if not done); update
`nodeconfig/*.json` realm field; update `app.py:244` default; update `doc/keycloak.md`.
**Verify:** `python3 -c "import json;json.load(open('horserun-realm.json'))"` succeeds;
`grep -r "realms/inferx" .` = 0; `grep -r "realm.*inferx\b" nodeconfig/` = 0.

### Phase 3 — Database (greenfield)
**Scope:** Group 4.
**Actions:** rename `inferx_revenue_share_pct` → `horserun_revenue_share_pct` in
`secret.sql:220`, `migrate_skills.sql:31`, and Rust `secret.rs:286,317,425,2169,2228,2512`.
**Verify:** `grep -rn "inferx_revenue_share_pct" dashboard/sql/ ixshare/` = 0;
`grep -rn "horserun_revenue_share_pct" .` matches the 6 intended sites.

### Phase 4 — Docker images, containers, compose, Makefile, k8s, host paths
**Scope:** Groups 8 (non-Rust), 9, 10 (deploy side); container/service names; resource names.
**Actions:**
1. Image names `inferx/*` → `horserun/*` across Makefile, compose/blob, k8s/k8s1, spdk2.Dockerfile,
   config JSONs (3 special files).
2. Container/service names `inferx_platform|nodeagent|ixproxy|na|proxy|dashboard` → `horserun_*`.
3. `/opt/inferx` → `/opt/horserun` across compose/blob volumes, Makefile cp/rm, k8s hostPaths,
   nodeconfig paths + cert paths, config JSONs (158 files), models.txt, logging yamls, daemon.json,
   bootstrap-host.sh, dashboard paths.
4. `INFERX_*` env vars → `HORSERUN_*` across deploy (compose, .env.example, k8s, Makefile, aws scripts).
5. Rename k8s resource names (`inferx-dashboard`, `inferx-kb-pvc`, etc.) + nodeSelector labels.
**Verify:** `docker compose config` parses (both files); `bash -n` on all scripts;
`grep -rE "inferx/(inferx_|spdk|vllm|one|util|bin|docling)|/opt/inferx" .` = 0.

### Phase 5 — Branding, docs, dashboard UI, deployment tooling
**Scope:** Groups 5, 6, all [B] cosmetic; domains; filenames.
**Actions:** HTTP header (Group 5), JS global (Group 6), README/docs, dashboard titles/links,
`inferx_agent.html`, `grafana/InferX.json`, `script/inferx_clean.sh`, `integration/opencode.json`,
terraform names, all [B] text. Domain `inferx.net`/`*.inferx.io` → `horserun.upcraftsolutions.com`.
**Verify:** final `grep -ri "inferx" .` audit — every remaining hit must be intentional (see
"intentional leftovers" below) and documented.

---

## Part E — Non-text-replaceable gotchas & decisions

1. **`doc/home.md` is a symlink to `../README.md`** — do NOT create a duplicate file. Edit README
   content; the symlink follows automatically.
2. **`config/models.txt` env vars are `INFX_*` / `IFERX_*`** — these do NOT match a literal `inferx`
   grep. They contain an API key + secret + test creds. Rename consciously if desired; they are
   example/test values, not build-critical.
3. **Case sensitivity** — `inferx` (2072), `InferX` (205), `INFERX` (64) must each be handled with
   the correct case. A blanket lowercase replace breaks `InferX` branding and `INFERX_` env vars.
4. **`inferx` Docker runtime** in `doc/daemon.json:7-8` points at `/opt/inferx/bin/inferx` binary.
   Renaming the runtime name means the daemon must be re-registered; only meaningful when the
   binary is actually built under the new name.
5. **`horserun_na` image — RESOLVED** — The nodeagent previously had NO build target in this repo
   (Makefile built only platform/dashboard/postgres/ctl/spdk). This is now closed: `deployment/na.Dockerfile`
   + `Makefile nodeagent/nadeploy/podshim/onenode` targets build `horserun/horserun_na:${NA_VERSION}`
   from the `nodeagent/` crate source. NOTE: the `cuda-checkpoint` binary download step in
   `na.Dockerfile` is a placeholder (commented) until its exact release URL is verified on a real
   GPU host, and Ubuntu 20.04's apt `criu` may be too old for GPU checkpointing (may need building
   from source).
6. **Cert paths `inferx.net`** (`/etc/letsencrypt/live/inferx.net/...`) are only exercised under real
   HTTPS. Rename to `horserun.upcraftsolutions.com` but real certs must be provisioned. Keep as
   placeholders if the domain is not yet live.
7. **`inferx.net` GitHub/badge references** (README oosmetrics, `inferx-net/inferx`) point to the
   upstream project. Replacing them with horserun breaks the links/badge unless you host your own.
   Replace with neutral text and flag.
8. **Binary/compiled artifacts** — `.so`/`.pyc` files contain `inferx` but are generated; they will
   be regenerated on build and must NOT be hand-edited. Rebuild after source changes.
9. **The `inferx_admin` misspelled const `INERX_ADMIN`** in `auth_layer.rs:301` — rename both the
   const name and its value; the const name `INERX_ADMIN` (missing a `f`) is a separate identifier.
10. **Local image builds (self-hosted/ECR)** — renaming image tags works because images are built on
    the target host; no upstream registry dependency. Confirm the registry org name before Phase 4.

### Intentional leftovers (document before finishing)
If any `inferx` reference is intentionally kept (e.g. an external URL you don't control, a
historical comment, or the unresolved nodeagent image), record it in Part F so future audits don't
re-flag it.

---

## Part F — Status tracker

> Update this on every phase boundary. This is what a fresh chat reads to resume.

**Overall progress:** Phases 1–5 complete (verified). All 10 dependency groups renamed in lockstep.

| Phase | Scope | Status | Verification gate | Notes |
|---|---|---|---|---|
| 1 | Rust crates + semantic consts | ✅ complete | `cargo build` clean | `cargo build` = 0 errors (verified 2026-08-17); `grep inferxlib`=.rs = 0; `PLATFORM_TENANT="horserun"`; crate `horserunlib`; `Runtime::Horserun` |
| 2 | Keycloak realm | ✅ complete | realm JSON loads; `realms/inferx`=0 | JSON valid; `horserun-realm.json` (old gone); `realm.*inferx` nodeconfig=0; `KEYCLOAK_REALM_NAME=horserun` |
| 3 | Database column | ✅ complete | `inferx_revenue_share_pct`=0 | 2 SQL + 6 Rust sites renamed; rebuilt clean; `horserun_revenue_share_pct` at all 8 intended sites |
| 4 | Images/containers/compose/k8s/paths | ✅ complete | compose config parses; `inferx/`+`/opt/inferx`=0 | gate `inferx/(inferx_\|spdk\|vllm\|one\|util\|bin\|docling)\|/opt/inferx`=0; `inferx_` container prefix=0; 75 k8s YAML + 2 compose YAML valid; all `.sh` `bash -n` clean. NOTE: `docker compose config` NOT runnable (no docker binary in env) — validated via PyYAML instead |
| 5 | Branding/docs/UI/domains | ✅ complete | final `grep -ri inferx` audit | Groups 5/6/7 done (`X-Horserun-Timeout`, `createHorserunInferenceController`, annotation keys `*.horserun.io`/`*.horserun.net`); `Horserun.json`, `horserun_agent.html`, `horserun_clean.sh`, `.env.example`; domains → `horserun.upcraftsolutions.com`. Final audit: only intentional leftovers remain (see below) |

**Scoping decisions made during Phase 1–3 execution (recorded for Phase 4/5):**
- Annotation keys renamed to keep DNS-key form: `funcpod_type.inferx.io`→`funcpod_type.horserun.io`,
  `func_name.inferx.io`→`func_name.horserun.io`, `node.inferx.net`→`node.horserun.net` (NOT
  `horserun.upcraftsolutions.com`, which is reserved for the [D] domain/ingress mapping).
- `Runtime::InferX` enum variant → `Runtime::Horserun` (the "inferx" docker runtime; greenfield, no
  persisted data). Applies to pod_mgr.rs + scheduler_handler.rs.
- `k8s1/KEYCLOAK_QUICKSTART.md` (manual-setup guide) fully updated: realm `horserun`, client
  `horserun_client`, password `horserun!`, `realms/horserun` URLs. This was done as part of Group 3
  realm coupling, NOT deferred to Phase 5.
- Rust admin identifiers renamed: `INERX_ADMIN`→`HORSERUN_ADMIN`, `IsInferxAdmin`→`IsHorserunAdmin`,
  `InferxAdminToken`→`HorserunAdminToken`, `HasInferxAdminIdentity`→`HasHorserunAdminIdentity`,
  `IsSystemScopedInferxAdminApikey`→`IsSystemScopedHorserunAdminApikey`, `require_inferx_admin`→
  `require_horserun_admin`, `InferxLibError`→`HorserunLibError`.
- `doc/keycloak.md` domains updated to `horserun.upcraftsolutions.com` (in Phase 2, was Phase 5 list).

**Phase 5 execution notes (resolved the previously-deferred [B]/Group 5 items):**
- HTTP headers fully renamed: `X-Inferx-Timeout`→`X-Horserun-Timeout` (and companion
  `X-Inferx-Model*`/`X-Inferx-Skill-Chain-Child`→`X-Horserun-*`) in lockstep across
  `dashboard/static/inference.js` + `dashboard/app.py` (`parse_horserun_timeout_seconds`).
- JS global `createInferxInferenceController`→`createHorserunInferenceController` (+ all call sites:
  func.html, func_user.html, endpoint_detail.html).
- Branding/display text, copyright headers, `(InferX)` provider labels, skill descriptions, user-facing
  error strings, and `Start inferx service` log messages updated to horserun. `InferX Gateway!`/
  `InferX Scheduler`/`InferX Team` strings removed.
- `grafana/InferX.json`→`grafana/Horserun.json`; `templates/inferx_agent.html`→`horserun_agent.html`
  (+ `app.py` route `HorserunAgent` + `skill_list.html` url_for).
- `script/inferx_clean.sh`→`horserun_clean.sh`; `integration/opencode.json` provider/baseURL updated;
  `.env.example` env vars → `HORSERUN_*`; README/MCP_ENDPOINT/docs updated.
- Domains → `horserun.upcraftsolutions.com` across app.py, nginx.conf, func_create.html,
  func_list.html, doc/keycloak.md, horserun-realm.json. Terraform names + `dev1.inferx.net`
  cert refs handled to match.

**Intentional leftovers to record (final `grep -ri inferx` audit = only these + this doc + AGENTS.md):**
- `REBRAND_INFERX_TO_HORSERUN.md` itself (this file) intentionally retains all old `inferx` references
  as the change map. Same for `AGENTS.md` (the agent instructions referencing this map).
- `dashboard/app.py:73` — `SLACK_INVITE_URL` default `https://join.slack.com/t/inferxcommunity/...` is an
  **external Slack workspace invite** not controlled by this repo. Overridable via the `SLACK_INVITE_URL`
  env var. Left as-is (external link).
- `test/script/kvtest/Dockerfile:10` + `revyzor_connector_inferx.cpython-312-x86_64-linux-gnu.so` —
  third-party "Revyzor" connector test scaffolding. The compiled binary comes from an external email
  (the current `.so` is a UTF-8 text placeholder). Filename is coupled to the external artifact; left as-is.

**Phase 4 execution notes (recorded for Phase 5):**
- Image/container mapping applied: `inferx/inferx_*`→`horserun/horserun_*`; non-prefixed images
  `inferx/spdk-container2`→`horserun/spdk-container2`, `inferx/vllm-openai-sound`→`horserun/vllm-openai-sound`,
  `inferx/vibevoice`→`horserun/vibevoice`, `inferx/inferx-ocr`→`horserun/horserun-ocr`,
  `inferx/inferx-bundle`→`horserun/horserun-bundle`.
- `docker login -u inferx`→`horserun`, `pkill -9 inferx`→`horserun`, runtime name in daemon.json
  `inferx`→`horserun` (binary `/opt/horserun/bin/horserun`).
- k8s resource renames (files AND resources): `inferx_one.yaml`→`horserun_one.yaml` (+DaemonSet/Service
  `inferx-one`→`horserun-one`), `inferx_one_blob.yaml`→`horserun_one_blob.yaml`,
  `inferx-kb-pvc.yaml`→`horserun-kb-pvc.yaml`, `inferx_debug.yaml`→`horserun_debug.yaml`,
  `inferx_debugone.yaml`→`horserun_debugone.yaml`, `inferx-cache-copy.yaml`→`horserun-cache-copy.yaml`,
  `inferx-cache-pvc.yaml`→`horserun-cache-pvc.yaml`. nodeSelector labels `inferx_nodeType`/`inferx_storage`
  + values `inferx_blob`/`inferx_file`→`horserun_*`. Volume names `opt-inferx-*`→`opt-horserun-*`.
- `script/inferx_clean.sh`→`script/horserun_clean.sh` (+ binary/process refs). Renamed config bundle
  files `inferx-bundle1.json`/`inferx-RAG-bundle-*.json`→`horserun-*` (+ internal `name` field).
- **Nodeagent image (was gotcha 5, now RESOLVED 2026-08-19):** `horserun/horserun_na` previously had no
  build target. Now built from source via `deployment/na.Dockerfile` + `Makefile nodeagent/nadeploy`
  (see the Phase 1-8 nodeagent implementation notes below).
- **Domain certs [D]:** `dev1.inferx.net`, `dev1-inferx-net`, `dev1-inferx-net-tls`
  (tls-dev1-cert.yaml, ingress.yaml, dashboard-nb.yaml) and `brad.sun@inferx.net` (tls-dev1-classissuer.yaml)
  were coupled to the domain change — renamed to `horserun.upcraftsolutions.com` in Phase 5.
- **terraform resource names** (`inferx`, `inferx-sg`, `inferx_data`, tags, `Project`) deferred to
  Phase 5 per doc (self-contained within terraform/ dir) — completed in Phase 5.

**✅ COUPLING GAP — RESOLVED (verified 2026-08-17):**
The Group 1/2 dashboard-side **functional** literals in `dashboard/app.py` that were flagged as
not-in-Phases-1-4 have been completed:
- **Group 1 tenant literals:** all `"inferx"` tenant literals passed to the gateway
  (`app.py:6347,6363,6487,6543,6584,6585,6597,8953,8702,8810,8857,9090,9094`) now use `"horserun"`,
  matching the gateway `PLATFORM_TENANT="horserun"`. `grep '"inferx"' dashboard/app.py` = 0.
- **Group 2 admin identity:** `app.py:1190` (`username in ('horserun_admin','horserunadmin')`),
  `app.py:1247` (`session username == 'horserun_admin'`), `is_horserun_admin_user`,
  `has_horserun_admin_role`, `dashboard_is_horserun_admin`, `HORSERUN_ADMIN_APIKEY`, and template
  gating all renamed to match the Keycloak user. `grep inferx_admin dashboard/` = 0.
This gap is fully closed — deployable.

**Definition of done (final):** `grep -ri "inferx" .` returns only intentional leftovers (documented
above) + generated/binary artifacts. All 10 dependency groups fully renamed in lockstep. All phases
verification gates green.

---

### Internal module rename (2026-08-25) — ixshare/ixctl/ixmeta/ixproxy → services/ctl/meta/proxy

**Status:** code edits complete; **local build verified green 2026-08-25** — `cargo
metadata`, `build --workspace`, `build --bin svc --bin ctl`, `build -p nodeagent`,
`build pod_shim --release`, `test -p nodeagent` (24 passed), `clippy -p nodeagent -D warnings`
all pass; zero residual `ix*` references (excluding .md docs).

This is a *separate* rename from the `inferx`→`horserun` brand rename (Phases
1–5). It erases the internal `ix*` crate/module/proto/service names:
- `ixshare` (folder + crate) → `services`
- `ixctl` (folder + bin + CLI) → `ctl`
- `ixmeta` (proto package + module + generated code) → `meta` (`IxMetaService`→`MetaService`)
- `ixproxy`/`IxProxy` (proto service + generated code + k8s/compose/entrypoint) → `proxy`/`Proxy`

**Critical dependency groups moved in lockstep:**
- Group 1 (RUN_SERVICE string contract): `na-entrypoint.sh` (`"IxProxy"`→`"Proxy"`),
  `docker-compose.yml` + `docker-compose_blob.yml` (`RUN_SERVICE=IxProxy`→`Proxy`),
  `k8s/proxy*.yaml` + `k8s1/proxy.yaml` (`value: "IxProxy"`→`value: "Proxy"`),
  `nodeagent/src/main.rs` (`"IxProxy" => RunService::IxProxy` → `"Proxy" => RunService::Proxy`).
- Group 2 (ixmeta proto package → gRPC wire path `/meta.MetaService/`): proto `package meta`,
  `services/src/lib.rs` `pub mod meta`, all `crate::ixmeta`→`crate::meta` in etcd/metastore/state_svc.
- Group 3 (IxProxyService proto service → generated `ProxyService`/`proxy_service_server`):
  `na.proto` `service ProxyService`, `nodeagent/src/grpc/proxy_svc.rs`, `nodeagent/src/main.rs`.

**Files renamed (git mv):** `ixshare`→`services`, `ixctl`→`ctl`, `ixmeta.proto`→`meta.proto`,
`ixproxy_svc.rs`→`proxy_svc.rs`, `k8s/ixproxy*.yaml`→`proxy*.yaml` (5), `k8s1/ixproxy.yaml`→`proxy.yaml`,
`stopixproxy*.sh`→`stopproxy*.sh` (2), `ixctl_logging_config.yaml`→`ctl_logging_config.yaml`.

**Generated pb_gen regenerated:** deleted `ixmeta.rs`/`qmeta.rs`/`na.rs`; `cargo build`
regenerates `meta.rs` + `na.rs`. (`qmeta.rs` was dead code — zero `include!`/`use` refs.)

**Docs not mass-edited:** `REBRAND_INFERX_TO_HORSERUN.md` and `constrsrewrite.md`
keep their historical `ixshare`/`ixctl` line citations; a note was added at the top
of each mapping the old paths to the new on-disk names.

**Local build gate (verified green 2026-08-25):** `cargo build` regenerates pb_gen
and the workspace compiles (`svc`, `ctl`, `nodeagent`, `pod_shim`); `test -p nodeagent`
passes; `grep` confirms zero `ix*` references remain (excluding .md docs).

---

### Phase 0–3 review findings (2026-08-19) — record for later validation

- **Finding #1 (writeback) — resolved:** `nodeagent/src/pod_reporter.rs` + `grpc/node_agent_svc.rs`
  now persist each pod (ipAddr + `PodState::Ready`) to etcd after `DockerRuntime::CreatePod`, and write
  `PodState::Terminated` on terminate. Rollback (stop/remove container, release IP, drop pod map entry)
  on a failed ready-write.
- **Finding #2 (restart reconciliation) — resolved (minimal):** on startup, `ReconcileRunningPods`
  lists running `funcpod_*` containers (via `funcid`/`podip` labels set at create) and re-populates the
  in-memory `id -> ip` map + re-marks those IPs allocated in `cidr_alloc`, so terminate/IP-release still
  work and no IP is double-allocated after a nodeagent restart. Routability is preserved by the persisted
  etcd pod objects. Full re-verify/re-report of container health is deferred.
- **Finding #3 (cleanup) — resolved:** removed unused `log4rs` from `nodeagent/Cargo.toml`
  (`simple-logging` is the active logger). `ensure_log_dir()` kept; note its local non-root limitation.
- **Finding #4 (⚠️ pending validation on real hardware):** the nodeagent GPU/memory unit + slot-model
  accounting must be validated against the scheduler's `Sub`/`Add`:
  - `GPUResourceMap` slot model (`slotCnt=1`, `slotSize=VRAM` per GPU) — verify the scheduler's
    resource `Sub`/`Add` on `gpuMemSlots` matches what `build_gpu_resource_map` (nodeagent
    `runtime/gpu_inventory.rs`) emits.
  - Memory accounting via `allocMemory` (`Resources::memory` in MiB, multiplied by `1024*1024` in
    `docker.rs` for container `memory`) — verify the node's `NodeResources::allocMemory` and the
    scheduler's available-memory arithmetic agree on the same units.
  - **No code change in this round**; flagged for validation against real GPUs/hosts in the deployment
    environment.
- **Runtime writeback gate (etcd):** not runnable in the dev sandbox (no etcd/docker). The create→
  ready→terminate round-trip requires the deployment environment; deferred and documented.

---

### Nodeagent implementation progress (Phases 1-8, 2026-08-19)

The `horserun_na` nodeagent is now implemented in `nodeagent/` (workspace member, binary `nodeagent`).
All 8 phases of the implementation plan are code-complete; build + unit tests green in the dev sandbox.
Deployment-hardware verification is still required where noted.

- **Phase 1 (workspace+binary):** root `Cargo.toml` has `[workspace] members = ["nodeagent"]`; empty
  binary + `RUN_SERVICE` branching (`NodeAgent|IxProxy|NodeAgentAll`) in `nodeagent/src/main.rs`. Reuses
  `ixshare::na`/`ixshare::tsot` generated types (no duplicated codegen).
- **Phase 2 (registration):** `nodeagent/src/registration.rs` — etcd `DataObject<NodeSpec>` lease
  registration (nodeEpoch persistence, gpu inventory, blobStoreEnable, NAState::NodeProxyAvailable),
  modeled on `statesvc_register`.
- **Phase 3 (docker control plane):** `runtime/docker.rs` (bollard 0.17 create/start/stop/remove/log +
  TSOT socket bind-mount + device_requests), `runtime/cidr_alloc.rs`, `grpc/node_agent_svc.rs`
  (create_func_pod Normal path with terminate_pods ordering + etcd ready/terminated writeback +
  startup reconciliation). Also `pod_reporter.rs`.
- **Phase 4 (IxProxy + TSOT data plane):** `dataplane/pod_table.rs`, `tsot_pod_socket.rs`,
  `tsot_muxer.rs` (raw-TCP TsotConnReq handshake + SCM_RIGHTS fd hand-off via tokio-seqpacket 0.7.1),
  `grpc/ixproxy_svc.rs`, and standalone `nodeagent/dataplane/pod_shim/` binary. **Critical fix:** added
  `#[repr(C)]` to `ixshare::peer_mgr::{TsotConnReq,TsotConnResp}` (separate-crate layout stability).
  Integration tests `dataplane/tests.rs` verify fd hand-off + unknown-pod rejection.
- **Phase 5 (CNI):** added `tsot_cni.proto` to `ixshare/build.rs` (was NOT previously compiled — the
  server trait did not exist), wired `pub mod tsot_cni` in lib.rs, implemented `grpc/tsot_cni_svc.rs`
  + `CniIndex` on `tsotCniPort`.
- **Phase 6 (GPU checkpoint/restore):** `runtime/gpu_checkpoint.rs` (cuda-checkpoint --toggle + criu
  dump/restore choreography, measured SnapshotInfo), Snapshot/Restore wired into `create_func_pod`
  (incl. `DUPLICATE_SNAPSHOT:` handling), `remove_snapshot` implemented, `FuncSnapshot` written to
  etcd via `pod_reporter::ReportSnapshot`. ⚠️ **Hardware validation required** (no GPU/CRIU in sandbox);
  the plan's cuda-checkpoint/CRIU flags and SnapshotInfo measurement sources must be confirmed on a
  real host.
- **Phase 7 (BlobService):** `blobstore/` (BlobStore trait + FileBlobStore plain tokio::fs reads),
  `grpc/blob_svc.rs` (bidi `read_file` streaming `BlobBlockLease` backed by a real /dev/shm mmap so
  `buf_addr` is a genuine shared region). No caller exists in the codebase (future-reserved surface).
- **Phase 8 (deployment):** `Makefile nodeagent/nadeploy/podshim/onenode` targets +
  `deployment/na.Dockerfile` build `horserun/horserun_na:${NA_VERSION}` from source. This closes the
  previously-unresolved "missing `horserun_na` image" gap (gotcha 5). `cuda-checkpoint` download in the
  Dockerfile is a commented placeholder pending URL verification.

Verification gates: `cargo build --workspace` green; `cargo test -p nodeagent` green (21 tests). The
pre-existing 3 ixshare lib-test failures (http_gateway route-error map, scheduler_handler gpu-limit,
throttle timing) are unrelated to these changes.

**Bugfix pass (2026-08-19):**
- **ReconcileRunningPods IP divergence (fixed):** `ReconcileRunningPods` previously did
  `cidr.Release(ip); cidr.Allocate(&id)` and stored the container-label IP, so the allocator's
  reservation and the pods map could diverge (leaking an allocator reservation and double-allocating
  the label IP). Added `CidrAlloc::Reserve(ip, key)` and reconciliation now reserves the exact label IP.
- **Cross-component cleanup on terminate (fixed):** `terminate_pod_inner` and the restore rollback now
  also `PodTable::Unregister(ip)`, so the TSOT muxer no longer routes to a dead pod's socket and the
  IP is fully released across all components.
- **/dev/shm leak in BlobService (fixed):** the backing shm file is now unlinked right after mmap
  (the mmap keeps `buf_addr` valid) so repeated `read_file` calls don't fill `/dev/shm`.
- **pod_shim fd handling (fixed):** nix 0.23 does not auto-close `ScmRights` fds, so error paths now
  close received fds to avoid leaks, and `splice` no longer panics on `try_clone()` failure.
- **KNOWN GAP (restored pod, requires real-GPU validation):** `criu restore` runs the restored process
  as a bare process, not in a Docker container — so a restored pod has no `funcpod_<id>` container and
  no bind-mounted TSOT socket/pod_shim, meaning its data-plane routing is not functional yet. Documented
  in `node_agent_svc::handle_restore`; closing it needs a hardware-enabled integration pass.

---

### Remediation Plan progress (Fix 3 — compile/verification gate, 2026-08-19)

Baseline run (in the plan's exact order), captured 2026-08-19:
- `cargo build --workspace` — ✅ clean.
- `cargo test -p nodeagent` — ✅ 23 passed.
- `cargo test -p pod_shim` — ✅ 0 passed (no tests in that crate), builds clean.
- `cargo clippy --workspace -- -D warnings` — ❌ FAILS on **346 pre-existing lints** that are
  **unrelated to this remediation plan**: 344 in legacy `horserunlib` (selector.rs 118, resource.rs 59,
  data_obj.rs 46, validation.rs 33, pod_mgr.rs 22, func_mgr.rs 20, print.rs 14, funcsnapshot_mgr.rs 13,
  node.rs 9, common.rs 3, tenant/node/nodestatus/funcstatus/funcpolicy_mgr 6) and 2 in `ixshare/build.rs`.
  **Zero** are in nodeagent code — nodeagent itself was clippy-clean.

**Decision (user-confirmed, 2026-08-19):** allow legacy lints; gate clippy to the **nodeagent crate only**.
The `-D warnings` gate cannot run against the whole workspace without mass-fixing 346 unrelated legacy
lints (a large, risky, out-of-scope change). Instead:
- **Makefile `nodeagent-check` target added** — runs: `cargo build --workspace`, `cargo test -p nodeagent`,
  `cargo test -p pod_shim` (separate workspace), and `cargo clippy -p nodeagent --no-deps -- -D warnings`.
  `--no-deps` is required so clippy doesn't lint the legacy `horserunlib`/`ixshare` path deps.
- **Fixed 31 genuine nodeagent clippy lints** (mechanical, non-semantic): 7× redundant `map_err` closures
  (docker.rs), redundant field name + `name: name` (docker.rs), 3× `&'static str`→`&str` const lifetimes
  (main.rs), `&mut bufs`→`&bufs` + removed now-unused `mut` (tsot_muxer.rs), `port as u32`→`port`
  (tsot_pod_socket.rs), `manual div_ceil`→`div_ceil()` (blob_svc.rs), needless `return` + `match`→`if let`
  (registration.rs).
- **Crate-level `#![allow(clippy::result_large_err)]`** added to nodeagent `main.rs` (with comment): the
  large `Err` is the shared `ixshare::common::Error` enum (184+ bytes) reused workspace-wide; boxing it
  would require changing the shared library (out of scope). Scoped to the nodeagent crate only.
- **Gate status:** `make nodeagent-check` now passes (build + nodeagent tests + pod_shim + nodeagent
  clippy). The 346 legacy `horserunlib`/`ixshare/build.rs` clippy lints remain **open and documented** —
  fixing them is a separate cleanup, not part of this remediation plan.
- **Legacy clippy lints NOT addressed here (pre-existing, recorded for later):** needless_return,
  len_zero, assign_op_pattern, redundant_field_names, manual_div_ceil, needless_question_mark,
  collapsible_if, needless_late_init, single_match, unnecessary_cast, clone_on_copy, eq_op,
  never_loop, result_large_err (horserunlib), manual_range_contains, op_ref, needless_borrow,
  redundant_static_lifetimes, useless_format, derived-impl, loop-counter. Fixing these is tracked
  separately from the remediation plan.

### Remediation Plan progress (Fix 2 — container egress via `horserun_funcnet`, 2026-08-19)

- **`nodeagent/src/runtime/docker.rs`:** added `pub const FUNC_NETWORK: &str = "horserun_funcnet";`
  and `DockerRuntime::EnsureFuncNetwork()` (async). It idempotently inspects `FUNC_NETWORK` and, if
  absent, creates a user-defined bridge network with `driver: "bridge"`, `internal: false` (so Docker's
  default NAT/MASQUERADE gives real egress) and the standard bridge-driver option
  `com.docker.network.bridge.enable_icc=false` (blocks direct container-to-container traffic on the
  bridge). A concurrent-creator race on create is treated as success.
- **`CreatePod`:** `host_config.network_mode` changed from `Some("none")` to `Some(FUNC_NETWORK)`.
  Pod identity/routing is unchanged — the platform still routes via the `cidr_alloc` virtual IP, and
  Docker's embedded DNS (127.0.0.11, auto-available on user-defined bridges) provides egress name
  resolution. `nano_cpus`/`memory` limits are unaffected by network mode.
- **`nodeagent/src/main.rs`:** `run_node_agent` now calls `docker.EnsureFuncNetwork().await` (log-only
  on failure, non-fatal) before any pod can be created.
- **Integration test** `runtime::docker::tests::test_funcnet_isolation_and_egress` (marked `#[ignore]`,
  requires a real Docker daemon; run with `cargo test -p nodeagent -- --ignored ...`): ensures the
  network exists with ICC disabled, starts an `alpine` listener container A, then verifies (a) a peer
  container B cannot reach A's port on `horserun_funcnet`, and (b) a container C can reach an external
  host (`1.1.1.1:53`) — an actual runtime verification, not an assumption from Docker docs.
- **Verification:** `cargo build --workspace` clean; `cargo test -p nodeagent` 23 passed / 2 ignored;
  `cargo clippy -p nodeagent --no-deps -- -D warnings` clean. The `#[ignore]` test must still be run on
  a Docker-enabled host (not runnable in this sandbox).
- **DNS note:** user-defined bridge networks enable Docker's embedded DNS automatically; verified from
  the bollard `HostConfig` that no other field in `CreatePod` disables it.

### Remediation Plan progress (Fix 1 — BlobService FD handoff via blob fd broker, 2026-08-19)

Replaces the broken cross-process shared-memory handle in `read_file` with the proven SCM_RIGHTS fd
handoff pattern (as in `dataplane/tsot_muxer.rs`). There is no third option for making a raw virtual
address meaningful across processes without real RDMA/SPDK (Tier B) or an actual fd to the same kernel
object — this fix takes the fd path.

- **`nodeagent/src/grpc/blob_fd_broker.rs` (new):** a Unix seqpacket fd broker modeled on
  `tsot_pod_socket.rs`. `BlobFdBroker` (shareable `Arc`) holds a lease table keyed by `rkey` (a uuid v4
  correlation token). `run_acceptor` is a long-lived accept loop that also runs a background reaper
  (`LEASE_TIMEOUT = 30s`) force-closing un-returned leases so a vanished consumer can't leak fds. A
  consumer connects, sends the `rkey`, and receives one memfd per block via SCM_RIGHTS, then mmaps each
  in its own address space.
- **`nodeagent/src/grpc/blob_svc.rs` (rewrite of `read_file`):** streams from disk per `BLOCK_SIZE` (one
  memfd per block via `memfd_create` + `nix::unistd::write`), registers the lease with the broker, sends
  `BlobReadFileResp{rkey, svc_addr=broker path, buf_addr=0}` then one `BlobBlockLease` per block
  (`block_addr=0`), and spawns a task that drains the request stream for `BlobBlockReturn` messages,
  honoring the lease/return protocol (`broker.MarkReturned` drops the lease once all blocks are returned).
  No more single whole-range `Vec` allocation; `buf_addr`/`block_addr` are set to 0 and documented unused
  (the fd is the only real handle).
- **`nodeagent/src/main.rs`:** when blob store is enabled, creates the broker on
  `ixshare::consts::BLOB_FD_BROKER_SOCKET_PATH` (`/opt/horserun/sockets/blob-fd-broker`) and spawns
  `run_acceptor`. Removed the now-obsolete `BLOB_SHM_ROOT` const and `/dev/shm` mmap approach.
- **`ixshare/src/consts.rs`:** added `BLOB_FD_BROKER_SOCKET_PATH`.
- **`nodeagent/Cargo.toml`:** added `uuid` (v4) for rkey tokens.
- **`ixshare/proto/na.proto`:** no shape change; added comments documenting the reinterpretation
  (`rkey` = correlation token, `svc_addr` = broker socket path, `buf_addr`/`block_addr` unused).
- **Integration test** `grpc::blob_svc::tests::test_blob_broker_fd_handoff_subprocess` (marked
  `#[ignore]`; **run and passing in this sandbox**): registers 3 block memfds (2 full 4 MiB + 1 short
  tail), then spawns a REAL subprocess (re-exec of the test binary via `current_exe()`) that connects to
  the broker, sends the rkey, receives the fds via SCM_RIGHTS, mmaps them in its own address space, and
  reassembles the bytes — proving the address-space-independence claim (a same-process second task would
  not catch this class of bug).
- **Also fixed** a pre-existing `clippy::never_loop` in `dataplane/tests.rs` (first-fd extraction) surfaced
  while validating `clippy --tests`.
- **Verification:** `make nodeagent-check` green (`cargo build --workspace`, `cargo test -p nodeagent`
  23 passed / 2 ignored, `cargo test -p pod_shim`, `cargo clippy -p nodeagent --no-deps -- -D warnings`);
  the ignored subprocess test passes when run explicitly. Deferred: nothing here needs Tier B/SPDK — the
  only deferred item is *performance*, which was always out of scope for Tier A.

---

## Appendix — Full file inventory (404 files containing "inferx", captured 2026-08-17)

> This is the authoritative completeness list. Every file below must be accounted for
> (renamed, cleaned, or documented as an intentional leftover). Grouped by area.

### Rust crates
`Cargo.toml`, `inferxlib/Cargo.toml`, `inferxlib/src/data_obj.rs`, `node.rs`,
`obj_mgr/func_mgr.rs`, `obj_mgr/funcstatus_mgr.rs`, `obj_mgr/mod.rs`, `obj_mgr/namespace_mgr.rs`,
`obj_mgr/pod_mgr.rs`, `obj_mgr/tenant_mgr.rs`, `print.rs`, `resource.rs`, `selector.rs`,
`validation.rs`, `ixctl/apikey.rs`, `command.rs`, `create.rs`, `delete.rs`, `get.rs`, `grant.rs`,
`list.rs`, `main.rs`, `namespaceusers.rs`, `object_client.rs`, `revoke.rs`, `roles.rs`,
`tenantusers.rs`, `update.rs`, `ixctl_logging_config.yaml`, `ixshare/build.rs`, `ixshare/Cargo.toml`,
`ixshare/proto/ixmeta.proto`, `na.proto`, `tsot.proto`, `tsot_cni.proto`,
`ixshare/src/audit.rs`, `cadvisor_types.rs`, `common.rs`, `consts.rs`, `databuf.rs`,
`etcd/etcd_client.rs`, `etcd/etcd_store.rs`, `etcd/mod.rs`, `etcd/watch.rs`, `eventlog.rs`,
`gateway/auth_layer.rs`, `gateway/external_endpoint.rs`, `gateway/func_agent_mgr.rs`,
`gateway/func_worker.rs`, `gateway/gw_obj_repo.rs`, `gateway/http_gateway.rs`,
`gateway/http_gw_external.rs`, `gateway/http_gw.rs`, `gateway/log_admin.rs`,
`gateway/mcp_stream_server.rs`, `gateway/metrics.rs`, `gateway/mod.rs`, `gateway/secret.rs`,
`gateway/session.rs`, `gateway/skill_chain.rs`, `gateway/tokenizer.rs`, `ixshare/src/lib.rs`,
`metastore/aggregate_client.rs`, `metastore/cacher_client.rs`, `metastore/cache_store.rs`,
`metastore/informer_factory.rs`, `metastore/informer.rs`, `metastore/mod.rs`, `metastore/obj.rs`,
`metastore/selection_predicate.rs`, `metastore/store.rs`, `metastore/svc_dir.rs`,
`metastore/unique_id.rs`, `metastore/watch.rs`, `node_config.rs`, `peer_mgr.rs`,
`pgsql/listener.rs`, `pgsql/mod.rs`, `print.rs`, `scheduler/filtering.rs`, `scheduler/mod.rs`,
`scheduler/sched_obj_repo.rs`, `scheduler/scheduler_handler.rs`, `scheduler/scheduler_http.rs`,
`scheduler/scheduler_register.rs`, `scheduler/scheduler.rs`, `scheduler/scheduler_svc.rs`,
`state_svc/admission.rs`, `state_svc/IxAggrStore.rs`, `state_svc/mod.rs`,
`state_svc/statesvc_register.rs`, `state_svc/state_svc.rs`, `svc/svc_main.rs`.

### Dashboard
`dashboard/app.py`, `dashboard/import_model_catalog.py`, `dashboard/nginx.conf`,
`dashboard/grafana/InferX.json`, `dashboard/static/inference.js`,
`dashboard/sql/billing.sql`, `migrate_endpoints.sql`, `migrate_skills.sql`,
`migrate_user_profile.sql`, `secret.sql`,
`dashboard/templates/admin_catalog.html`, `admin.html`, `admin_skill_template_create.html`,
`_admin_token_usage.html`, `base.html`, `catalog_detail.html`, `catalog_list.html`,
`_client_setup.html`, `endpoint_admin_edit.html`, `endpoint_detail.html`,
`endpoint_openrouter_edit.html`, `endpoints_list.html`, `entry.html`, `func_create.html`,
`func.html`, `func_list.html`, `function_list.html`, `func_user.html`, `help.html`,
`inferx_agent.html`, `pod_list.html`, `signup.html`,
`skill_create.html`, `skill_detail.html`, `skill_list.html`.

### config/
`config/models.txt` + **all 158 JSON model files** (each containing `/opt/inferx/cache`) +
3 special files: `inferx-bundle1.json`, `inferx-RAG-bundle-Qwen3.6-35B-A3B-FP8.json`,
`whisper-tiny.json`.

### compose / build / deploy
`docker-compose.yml`, `docker-compose_blob.yml`, `Makefile`, `.env.example`, `inferx-realm.json`,
`nodeconfig/node.json`, `node1.json`, `node3.json`, `node4.json`, `node_blob.json`,
`onenode_logging_config.yaml`, `deployment/llava.Dockerfile`, `one.Dockerfile`, `spdk2.Dockerfile`,
`spdk.Dockerfile`, `spdk.script`, `svc.Dockerfile`, `svc-entrypoint.sh`,
`deployment/aws/bootstrap-host.sh`, `build_images.sh`, `deploy.sh`, `import_default_model.sh`,
`README.md`, `terraform/main.tf`, `terraform/outputs.tf`, `terraform/variables.tf`.

### k8s/
`billing-cronjobs.yaml`, `billing-hourly-backfill-job.yaml`, `billing-quota-check-debug-pod.yaml`,
`billing-tenant-quota-backfill-job.yaml`, `billing-tenant-quota-reconcile-job.yaml`,
`billing-tenant-quota-verify-job.yaml`, `billing-token-billing-migrate-job.yaml`, `curl.yaml`,
`dashboard_lb.yaml`, `dashboard-nb.yaml`, `dashboard.yaml`, `db-audit.yaml`, `db-billing.yaml`,
`db-secret.yaml`, `etcd.yaml`, `gateway.yaml`, `inferx_debugone.yaml`, `inferx_debug.yaml`,
`inferx-kb-pvc.yaml`, `inferx_one_blob.yaml`, `inferx_one.yaml`, `ingress.yaml`,
`ixproxy-cx-docker.yaml`, `ixproxy-cx.yaml`, `ixproxy-nbmg.yaml`, `ixproxy-nb.yaml`,
`ixproxy.yaml`, `join-k3sagent.sh`, `keycloak_postgres.yaml`, `nodeagent-cx-docker.yaml`,
`nodeagent-cx.yaml`, `nodeagent-nbmg.yaml`, `nodeagent-nb.yaml`, `nodeagent.yaml`,
`scheduler.yaml`, `spdk.yaml`, `statesvc.yaml`, `tls-dev1-cert.yaml`, `tls-dev1-classissuer.yaml`.

### k8s1/
`billing-cronjobs.yaml`, `billing-hourly-backfill-job.yaml`, `billing-tenant-quota-backfill-job.yaml`,
`billing-tenant-quota-reconcile-job.yaml`, `billing-tenant-quota-verify-job.yaml`,
`billing-token-billing-migrate-job.yaml`, `binary-updater.yaml`, `dashboard.yaml`, `db-audit.yaml`,
`db-billing.yaml`, `db-secret.yaml`, `docling_svc.yaml`, `etcd.yaml`, `gateway.yaml`,
`inferx-cache-copy.yaml`, `inferx-cache-pvc.yaml`, `inferx-kb-pvc.yaml`, `ixproxy.yaml`,
`keycloak_postgres.yaml`, `KEYCLOAK_QUICKSTART.md`, `keycloak.yaml`, `nodeagent.yaml`,
`scheduler.yaml`, `statesvc.yaml`.

### docs / scripts / misc
`README.md`, `doc/home.md` (symlink), `doc/daemon.json`, `doc/keycloak.md`,
`doc/funcpolicy-priority-case-summary.md`,
`MCP_ENDPOINT.md`, `script/inferx_clean.sh`, `integration/opencode.json`, `.vscode/settings.json`,
`test/llm.md`, `test/test.sh`,
`test/script/bundle/Dockerfile`, `test/script/bundle/makefile`,
`test/script/docling/convert.py`, `count_tokens.py`, `README.md`, `test.sh`, `test_dspy.py`,
`test/script/docling/__pycache__/convert.cpython-310.pyc` (generated),
`test/script/doclingsvc/README.md`, `test_simple.py`, `test/script/kvtest/Dockerfile`,
`test/script/kvtest/revyzor_connector_inferx.cpython-312-x86_64-linux-gnu.so` (generated),
`test/script/kvtest/revyzor_test_stub.py`, `test/script/ocr/Dockerfile`, `ocr/makefile`,
`ocr/server.py`, `test/script/test.sh`.
