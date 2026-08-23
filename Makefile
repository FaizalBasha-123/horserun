ARCH := ${shell uname -m}
PLATFORM_VERSION ?= v0.6.0beta13
DB_VERSION ?= v0.6.0beta9
DASHBOARD_VERSION ?= v0.6.0beta15
RUNTIME_VERSION ?= v0.5.0
NA_VERSION ?= v0.5.0
RUNMODEL_VERSION ?= v0.2.6
SPDK_VERSION ?= v0.2.6

NODE_NAME=${shell hostname}
UBUNTU_VERSION :=$(shell lsb_release -sr)

.PHONY: svc

all: ctl dash spdk runmodel

WATCHED_DIR := ixshare svc

svc: $(shell find $(WATCHED_DIR) -type f)
	cargo +stable build --bin svc
	-sudo cp -f onenode_logging_config.yaml /opt/horserun/config/
	-sudo cp -f nodeconfig/node*.json /opt/horserun/config/	

svcdeploy: svc
	- mkdir -p ./target/svc
	-rm ./target/svc/* -rf
	- mkdir -p ./target/svc/horserun/config
	cp -f onenode_logging_config.yaml ./target/one 
	cp ./target/debug/svc ./target/svc 
	cp ./deployment/svc.Dockerfile ./target/svc/Dockerfile
	cp nodeconfig/node*.json ./target/svc/horserun/config
	cp ./deployment/svc-entrypoint.sh ./target/svc/svc-entrypoint.sh
	sudo docker build --network=host --build-arg UBUNTU_VERSION=$(UBUNTU_VERSION) -t horserun/horserun_platform:$(PLATFORM_VERSION) ./target/svc
# 	sudo docker image prune -f
	# sudo docker push horserun/horserun_platform:$(PLATFORM_VERSION)

nodeagent: $(shell find nodeagent -type f)
	# `-p nodeagent --bin nodeagent` (not `--bin nodeagent`): the workspace root
	# also declares the `qservice` package (ixctl/svc bins), so a bare `--bin
	# nodeagent` from the root resolves against the wrong default package and
	# fails with "no bin target named `nodeagent`". Select the member explicitly.
	cargo +stable build -p nodeagent --bin nodeagent
	-sudo mkdir -p /opt/horserun/data
	-sudo cp -f nodeconfig/node*.json /opt/horserun/config/

# Compile/verification gate for the nodeagent crate (Fix 3 of the remediation
# plan). This MUST pass before `horserun/horserun_na` is tagged/pushed. Clippy
# is scoped to the nodeagent crate only: full-workspace `-D warnings` still
# fails on ~346 PRE-EXISTING lints in the legacy `horserunlib`/`ixshare/build.rs`
# crates (see REBRAND_INFERX_TO_HORSERUN.md Part F) that are unrelated to this
# remediation plan; nodeagent itself is clippy-clean.
nodeagent-check: nodeagent
	cargo +stable build --workspace
	cargo +stable test -p nodeagent
	cargo +stable test --manifest-path nodeagent/dataplane/pod_shim/Cargo.toml
	cargo +stable clippy -p nodeagent --no-deps -- -D warnings

# Builds the pod_shim data-plane binary (standalone crate) used inside function
# containers; also staged into the nodeagent image build context.
podshim:
	cargo +stable build --manifest-path nodeagent/dataplane/pod_shim/Cargo.toml --release

# In-image build (option C, glibc fix): `nadeploy` stages the SOURCE TREE (not
# host-built binaries) and builds nodeagent + pod_shim INSIDE the focal Dockerfile
# builder stage. This removes the host-glibc coupling (a 22.04 host otherwise
# produces binaries referencing GLIBC_2.34+ that crash in the 20.04 container).
# The host-side `cargo +stable build` remains available via `make nodeagent` /
# `make podshim` for the compile/test gate (`nodeagent-check`).
nadeploy:
	- mkdir -p ./target/na
	-rm ./target/na/* -rf
	cp ./deployment/na.Dockerfile ./target/na/Dockerfile
	cp ./deployment/na-entrypoint.sh ./target/na/na-entrypoint.sh
	cp ./Cargo.toml ./target/na/Cargo.toml
	cp -r ./nodeagent ./target/na/nodeagent
	cp -r ./horserunlib ./target/na/horserunlib
	cp -r ./ixshare ./target/na/ixshare
	# Stage node config onto the host /opt/horserun/config tree: the na image
	# does NOT bake node.json (see docker-compose bind-mount), and the nodeagent
	# NODE_CONFIG panics at startup if /opt/horserun/config/node.json is absent.
	- sudo mkdir -p /opt/horserun/config
	- sudo cp -f nodeconfig/node*.json /opt/horserun/config/
	sudo docker build --network=host -t horserun/horserun_na:$(NA_VERSION) ./target/na
# 	sudo docker image prune -f
	# sudo docker push horserun/horserun_na:$(NA_VERSION)

pushna: nadeploy
	# sudo docker login -u horserun
	sudo docker push horserun/horserun_na:$(NA_VERSION)

# Builds the combined-mode `svc` binary as `./onenode` so one.Dockerfile /
# llava.Dockerfile's CMD ["./onenode"] resolves to the existing combined-mode
# service binary.
onenode:
	cargo +stable build --bin svc
	- mkdir -p ./target/one
	-rm ./target/one/* -rf
	cp ./target/debug/svc ./target/one/onenode
	cp onenode_logging_config.yaml ./target/one/
	cp nodeconfig/node.json ./target/one/
	sudo docker build --network=host -t horserun/horserun_one:$(PLATFORM_VERSION) ./target/one

hf:
	- mkdir -p ./target/hf
	cp -f ./deployment/hf.Dockerfile ./target/hf/Dockerfile
	cp -f ./deployment/download.py ./target/hf/download.py
	sudo docker build -t horserun/horserun_hfdownload:v0.1.0 ./target/hf

pushhf: hf
	sudo docker push horserun/horserun_hfdownload:v0.1.0

util:
	- mkdir -p ./target/util
	cp -f ./deployment/horserun_util.Dockerfile ./target/util/Dockerfile
	sudo docker build -t horserun/horserun_util:v0.2.0 ./target/util

pushutil: util
	# sudo docker login -u horserun
	sudo docker push horserun/horserun_util:v0.2.0

util_slim: 
	- mkdir -p ./target/util
	cp -f ./deployment/horserun_util_slim.Dockerfile ./target/util/Dockerfile
	sudo docker build -t horserun/horserun_util_slim:v0.1.0 ./target/util

# make download MODEL=remodlai/Qwen3-VL-30B-A3B-Instruct-AWQ
download:
	sudo docker run --rm \
	--network host \
    -v /opt/horserun/cache:/models \
    horserun/horserun_hfdownload:v0.1.0 \
        $(MODEL)

pushsvc: svcdeploy
	# sudo docker login -u horserun
	sudo docker tag horserun/horserun_platform:$(PLATFORM_VERSION) horserun/horserun_platform:$(PLATFORM_VERSION)
	sudo docker push horserun/horserun_platform:$(PLATFORM_VERSION)

pushall: pushsvc pushdb pushdash

ctl:
	# need to run "cargo install bindgen-cli"
	OPENSSL_STATIC=1 AWS_LC_SYS_PREGENERATING_BINDINGS=1 cargo +stable build --bin ixctl --release
	# sudo strip target/debug/ixctl
	-sudo cp -f ixctl_logging_config.yaml /opt/horserun/config/
	-sudo cp -f target/release/ixctl /opt/horserun/bin/

dash:
	mkdir -p ./target/dashboard
	-rm ./target/dashboard/* -rf
	cp ./dashboard/* ./target/dashboard -rL
	cp ./deployment/dashboard.Dockerfile ./target/dashboard/Dockerfile
	-sudo docker image rm horserun/horserun_dashboard:$(DASHBOARD_VERSION)
	sudo docker build -t horserun/horserun_dashboard:$(DASHBOARD_VERSION) ./target/dashboard

pushdash: dash
	# sudo docker login -u horserun
	sudo docker tag horserun/horserun_dashboard:$(DASHBOARD_VERSION) horserun/horserun_dashboard:$(DASHBOARD_VERSION)
	sudo docker push horserun/horserun_dashboard:$(DASHBOARD_VERSION)

runmodel:
	mkdir -p ./target/runmodel
	cp ./script/run_model.py ./target/runmodel
	cp ./script/run_stablediffusion.py ./target/runmodel
	cp ./deployment/vllm-opai.Dockerfile ./target/runmodel/Dockerfile
	-sudo docker image rm vllm-openai-upgraded:$(RUNMODEL_VERSION)
	sudo docker build -t vllm-openai-upgraded:$(RUNMODEL_VERSION) ./target/runmodel

spdk:
	mkdir -p ./target/spdk
	-rm ./target/spdk/* -rf
	cp ./deployment/spdk.Dockerfile ./target/spdk/Dockerfile
	-sudo docker image rm horserun/spdk-container:$(SPDK_VERSION)
	sudo docker build -t horserun/spdk-container:$(SPDK_VERSION) ./target/spdk

spdk2:
	mkdir -p ./target/spdk
	-rm ./target/spdk/* -rf
	cp ./deployment/spdk2.Dockerfile ./target/spdk/Dockerfile
	cp ./deployment/spdk.script ./target/spdk/entrypoint.sh
	-sudo docker image rm horserun/spdk-container2:$(SPDK_VERSION)
	sudo docker build -t horserun/spdk-container2:$(SPDK_VERSION) ./target/spdk

pushspdk:
	# sudo docker login -u horserun
	sudo docker tag horserun/spdk-container:$(SPDK_VERSION) horserun/spdk-container:$(SPDK_VERSION)
	sudo docker push horserun/spdk-container:$(SPDK_VERSION)
	sudo docker tag horserun/spdk-container2:$(SPDK_VERSION) horserun/spdk-container2:$(SPDK_VERSION)
	sudo docker push horserun/spdk-container2:$(SPDK_VERSION)

sql:
	sudo cp ./dashboard/sql/audit.sql /opt/horserun/config
	sudo cp ./dashboard/sql/billing.sql /opt/horserun/config
	sudo cp ./dashboard/sql/secret.sql /opt/horserun/config

db: 
	-mkdir -p ./target/postgres
	-rm ./target/postgres/* -rf
	cp ./dashboard/sql/*.sql ./target/postgres
	cp ./deployment/postgres-entrypoint.sh ./target/postgres/postgres-entrypoint.sh
	cp ./deployment/postgres.Dockerfile ./target/postgres/Dockerfile
	sudo docker build --network=host -t horserun/horserun_postgres:$(DB_VERSION) ./target/postgres
	sudo docker image prune -f
	# sudo docker push horserun/horserun_postgres:$(DB_VERSION)

pushdb: db
	sudo docker push horserun/horserun_postgres:$(DB_VERSION)

run:
	-sudo pkill -9 horserun
	@echo "LOCAL_IP=$$(hostname -I | awk '{print $$1}' | xargs)" > .env
	@echo "DashboardVersion=$(DASHBOARD_VERSION)" >> .env
	@echo "PlatformVersion=$(PLATFORM_VERSION)" >> .env
	@echo "DBVersion=$(DB_VERSION)" >> .env
	@echo "NA_VERSION=$(NA_VERSION)" >> .env
	@echo "HOSTNAME=$(NODE_NAME)" >> .env
	@echo "SECRET_DB_PASSWORD=$${SECRET_DB_PASSWORD:-123456}" >> .env
	@echo "AUDIT_DB_PASSWORD=$${AUDIT_DB_PASSWORD:-123456}" >> .env
	@echo "BILLING_DB_PASSWORD=$${BILLING_DB_PASSWORD:-123456}" >> .env
	@echo "KEYCLOAK_DB_PASSWORD=$${KEYCLOAK_DB_PASSWORD:-123456}" >> .env
	@echo "KEYCLOAK_ADMIN_PASSWORD=$${KEYCLOAK_ADMIN_PASSWORD:-admin}" >> .env
	@echo "KEYCLOAK_CLIENT_SECRET=$${KEYCLOAK_CLIENT_SECRET:-M2Dse5531tdtyipZdGizLEeoOVgziQRX}" >> .env
	@echo "HORSERUN_ADMIN_APIKEY=$${HORSERUN_ADMIN_APIKEY:-87831cdb-d07a-4dc1-9de0-fb232c9bf286}" >> .env
	@echo "ENFORCE_BILLING=$${ENFORCE_BILLING:-false}" >> .env
	@echo "STRIPE_SECRET_KEY=$${STRIPE_SECRET_KEY:-}" >> .env
	@echo "STRIPE_WEBHOOK_SECRET=$${STRIPE_WEBHOOK_SECRET:-}" >> .env
	@echo "HORSERUN_APIGW_ADDR=$${HORSERUN_APIGW_ADDR:-http://localhost:4000}" >> .env
	@echo "PLATFORM_CPUS=$${PLATFORM_CPUS:-20}" >> .env
	@echo "NA_CPUS=$${NA_CPUS:-20}" >> .env
	@echo "PROXY_CPUS=$${PROXY_CPUS:-20}" >> .env
	@echo "PROXY_ALLOC_MEMORY=$${PROXY_ALLOC_MEMORY:-180Gi}" >> .env
	@echo "PROXY_ALLOC_MEMORY_2M=$${PROXY_ALLOC_MEMORY_2M:-30Gi}" >> .env
	@echo "PROXY_CACHE_MEMORY=$${PROXY_CACHE_MEMORY:-20Gi}" >> .env
	@echo "PROXY_ALLOC_CPU=$${PROXY_ALLOC_CPU:-24}" >> .env
	- sudo rm -f /opt/horserun/log/*.log
	# - sudo rm -f /opt/horserun/log/onenode.log
	sudo docker compose -f docker-compose.yml up -d --remove-orphans
	rm .env

runblob:
	-sudo pkill -9 horserun
	@echo "LOCAL_IP=$$(hostname -I | tr ' ' '\n' | grep -v '^172\.' | head -n 1 | xargs)" > .env
	@echo "DashboardVersion=$(DASHBOARD_VERSION)" >> .env
	@echo "PlatformVersion=$(PLATFORM_VERSION)" >> .env
	@echo "DBVersion=$(DB_VERSION)" >> .env
	@echo "NA_VERSION=$(NA_VERSION)" >> .env
	@echo "HOSTNAME=$(NODE_NAME)" >> .env
	sudo docker compose -f docker-compose_blob.yml  build
	- sudo rm -f /opt/horserun/log/*.log
	sudo docker compose -f docker-compose_blob.yml up -d --remove-orphans
	cat .env
	rm .env

stop:
	sudo docker compose -f docker-compose.yml down
	
stopblob:
	sudo docker compose -f docker-compose_blob.yml down

runkblob:
	-sudo rm /opt/horserun/log/*.log
	sudo kubectl apply -f k8s/gateway-servicemonitor.yaml
	sudo kubectl apply -f k8s/scheduler-servicemonitor.yaml
	# sudo kubectl apply -f k8s/spdk.yaml
	sudo kubectl apply -f k8s/jaeger.yaml
	sudo kubectl apply -f k8s/etcd.yaml
	sudo kubectl apply -f k8s/keycloak_postgres.yaml
	sudo kubectl apply -f k8s/keycloak.yaml
	VERSION=$(DB_VERSION) envsubst < k8s/db-secret.yaml | sudo kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s/db-audit.yaml | sudo kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s/db-billing.yaml | sudo kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/statesvc.yaml | sudo kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/gateway.yaml | sudo kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/scheduler.yaml | sudo kubectl apply -f -
	# VERSION=$(NA_VERSION) envsubst < k8s/ixproxy.yaml | sudo kubectl apply -f -
	# VERSION=$(NA_VERSION) envsubst < k8s/nodeagent.yaml | sudo kubectl apply -f -
	VERSION=$(DASHBOARD_VERSION) envsubst < k8s/dashboard.yaml | sudo kubectl apply -f -
	# sudo kubectl apply -f k8s/dashboard.yaml
	sudo kubectl apply -f k8s/ingress.yaml
stopall:
	sudo kubectl delete all --all 

rundash:
	VERSION=$(DASHBOARD_VERSION) envsubst < k8s/dashboard.yaml | sudo kubectl apply -f -

stopdash:
	-sudo kubectl delete deployment horserun-dashboard

stopkeycloak:
	sudo kubectl delete deployment keycloak

runkeycloak:
	sudo kubectl apply -f k8s/keycloak.yaml


runstatesvc:
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/statesvc.yaml | sudo kubectl apply -f -

stopstatesvc:
	sudo kubectl delete deployment statesvc

rundb:
	VERSION=$(DB_VERSION) envsubst < k8s/db-audit.yaml | sudo kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s/db-billing.yaml | sudo kubectl apply -f -

runkdash:
	VERSION=$(DASHBOARD_VERSION) envsubst < k8s/dashboard.yaml | sudo kubectl apply -f -

stopkdash:
	sudo kubectl delete deployment horserun-dashboard

rungateway:
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/gateway.yaml | sudo kubectl apply -f -

stopgateway:
	sudo kubectl delete deployment gateway

runscheduler:
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/scheduler.yaml | sudo kubectl apply -f -

stopscheduler:
	sudo kubectl delete deployment scheduler

runsvc:
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/statesvc.yaml | sudo kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/gateway.yaml | sudo kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/scheduler.yaml | sudo kubectl apply -f -

stopsvc:
	-sudo kubectl delete deployment scheduler
	-sudo kubectl delete deployment gateway
	-sudo kubectl delete deployment statesvc

runna:
	# -sudo rm /opt/horserun/log/*.log
	VERSION=$(NA_VERSION) envsubst < k8s/nodeagent.yaml | sudo kubectl apply -f -
stopna:
# 	sudo kubectl delete DaemonSet ixproxy
	sudo kubectl delete DaemonSet nodeagent-blob
	sudo kubectl delete DaemonSet nodeagent-file

runproxy:
	VERSION=$(NA_VERSION) envsubst < k8s/ixproxy.yaml | sudo kubectl apply -f -
stopproxy:
	sudo kubectl delete DaemonSet ixproxy

runnaall:
	# -sudo rm /opt/horserun/log/*.log
	VERSION=$(NA_VERSION) envsubst < k8s/ixproxy.yaml | sudo kubectl apply -f -
	VERSION=$(NA_VERSION) envsubst < k8s/nodeagent.yaml | sudo kubectl apply -f -
stopnaall:
	sudo kubectl delete DaemonSet ixproxy
	sudo kubectl delete DaemonSet nodeagent-blob
	sudo kubectl delete DaemonSet nodeagent-file

restartgw:
	sudo kubectl delete deployment gateway
	sudo kubectl apply -f k8s/gateway.yaml

runallcw:
	-rm /opt/horserun/log/*.log
	kubectl apply -f k8s/etcd.yaml
	kubectl apply -f k8s/keycloak_postgres.yaml
	kubectl apply -f k8s/keycloak.yaml
	VERSION=$(DB_VERSION) envsubst < k8s/db-secret.yaml | kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s/db-audit.yaml | kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s/db-billing.yaml | sudo kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/statesvc.yaml | kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/gateway.yaml | kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/scheduler.yaml | kubectl apply -f -
	VERSION=$(NA_VERSION) envsubst < k8s/ixproxy.yaml | kubectl apply -f -
	VERSION=$(NA_VERSION) envsubst < k8s/nodeagent.yaml | kubectl apply -f -
	VERSION=$(DASHBOARD_VERSION) envsubst < k8s/dashboard.yaml | kubectl apply -f -
	VERSION=$(DASHBOARD_VERSION) envsubst < k8s/dashboard_lb.yaml | kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/gw_lb.yaml | kubectl apply -f -
	kubectl apply -f k8s/ingress.yaml

runallfw:
# 	-rm /opt/horserun/log/*.log
	kubectl apply -f k8s/etcd.yaml
	kubectl apply -f k8s/keycloak_postgres.yaml
	kubectl apply -f k8s/keycloak.yaml
	VERSION=$(DB_VERSION) envsubst < k8s/db-secret.yaml | kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s/db-audit.yaml | kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s/db-billing.yaml | sudo kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/statesvc.yaml | kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/gateway.yaml | kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/scheduler.yaml | kubectl apply -f -
	VERSION=$(NA_VERSION) envsubst < k8s/ixproxy.yaml | kubectl apply -f -
	VERSION=$(NA_VERSION) envsubst < k8s/nodeagent.yaml | kubectl apply -f -
	VERSION=$(DASHBOARD_VERSION) envsubst < k8s/dashboard.yaml | kubectl apply -f -
	VERSION=$(DASHBOARD_VERSION) envsubst < k8s/dashboard_lb.yaml | kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/gw_lb.yaml | kubectl apply -f -
	kubectl apply -f k8s/ingress.yaml

runallnb:
	-sudo rm /opt/horserun/log/*.log
	sudo kubectl apply -f k8s/etcd.yaml
	sudo kubectl apply -f k8s/keycloak_postgres.yaml
	sudo kubectl apply -f k8s/keycloak.yaml
	VERSION=$(DB_VERSION) envsubst < k8s/db-secret.yaml | sudo kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s/db-audit.yaml | sudo kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s/db-billing.yaml | sudo kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/statesvc.yaml | sudo kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/gateway.yaml | sudo kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/scheduler.yaml | sudo kubectl apply -f -
	VERSION=$(NA_VERSION) envsubst < k8s/ixproxy-nb.yaml | sudo kubectl apply -f -
	VERSION=$(NA_VERSION) envsubst < k8s/nodeagent-nb.yaml | sudo kubectl apply -f -
	VERSION=$(DASHBOARD_VERSION) envsubst < k8s/dashboard.yaml | sudo kubectl apply -f -
	sudo kubectl apply -f k8s/ingress.yaml

runallnbmg:
	-sudo rm /opt/horserun/log/*.log
	sudo kubectl apply -f k8s/etcd.yaml
	sudo kubectl apply -f k8s/keycloak_postgres.yaml
	sudo kubectl apply -f k8s/keycloak.yaml
	VERSION=$(DB_VERSION) envsubst < k8s/db-secret.yaml | sudo kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s/db-audit.yaml | sudo kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s/db-billing.yaml | sudo kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/statesvc.yaml | sudo kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/gateway.yaml | sudo kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/scheduler.yaml | sudo kubectl apply -f -
	VERSION=$(NA_VERSION) envsubst < k8s/ixproxy-nbmg.yaml | sudo kubectl apply -f -
	VERSION=$(NA_VERSION) envsubst < k8s/nodeagent-nbmg.yaml | sudo kubectl apply -f -
	VERSION=$(DASHBOARD_VERSION) envsubst < k8s/dashboard-nb.yaml | sudo kubectl apply -f -
	sudo kubectl apply -f k8s/ingress.yaml

runallcx:
	-rm /opt/horserun/log/*.log
	kubectl apply -f k8s/etcd.yaml
	kubectl apply -f k8s/keycloak_postgres.yaml
	kubectl apply -f k8s/keycloak.yaml
	VERSION=$(DB_VERSION) envsubst < k8s/db-secret.yaml | kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s/db-audit.yaml | kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s/db-billing.yaml | sudo kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/statesvc.yaml | kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/gateway.yaml | kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/scheduler.yaml | kubectl apply -f -
	VERSION=$(NA_VERSION) envsubst < k8s/ixproxy.yaml | kubectl apply -f -
	VERSION=$(NA_VERSION) envsubst < k8s/nodeagent.yaml | kubectl apply -f -
	VERSION=$(DASHBOARD_VERSION) envsubst < k8s/dashboard.yaml | kubectl apply -f -
	VERSION=$(DASHBOARD_VERSION) envsubst < k8s/dashboard_lb.yaml | kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s/gw_lb.yaml | kubectl apply -f -
	kubectl apply -f k8s/ingress.yaml

runallcwnew:
	-sudo rm /opt/horserun/log/*.log
	# kubectl apply -f k8s1/billing-secrets.yaml
	kubectl apply -f k8s1/billing-sql-scripts-configmap.yaml
	kubectl apply -f k8s1/etcd.yaml
	kubectl apply -f k8s1/keycloak_postgres.yaml
	kubectl apply -f k8s1/keycloak.yaml
	VERSION=$(DB_VERSION) envsubst < k8s1/db-secret.yaml | kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s1/db-audit.yaml | kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s1/db-billing.yaml | kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s1/statesvc.yaml | kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s1/gateway-cwnew.yaml | kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s1/scheduler.yaml | kubectl apply -f -
	VERSION=$(NA_VERSION) envsubst < k8s1/ixproxy-cwnew.yaml | kubectl apply -f -
	VERSION=$(NA_VERSION) envsubst < k8s1/nodeagent-cwnew.yaml | kubectl apply -f -
	VERSION=$(DASHBOARD_VERSION) envsubst < k8s1/dashboard-cwnew.yaml | kubectl apply -f -
	kubectl apply -f k8s1/ingress-cwnew.yaml
	kubectl apply -f k8s1/billing-cronjobs.yaml

runall:
# 	-sudo rm /opt/horserun/log/*.log
	kubectl apply -f k8s1/billing-secrets.yaml
	kubectl apply -f k8s1/billing-sql-scripts-configmap.yaml
	kubectl apply -f k8s1/etcd.yaml
	kubectl apply -f k8s1/keycloak_postgres.yaml
	kubectl apply -f k8s1/keycloak.yaml
	kubectl apply -f k8s1/horserun-kb-pvc.yaml
	VERSION=$(RUNTIME_VERSION) envsubst < k8s1/binary-updater.yaml | kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s1/db-secret.yaml | kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s1/db-audit.yaml | kubectl apply -f -
	VERSION=$(DB_VERSION) envsubst < k8s1/db-billing.yaml | kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s1/statesvc.yaml | kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s1/gateway.yaml | kubectl apply -f -
	VERSION=$(PLATFORM_VERSION) envsubst < k8s1/scheduler.yaml | kubectl apply -f -
# 	VERSION=$(NA_VERSION) envsubst < k8s1/ixproxy.yaml | kubectl apply -f -
	VERSION=$(NA_VERSION) envsubst < k8s1/nodeagent.yaml | kubectl apply -f -
	VERSION=$(DASHBOARD_VERSION) envsubst < k8s1/dashboard.yaml | kubectl apply -f -
# 	kubectl apply -f k8s1/ingress-cwnew.yaml
	kubectl apply -f k8s1/billing-cronjobs.yaml

binupdate:
	VERSION=$(RUNTIME_VERSION) envsubst < k8s1/binary-updater.yaml | kubectl apply -f -
