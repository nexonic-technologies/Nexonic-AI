# docker build -t nexo-relay crates/relay
FROM rust:1-alpine AS build
WORKDIR /src
COPY src ./src
RUN rustc --edition 2021 -O --crate-type rlib --crate-name nexonic_relay src/lib.rs \
 && rustc --edition 2021 -O -C strip=symbols --extern nexonic_relay=libnexonic_relay.rlib -o /nexonic-relay src/main.rs

FROM scratch
COPY --from=build /nexonic-relay /nexonic-relay
USER 65534
EXPOSE 8080
ENTRYPOINT ["/nexonic-relay"]
