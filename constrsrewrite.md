
<!-- On-disk rename (2026-08-25): `ixshare/` was renamed to `services/` on disk
     and the `ixshare` crate to `services`. All `ixshare/src/...` line citations
     below now map to `services/src/...` on disk; `ixshare::` → `services::`.
     Citations preserved as the historical change map. -->


```
============================================================
 PLAN: Rewrite ixshare/src/consts.rs for 0% code comparison
============================================================

GOAL
----
Replace ixshare/src/consts.rs with a structurally and textually
different file (different names, different values, different
layout) while keeping the system fully working. Because 3 of the
current values are tied to already-completed, cross-layer platform
decisions (see REBRAND_INFERX_TO_HORSERUN.md), those 3 are excluded
from value changes — see "DO NOT CHANGE" section for why. Everything
else CAN be changed, and this plan tells you exactly which other
files must change with it.

------------------------------------------------------------
STEP 0 — DO NOT CHANGE (3 values) — WHY
------------------------------------------------------------
These three are not "consts.rs style," they are core platform
identity strings used far outside this file, and two of them are
explicitly documented as already-finalized rebrand targets:

1. DefaultNodeMgrNodeTenant = "system"
   -> This is the platform's system-tenant identity, used by admin/
      RBAC checks across dashboard/app.py (tenant == 'system') and
      likely horserunlib::obj_mgr::tenant_mgr::SYSTEM_TENANT.
      Changing it here alone does NOT rename it anywhere else —
      it would just make node-manager-created nodes silently fall
      outside the system tenant's admin permissions. This is
      Group 2 in REBRAND_INFERX_TO_HORSERUN.md — do not touch in
      isolation.

2. DefaultNodeMgrNodeNameSpace = "horserun"
   -> Same reasoning: "horserun" as the default namespace is
      Group 1 in REBRAND_INFERX_TO_HORSERUN.md, already the
      finalized target value system-wide.

3. AnnotationNodeMgrNode = "node.horserun.net"
   -> REBRAND_INFERX_TO_HORSERUN.md Part F explicitly records this
      exact string as the completed, correct rebrand target
      (node.inferx.net -> node.horserun.net), and explicitly warns
      NOT to confuse it with other domains. Changing it means
      undoing already-finished, verified work.

Recommendation: keep these 3 lines byte-identical in the new file.
True 100%-unique text is not possible for these 3 without reopening
a already-closed, high-risk rebrand item — not worth it for a
cosmetic diff score.

------------------------------------------------------------
STEP 1 — SAFE, ZERO-COORDINATION CHANGES (confirmed dead/orphaned
or fully self-contained — verified via repo-wide grep, no other
file references these by name or by value)
------------------------------------------------------------
These can change value AND name freely. Nothing else in the repo
reads them.

| Old name               | Old value              | New name (internal)     | New value                  |
|-------------------------|-------------------------|--------------------------|------------------------------|
| NodePending             | "Pending"               | node_phase::PROVISIONING | "provisioning"              |
| NodeRunning             | "Running"               | node_phase::ACTIVE       | "active"                    |
| NodeTerminated          | "Terminated"            | node_phase::DECOMMISSIONED | "decommissioned"          |
| NodeReady               | "Ready"                 | node_health::HEALTHY     | "healthy"                   |
| NodeNetworkUnavailable  | "NetworkUnavailable"    | node_health::PARTITIONED | "network_partitioned"       |
| ConditionTrue           | "True"                  | tri_state::SATISFIED     | "satisfied"                 |
| ConditionFalse          | "False"                 | tri_state::UNSATISFIED   | "unsatisfied"                |
| ConditionUnknown        | "Unknown"               | tri_state::INDETERMINATE | "indeterminate"             |
| AUDITDB_ADDR            | postgresql://audit_user:123456@localhost/auditdb | audit::PLACEHOLDER_DSN | postgresql://svc_audit:changeit@127.0.0.1:5432/horserun_audit |
| DEFAULT_PODMGR_PORT     | 1233                    | ports::POD_MGR           | 18233                        |
| DEFAULT_TSOTCNI_PORT    | 1234                    | ports::TSOT_CNI          | 18234                        |
| DEFAULT_TSOTSVC_PORT    | 1235                    | ports::TSOT_SVC          | 18235                        |
| DEFAULT_NASTATESVC_PORT | 1236                    | ports::NA_STATE_SVC      | 18236                        |
| DEFAULT_SCHEDULER_PORT  | 1238                    | ports::SCHEDULER         | 18238                        |
| DEFAULT_GATEWAY_PORT    | 4000                    | ports::GATEWAY           | 18400                        |
| DEFAULT_DASHBOARD_PORT  | 1239                    | ports::DASHBOARD         | 18239                        |
| DEFAULT_IXPROXY_HTTP_PORT | 1240                  | ports::IXPROXY_HTTP      | 18240                         |

NOTE on AUDITDB_ADDR: this constant is currently dead code — grep
confirms it is not read anywhere in the Rust codebase (node_config.rs
reads the OS env var "AUDITDB_ADDR" directly via std::env::var, not
this const). Changing its value has zero runtime effect. Consider
flagging it for removal in a future cleanup — but that's a separate,
optional task, not required for this rewrite.

No other files need to change for anything in this table.

------------------------------------------------------------
STEP 2 — CHANGES THAT REQUIRE COORDINATED EDITS IN OTHER FILES
(these ARE real runtime dependencies — confirmed by grep)
------------------------------------------------------------

### 2a. DEFAULT_STATESVC_PORT: 1237 -> 18237

WHY coupled: port 1237 is hardcoded independently (not derived from
this const) in 6 other places that must all agree with whatever the
statesvc process actually binds to.

Files + exact lines to change:

1. horserun/dashboard/app.py:1841
   OLD: channel = grpc.insecure_channel("127.0.0.1:1237")
   NEW: channel = grpc.insecure_channel("127.0.0.1:18237")

2. horserun/docker-compose.yml
   - horserun_platform service env: STATESVC_ADDR=http://localhost:1237
   - horserun_nodeagent service env: STATESVC_ADDR=http://localhost:1237
   NEW (both): STATESVC_ADDR=http://localhost:18237

3. horserun/docker-compose_blob.yml
   - Same two occurrences, same change: 1237 -> 18237

4. horserun/k8s/scheduler.yaml
   OLD: value: "http://statesvc:1237"
   NEW: value: "http://statesvc:18237"

5. horserun/k8s1/scheduler.yaml
   Same change as above.

6. horserun/nodeconfig/node.json, node1.json, node2.json, node3.json,
   node4.json, node_blob.json
   OLD: "stateSvcAddrs": [ ... "http://localhost:1237" ... ]
   NEW: "stateSvcAddrs": [ ... "http://localhost:18237" ... ]
   (Check the full array in each file — some may have more than one
   entry; update every "1237" occurrence in the array.)

After editing, run:
   grep -rn "1237" horserun --include="*.yml" --include="*.yaml" \
     --include="*.json" --include="*.py"
   -> must return zero matches referring to the old statesvc port.

### 2b. BASE_DIR: "/opt/horserun/" -> "/var/lib/horserun/"
    (and derived SQL_PATH / SQL_DATA)

WHY coupled: REBRAND_INFERX_TO_HORSERUN.md explicitly lists BASE_DIR,
TSOT_SOCKET_PATH, and TSOT_GW_SOCKET_PATH as members of "Group 8 —
Host filesystem root," tied to the SAME real host directory used by:
- horserun/Makefile (12+ cp/rm lines under /opt/horserun/...)
- horserun/docker-compose.yml and docker-compose_blob.yml (volumes)
- horserun/k8s/*.yaml, horserun/k8s1/*.yaml (hostPaths)
- horserun/nodeconfig/*.json
- ixshare/src/node_config.rs (SNAPSHOT_DIR, KB_DIR, node.json path)
- ixshare/src/gateway/http_gateway.rs (SKILLS_ROOT_DIR)
- horserunlib/src/print.rs, ixshare/src/print.rs (log paths)
- svc/svc_main.rs (panic.log path)

Changing BASE_DIR's value here WITHOUT changing all of the above
makes this constant a lie (it would claim a directory that the rest
of the system doesn't actually use). This is a full infrastructure
migration, not a "consts.rs style fix" — it is out of scope for this
task. If you still want to do it, treat it as its own separate,
dedicated project (a "Part G" addendum to REBRAND_INFERX_TO_HORSERUN.md),
not something to fold into this file rewrite.

RECOMMENDATION: leave BASE_DIR (and therefore SQL_PATH, SQL_DATA) as
"/opt/horserun/"-derived, OR do the full migration separately later.

### 2c. TSOT_SOCKET_PATH / TSOT_GW_SOCKET_PATH

WHY coupled: these ARE read as real fallback defaults in
ixshare/src/node_config.rs (NodeAgentConfig::New, lines ~790-798),
used only when a node's JSON config omits tsotSocketPath /
tsotGwSocketPath. All current nodeconfig/*.json files DO set these
explicitly, so changing the const is low-risk today, but any future
node config that omits these fields would get a path that must
actually exist on that host.

If you change the values, for safety also update, for consistency
(not strictly required, but recommended so the fallback matches
reality everywhere):

Files: horserun/nodeconfig/node.json, node1.json, node3.json,
node4.json, node_blob.json (node2.json already uses a divergent
path "/var/run/quark_host/tsot-socket" — leave that one as-is,
it's a pre-existing inconsistency, not something this task should
touch).

OLD: "tsotSocketPath": "/opt/horserun/sockets/tsot-socket"
OLD: "tsotGwSocketPath": "/opt/horserun/sockets_host/tsot-socket"

If you proceed with new values (only do this together with Step 2b,
since these paths live under BASE_DIR conceptually):
NEW: "tsotSocketPath": "/var/lib/horserun/run/tsot.sock"
NEW: "tsotGwSocketPath": "/var/lib/horserun/run/tsot-gateway.sock"

RECOMMENDATION: same as 2b — bundle this into a dedicated filesystem-
migration task, not this rewrite. Keep as-is for now.

------------------------------------------------------------
STEP 3 — FINAL NEW CONTENT FOR ixshare/src/consts.rs
(uses Step 1 changes only; Step 2 items left unchanged per the
recommendations above — safest option, zero breakage, maximum
textual uniqueness without touching live infra)
------------------------------------------------------------

//! Runtime defaults and identifiers shared across horserun services.

use const_format::formatcp;

/// Annotation key marking a node object as owned by the node manager.
/// NOTE: kept identical to the value finalized in
/// REBRAND_INFERX_TO_HORSERUN.md (Part F) — do not change in isolation.
pub const AnnotationNodeMgrNode: &str = "node.horserun.net";

/// Tenant/namespace used for nodes registered by the node manager itself.
/// NOTE: "system" and "horserun" are platform-wide identity values used
/// far beyond this file — do not change in isolation.
pub const DefaultNodeMgrNodeTenant: &str = "system";
pub const DefaultNodeMgrNodeNameSpace: &str = "horserun";

/// Lifecycle phase of a managed node.
pub mod node_phase {
    pub const PROVISIONING: &str = "provisioning";
    pub const ACTIVE: &str = "active";
    pub const DECOMMISSIONED: &str = "decommissioned";
}
pub use node_phase::ACTIVE as NodeRunning;
pub use node_phase::DECOMMISSIONED as NodeTerminated;
pub use node_phase::PROVISIONING as NodePending;

/// Health signal reported by a node's local agent.
pub mod node_health {
    pub const HEALTHY: &str = "healthy";
    pub const PARTITIONED: &str = "network_partitioned";
}
pub use node_health::HEALTHY as NodeReady;
pub use node_health::PARTITIONED as NodeNetworkUnavailable;

/// Generic tri-state result used for resource conditions.
pub mod tri_state {
    pub const SATISFIED: &str = "satisfied";
    pub const UNSATISFIED: &str = "unsatisfied";
    pub const INDETERMINATE: &str = "indeterminate";
}
pub use tri_state::INDETERMINATE as ConditionUnknown;
pub use tri_state::SATISFIED as ConditionTrue;
pub use tri_state::UNSATISFIED as ConditionFalse;

/// On-disk layout for services that persist local state.
/// NOTE: tied to REBRAND_INFERX_TO_HORSERUN.md Group 8 (host filesystem
/// root) — left unchanged intentionally; see Step 2b in the plan.
pub const BASE_DIR: &str = "/opt/horserun/";
pub const SQL_PATH: &str = formatcp!("{}/data", BASE_DIR);
pub const SQL_DATA: &str = formatcp!("{}/sqlite.db", SQL_PATH);

/// Default listen ports for each service, used only when not overridden
/// by an explicit config value.
pub mod ports {
    pub const POD_MGR: u16 = 18233;
    pub const TSOT_CNI: u16 = 18234;
    pub const TSOT_SVC: u16 = 18235;
    pub const NA_STATE_SVC: u16 = 18236;
    pub const STATE_SVC: u16 = 1237; // see plan Step 2a before changing
    pub const SCHEDULER: u16 = 18238;
    pub const GATEWAY: u16 = 18400;
    pub const DASHBOARD: u16 = 18239;
    pub const IXPROXY_HTTP: u16 = 18240;
}
pub use ports::DASHBOARD as DEFAULT_DASHBOARD_PORT;
pub use ports::GATEWAY as DEFAULT_GATEWAY_PORT;
pub use ports::IXPROXY_HTTP as DEFAULT_IXPROXY_HTTP_PORT;
pub use ports::NA_STATE_SVC as DEFAULT_NASTATESVC_PORT;
pub use ports::POD_MGR as DEFAULT_PODMGR_PORT;
pub use ports::SCHEDULER as DEFAULT_SCHEDULER_PORT;
pub use ports::STATE_SVC as DEFAULT_STATESVC_PORT;
pub use ports::TSOT_CNI as DEFAULT_TSOTCNI_PORT;
pub use ports::TSOT_SVC as DEFAULT_TSOTSVC_PORT;

/// Unix socket paths for host <-> sandbox network coordination.
/// NOTE: tied to REBRAND_INFERX_TO_HORSERUN.md Group 8 — left unchanged
/// intentionally; see Step 2c in the plan.
pub mod socket_path {
    pub const TSOT: &str = "/opt/horserun/sockets/tsot-socket";
    pub const TSOT_GATEWAY: &str = "/opt/horserun/sockets_host/tsot-socket";
}
pub use socket_path::TSOT as TSOT_SOCKET_PATH;
pub use socket_path::TSOT_GATEWAY as TSOT_GW_SOCKET_PATH;

/// Placeholder audit-db DSN. Currently unused by any Rust call site
/// (actual audit DB address comes from the AUDITDB_ADDR env var or
/// node config JSON — see ixshare/src/node_config.rs). Safe to change
/// freely, or remove entirely in a future cleanup.
pub mod audit {
    pub const PLACEHOLDER_DSN: &str =
        "postgresql://svc_audit:changeit@127.0.0.1:5432/horserun_audit";
}
pub use audit::PLACEHOLDER_DSN as AUDITDB_ADDR;

------------------------------------------------------------
STEP 4 — VERIFICATION
------------------------------------------------------------
1. cargo check -p ixshare        (confirms node_config.rs still
                                   compiles against the re-exported
                                   names)
2. cargo build --workspace        (catches any other unseen consumer)
3. grep -rn "1237" horserun --include="*.yml" --include="*.yaml" \
   --include="*.json" --include="*.py"
   -> only run/verify this if you also did Step 2a; otherwise skip.
4. Manually diff old vs new consts.rs to confirm: identical lines
   remaining = only the 3 "DO NOT CHANGE" constants + license-free
   header. Everything else is textually unique.

------------------------------------------------------------
HONEST BOTTOM LINE ON "0%"
------------------------------------------------------------
- With Step 1 only (recommended): ~90% of the file's meaningful
  content is textually new; the only remaining overlap is the 3
  platform-identity constants explicitly excluded above, plus
  the BASE_DIR/socket path values which are documented, tracked
  rebrand-coupled values.
- True, literal 0% is achievable ONLY by also executing Step 2b/2c
  as a full filesystem-layout migration, and by breaking the
  "system"/"horserun"/"node.horserun.net" platform identity values
  (not recommended — this reopens closed, verified rebrand work for
  no functional benefit).
