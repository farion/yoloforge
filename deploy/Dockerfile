FROM rust:1.98-bookworm@sha256:93ce27a88655056a51dbdd8f5f2d7ddc071c7b0070fb288a37b5a285fc83971e AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY prompts ./prompts
COPY shared ./shared
COPY docs/chat-administration.md ./docs/chat-administration.md
COPY vendor ./vendor
COPY spikes/opencode/Cargo.toml ./spikes/opencode/Cargo.toml
COPY spikes/opencode/src ./spikes/opencode/src
RUN cargo build --locked --release -p factoryd

FROM ubuntu:24.04@sha256:2198e4c65076e9cb0b3d695219df667c0e3b0072da64ca3c2648aca17dcecaf5
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends ca-certificates curl git git-lfs python3 python3-psycopg libssl3t64 && rm -rf /var/lib/apt/lists/* \
    && git lfs install --system --skip-repo \
    && groupadd --gid 10001 factory && useradd --uid 10001 --gid factory --no-create-home factory \
    && install -d -o factory -g factory -m 0700 /data
COPY --from=build /src/target/release/factoryd /usr/local/bin/factoryd
COPY deploy/install-opencode.sh /tmp/install-opencode.sh
RUN sh /tmp/install-opencode.sh && rm /tmp/install-opencode.sh
COPY scripts/install-rtk.py crates/factory-opencode/rtk-distribution.json /tmp/
RUN python3 /tmp/install-rtk.py --manifest /tmp/rtk-distribution.json --directory /usr/local/bin \
    && rm /tmp/install-rtk.py /tmp/rtk-distribution.json
ENV FACTORY_RTK_BIN=/usr/local/bin/rtk
COPY crates/factory-opencode/runtime/package.json crates/factory-opencode/runtime/bun.lock crates/factory-opencode/runtime/bunfig.toml crates/factory-opencode/runtime/tsconfig.json /usr/local/lib/yoloforge-opencode/
COPY crates/factory-opencode/runtime/*.js /usr/local/lib/yoloforge-opencode/
COPY crates/factory-opencode/runtime/no-claude-binary/package.json /usr/local/lib/yoloforge-opencode/no-claude-binary/
RUN BUN_BE_BUN=1 /usr/local/bin/opencode --no-env-file --config=/usr/local/lib/yoloforge-opencode/bunfig.toml install --cwd=/usr/local/lib/yoloforge-opencode --frozen-lockfile --ignore-scripts \
    && BUN_BE_BUN=1 /usr/local/bin/opencode --no-env-file --no-install --config=/usr/local/lib/yoloforge-opencode/bunfig.toml --tsconfig-override=/usr/local/lib/yoloforge-opencode/tsconfig.json /usr/local/lib/yoloforge-opencode/server.js --check
ENV FACTORY_OPENCODE_BIN=/usr/local/bin/opencode
ENV FACTORY_OPENCODE_RUNTIME_DIR=/usr/local/lib/yoloforge-opencode
ENV FACTORY_FILESYSTEM_SCOPE=container
COPY --chmod=0755 scripts/factory-backup.py /usr/local/bin/factory-backup
COPY --chmod=0755 scripts/migrate-factory-store.py /usr/local/bin/migrate-factory-store
USER 10001:10001
WORKDIR /data
EXPOSE 7432
HEALTHCHECK --interval=60s --timeout=3s --start-period=10s --retries=3 CMD curl --fail --silent http://127.0.0.1:7432/healthz >/dev/null || exit 1
ENTRYPOINT ["/usr/local/bin/factoryd"]
CMD ["--listen","0.0.0.0:7432","--allow-container-network","--database","/data/factory.sqlite3"]
