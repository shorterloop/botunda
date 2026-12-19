FROM node:22-bookworm-slim AS web
WORKDIR /work/frontend
COPY frontend/package*.json ./
RUN npm ci --ignore-scripts --no-audit --no-fund
COPY frontend/ ./
RUN npm run build

FROM rust:1-bookworm AS build
COPY --from=web /work/frontend/dist /work/frontend/dist
WORKDIR /work
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY server/Cargo.toml ./server/
COPY server/src ./server/src
RUN cargo build --locked --release -p roundtable

FROM debian:bookworm-slim
ENV RT_BIND=0.0.0.0
COPY --from=build /work/target/release/roundtable /usr/local/bin/roundtable
ENTRYPOINT ["/usr/local/bin/roundtable", "hosted"]
