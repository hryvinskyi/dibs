# The yw server image. Build it from the repository root, which is the build context:
#
#   docker build -f deploy/Dockerfile -t yw .
#
# The context is the whole workspace, `web/` included: the server embeds the browser bundle at
# compile time.

ARG RUST_VERSION=1.99.1

# The embedding model's files, from its Hugging Face repository at a pinned revision. Each file is
# checked against deploy/embed-model.sha256, the digests the server itself checks at start-up, so
# a build never ships other files than the server accepts.
FROM rust:${RUST_VERSION}-bookworm AS model
ARG EMBED_MODEL_REVISION=5c38ec7c405ec4b44b94cc5a9bb96e735b38267a
WORKDIR /out/models/bge-small-en-v1.5
COPY deploy/embed-model.sha256 /embed-model.sha256
RUN for file in config.json tokenizer.json model.safetensors; do \
      curl -fsSL --retry 3 -o "$file" \
        "https://huggingface.co/BAAI/bge-small-en-v1.5/resolve/${EMBED_MODEL_REVISION}/$file" \
      || exit 1; \
    done \
 && sha256sum -c /embed-model.sha256

FROM rust:${RUST_VERSION}-bookworm AS build
WORKDIR /src
COPY . .
# The image's own toolchain builds the server. The pinned channel file would make rustup fetch
# the formatter and linter components, which a release build does not use.
RUN rm -f rust-toolchain.toml \
 && cargo build --release --locked -p yw-server \
 && install -D target/release/yw-server /out/yw-server \
 && mkdir -p /out/data /out/snapshots

FROM gcr.io/distroless/cc-debian12:nonroot
LABEL org.opencontainers.image.title="yw-server" \
      org.opencontainers.image.description="The yw coordination server" \
      org.opencontainers.image.source="https://github.com/hryvinskyi/yardwright" \
      org.opencontainers.image.licenses="MIT"
COPY --from=build /out/yw-server /yw-server
# bge-small-en-v1.5 is published under the MIT licence.
COPY --from=model /out/models /models
# The database and the snapshots are written by the unprivileged user the image runs as (65532);
# a named volume starts out owned by it, a bind-mounted directory must be handed to it.
COPY --from=build --chown=65532:65532 /out/data /data
COPY --from=build --chown=65532:65532 /out/snapshots /snapshots
ENV YW_DATABASE=/data/yw.db \
    YW_SNAPSHOT_DIR=/snapshots \
    YW_EMBED_MODEL_DIR=/models/bge-small-en-v1.5
VOLUME ["/data", "/snapshots"]
EXPOSE 8080
USER 65532:65532
# The image has no shell, so it cannot carry a HEALTHCHECK: probe GET /health from the orchestrator.
ENTRYPOINT ["/yw-server"]
