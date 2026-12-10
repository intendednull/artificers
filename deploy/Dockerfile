# Copies prebuilt artefacts only (tech §4.5, §6): nothing is compiled here. deploy/deploy.sh
# stages them into deploy/stage/ from the Nix shell:
#   stage/relay  static musl relay binary
#   stage/dist/  trunk web build (wasm-opt'd, with .br siblings)
# distroless/static: no shell or libc, CA certificates, a nonroot user.
FROM gcr.io/distroless/static-debian12:nonroot
COPY stage/relay /relay
COPY stage/dist /dist
ENV RELAY_ADDR=0.0.0.0:8080 RELAY_STATIC_DIR=/dist
EXPOSE 8080
USER nonroot
ENTRYPOINT ["/relay"]
