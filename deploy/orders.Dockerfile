# Context: a Linux service bundle plus showcase/orders/shop.py.
FROM python:3.12-slim
WORKDIR /app
COPY --chown=65534:65534 isk worker contract.json shop.py ./
RUN mkdir /data && chown 65534:65534 /data
USER 65534:65534
EXPOSE 8090
ENTRYPOINT ["python3", "-B", "shop.py", "--db", "/data/orders.sqlite", "--isk", "/app/isk", "--bundle", "/app", "--host", "0.0.0.0"]
