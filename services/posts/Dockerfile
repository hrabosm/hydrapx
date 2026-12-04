# syntax=docker/dockerfile:1
# Build from the repo root (the workspace), not from this directory:
#   docker build -f services/posts/Dockerfile .

# ---- build stage ----
FROM rust:1-slim-trixie AS build
WORKDIR /src
COPY . .
# Cache mounts keep the crate registry and compiled dependencies between builds,
# so a source change only recompiles our crates. target/ lives in the cache and
# not in the image, so the binary is copied out in the same RUN.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p hydrapx-posts \
    && cp target/release/hydrapx-posts /hydrapx-posts

# ---- runtime stage ----
# glibc + libgcc only: no shell, no package manager. rustls means no OpenSSL.
# Migrations are embedded in the binary by sqlx::migrate!() at compile time.
FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=build /hydrapx-posts /usr/local/bin/hydrapx-posts
EXPOSE 4010
ENTRYPOINT ["/usr/local/bin/hydrapx-posts"]
