# Build context: an existing Linux bundle from `isk build-service`.
FROM ubuntu:24.04
WORKDIR /app
COPY --chown=65534:65534 isk worker contract.json ./
USER 65534:65534
EXPOSE 8080
ENTRYPOINT ["/app/isk", "serve-built", "/app", "--bind", "0.0.0.0:8080"]
