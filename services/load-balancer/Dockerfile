# syntax=docker/dockerfile:1
# Build from the repo root (the workspace), not from this directory:
#   docker build -f services/load-balancer/Dockerfile .

# ---- build stage ----
FROM rust:1-slim-trixie AS build
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p hydrapx-load-balancer \
    && cp target/release/hydrapx-load-balancer /hydrapx-load-balancer

# ---- runtime stage ----
FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=build /hydrapx-load-balancer /usr/local/bin/hydrapx-load-balancer
EXPOSE 4000
ENTRYPOINT ["/usr/local/bin/hydrapx-load-balancer"]
