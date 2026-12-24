# syntax=docker/dockerfile:1

FROM --platform=$BUILDPLATFORM ghcr.io/pnpm/pnpm:12.30.1@sha256:3124aecab7198bf53e203bad0cb9bb21e07840bffaad6482737bc7ec28c4a448 AS pnpm

FROM --platform=$BUILDPLATFORM node:26.15.1-trixie-slim@sha256:a74d637856659a6f5bb7e8e815a0c9c0be1901711ae0d0279c1e8a53e8d0c27e AS web-base

COPY --from=pnpm --chmod=0755 /opt/pnpm/pnpm /usr/local/bin/pnpm

WORKDIR /src/web

FROM web-base AS web-deps

COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./

RUN --mount=type=cache,id=horse-pnpm,target=/pnpm/store,sharing=locked \
    pnpm install --frozen-lockfile --prefer-offline --store-dir=/pnpm/store

FROM web-deps AS web-build

COPY web/ ./
COPY graphql/ /src/graphql/

RUN pnpm build

FROM gcr.io/distroless/nodejs24-debian13:nonroot@sha256:5fdb66b60fd1637afb585b529db7d4a3c58df77d6deecae93e6fb918844497fe AS web-runtime

ENV NODE_ENV=production \
    HOST=0.0.0.0 \
    PORT=3000

WORKDIR /app

COPY --link --from=web-build --chown=65532:65532 /src/web/.output/ ./.output/

USER 65532:65532

EXPOSE 3000

CMD [".output/server/index.mjs"]

FROM lukemathwalker/cargo-chef:0.1.78-rust-1.100.1-trixie@sha256:885f118718e924b191b9e413a1607351f9d15d94f37ac06e8c26bf8c27708ad6 AS rust-chef

WORKDIR /src

FROM rust-chef AS rust-planner

RUN --mount=type=bind,source=Cargo.toml,target=Cargo.toml \
    --mount=type=bind,source=Cargo.lock,target=Cargo.lock \
    --mount=type=bind,source=apps,target=apps \
    --mount=type=bind,source=adapters,target=adapters \
    --mount=type=bind,source=contexts,target=contexts \
    --mount=type=bind,source=platform,target=platform \
    cargo chef prepare --recipe-path /tmp/recipe.json

FROM rust-chef AS rust-build

ARG TARGETARCH
ENV CARGO_TARGET_DIR=/target/${TARGETARCH}

COPY --from=rust-planner /tmp/recipe.json recipe.json

RUN --mount=type=cache,id=horse-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=horse-cargo-git,target=/usr/local/cargo/git,sharing=locked \
    cargo chef cook --locked --release --recipe-path recipe.json -p horse-api

RUN --mount=type=bind,source=Cargo.toml,target=Cargo.toml \
    --mount=type=bind,source=Cargo.lock,target=Cargo.lock \
    --mount=type=bind,source=apps,target=apps \
    --mount=type=bind,source=adapters,target=adapters \
    --mount=type=bind,source=contexts,target=contexts \
    --mount=type=bind,source=platform,target=platform \
    --mount=type=cache,id=horse-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=horse-cargo-git,target=/usr/local/cargo/git,sharing=locked \
    cargo build --locked --release -p horse-api \
    && mkdir -p /out \
    && cp "${CARGO_TARGET_DIR}/release/horse-api" /out/api

FROM docker.io/arigaio/atlas:1.4.6-distroless@sha256:cf798820ef5a34f0a8d2166a76ce8d6abba676086d39026e9e370c89739e205e AS atlas

FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd AS rust-runtime

WORKDIR /app

COPY --link --from=rust-build --chown=65532:65532 --chmod=0555 /out/api ./api
COPY --link --from=atlas --chown=65532:65532 --chmod=0555 /atlas /usr/local/bin/atlas
COPY --link --chown=65532:65532 atlas-rust.hcl ./atlas-rust.hcl
COPY --link --chown=65532:65532 rust-migrations/ ./rust-migrations/

USER 65532:65532

EXPOSE 8080

CMD ["/app/api"]
