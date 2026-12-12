# build stage
FROM rust:1-alpine AS builder

# curl: utoipa-swagger-ui downloads Swagger UI assets at build time.
# openssl-libs-static: a static musl binary needs OpenSSL's .a archives.
RUN apk add --no-cache musl-dev openssl-dev openssl-libs-static pkgconfig bash build-base curl

WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
COPY cmd/ cmd/
# sqlx::migrate! embeds migrations/ at compile time.
COPY migrations/ migrations/
# No database during `docker build`: query macros use the .sqlx/ cache.
COPY .sqlx/ .sqlx/
ENV SQLX_OFFLINE=true

# Capped parallelism: heavy crates OOM a memory-limited build host otherwise.
RUN cargo build --release --bin api -j 2

# runtime stage
FROM alpine:3.20 AS runtime

RUN apk add --no-cache ca-certificates tzdata

WORKDIR /app

COPY --from=builder /app/target/release/api /app/api
COPY config/ /app/config/
COPY migrations/ /app/migrations/

ENV APP_ENV=production

EXPOSE 8080

ENTRYPOINT ["/app/api"]
