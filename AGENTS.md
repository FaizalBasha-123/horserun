# horserun — Agent Instructions

## ⚠️ ACTIVE REBRAND: inferx → horserun (READ FIRST)

The platform is being **fully rebranded from `inferx` to `horserun`**. This is an
ongoing, coordinated multi-layer refactor that is **NOT a find-and-replace**.

- **The single source of truth for the change map is `REBRAND_INFERX_TO_HORSERUN.md`**
  at the repo root. It contains the target mapping, all 10 cross-layer dependency
  groups ("if you change X you MUST also change Y"), the exhaustive per-file/line
  inventory, execution order + verification gates, gotchas, and a status tracker.
- **MANDATORY:** Before editing, creating, or analyzing ANY file that contains
  `inferx` (case-insensitive), read `REBRAND_INFERX_TO_HORSERUN.md` first. It is
  already exhaustive and verified — never re-derive it.
- **NEVER rename one side of a dependency group alone.** Changing the tenant string,
  admin username, realm name, DB column, HTTP header, JS global, annotation key, host
  path, image name, or env var without its coupled counterparts silently breaks auth,
  tenant isolation, DB queries, or container scheduling.
- **Resuming in a new session:** read `REBRAND_INFERX_TO_HORSERUN.md`, check **Part F
  (Status tracker)** to see which phases are complete, start from the first incomplete
  phase, and run that phase's verification gate before proceeding. Do not re-derive the
  map — continue where it left off.
- **Discipline:** never mock or hand-wave. Be exhaustive and honest. If a change is
  risky or a reference is unresolved, call it out explicitly and record it in Part F.
  (Note: the `horserun_na` nodeagent image is now buildable from source — see
  `Makefile nodeagent/nadeploy` and `deployment/na.Dockerfile`; only its
  `cuda-checkpoint`/CRIU steps still require hardware verification.)

> Baseline scale: `inferx` ~2072, `InferX` ~205, `INFERX` ~64 occurrences across
> ~404 files. Full detail in `REBRAND_INFERX_TO_HORSERUN.md`.

---

## Security — Phase 1: Security steps for future projects

### 1. During development (the code)
- **Never hardcode secrets** — no DB passwords, API keys, or SSH keys in code. Use environment variables (`.env` files).
- **Sanitize inputs** — always use parameterized queries for databases (prevents SQL injection); validate and sanitize all user forms.
- **Keep dependencies updated** — run automated tools like `npm audit` or `pip audit` before deploying to catch known CVEs in third-party packages.

### 2. During deployment (the infrastructure)
- **Lock down ports** — close every port except what's necessary. Keep DB ports (e.g. `3306` MySQL, `6379` Redis) closed to the public internet entirely.
- **Use SSH keys, not passwords** — disable password login for SSH, use cryptographic SSH keys, and change the default SSH port (22) to a custom number.
- **Hide behind Cloudflare (correctly)** — the backend server firewall must only accept traffic from Cloudflare's official IP ranges. Leaving it open lets attackers bypass Cloudflare and hit the server directly.
- **Block system files** — block public web access to sensitive dirs like `.git/` or `.DS_Store` in the web-server config (Nginx/Apache).

## Security — Phase 2: Prompting an LLM for secure coding
When using LLMs to write code or deploy scripts, never just ask for "working code" (that prioritizes simplicity over security). Explicitly prompt the AI to include security layers.

### Prompt template 1 — writing code securely
> "I am building a [insert language/framework, e.g., Node.js Express] application for a school dashboard. Write the code for a user login and data retrieval system. Ensure the code follows strict security best practices, including input sanitization, protection against SQL Injection, secure password hashing using bcrypt, and robust error handling that does not leak system paths."

### Prompt template 2 — deploying a server securely
> "I am deploying a production web application on an Ubuntu server using [Nginx / Docker / Apache]. Provide a step-by-step checklist and commands to harden this server. Specifically, show me how to block access to hidden folders (like .git), how to configure the firewall (UFW) to block database ports from the public, and how to securely handle environment variables so secrets aren't exposed."

### Prompt template 3 — reviewing existing code
> "Act as a Senior Cyber Security Auditor. Review the following code snippet for potential vulnerabilities (OWASP Top 10). Identify any risks regarding data exposure, broken authentication, or injection flaws, and provide the secure, corrected version of the code: [Insert Code Here]"
