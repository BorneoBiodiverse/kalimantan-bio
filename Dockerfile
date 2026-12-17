# Rust API server for the KalimantanBio workspace.
#
# The build stage is pinned to the toolchain that built and tested this
# workspace locally: rustc 1.98.1 / cargo 1.98.1.
FROM rust:1.98.1-slim-bookworm AS rust-build-stage

ARG APP_HOME=/app

WORKDIR ${APP_HOME}

# Manifests first so the dependency graph is cached independently of source
# edits. Cargo.lock is copied because the build runs with --locked.
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    cargo build --release --locked -p api-server

# Runtime stage: no toolchain, only glibc plus the CA bundle.
FROM debian:bookworm-slim AS rust-run-stage

ARG APP_HOME=/app

WORKDIR ${APP_HOME}

RUN addgroup --system rustapi \
  && adduser --system --ingroup rustapi rustapi

RUN apt-get update && apt-get install --no-install-recommends -y \
  ca-certificates \
  && rm -rf /var/lib/apt/lists/*

COPY --from=rust-build-stage --chown=rustapi:rustapi \
  ${APP_HOME}/target/release/api-server /usr/local/bin/api-server

# Runtime data. With DATABASE_URL unset the server loads this fixture from the
# cwd-relative path it uses by default (SPECIES_FIXTURE). Every other fixture in
# the workspace is embedded at compile time via include_str!.
COPY --chown=rustapi:rustapi \
  crates/shared/fixtures/species.json \
  ${APP_HOME}/crates/shared/fixtures/species.json

# Search vocabulary, loaded at runtime by species-search (vocab.rs).
COPY --chown=rustapi:rustapi \
  crates/species-search/config/vocabulary.txt \
  ${APP_HOME}/crates/species-search/config/vocabulary.txt

# The append-only revision log (REVISIONS_LOG, default relationship_revisions.json)
# is written next to the cwd, so the working directory must be owned by the
# runtime user.
RUN chown rustapi:rustapi ${APP_HOME}

ENV PORT=3000

EXPOSE 3000

USER rustapi

CMD ["/usr/local/bin/api-server"]
