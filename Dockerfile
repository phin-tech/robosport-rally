# The match server, plus the browser build of the game that it hosts. `rally-sandbox` is in here too, and
# is meant to run as a second container without the data volume.

FROM --platform=$BUILDPLATFORM debian:trixie-slim AS web
ARG BUILDARCH
WORKDIR /godot
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl unzip libfontconfig1
# Checksums come from SHA512-SUMS.txt in the same Godot release.
RUN set -eu; \
    case "$BUILDARCH" in \
        amd64) arch=x86_64; sum=b639ca9c1ddea39bb3df89bd5283a51ca6047467abe6b25e9436566f2b2082ede633025073989ecf39c7d5d3c2493d80ea13e3af6dd5e261bbf89e462d6d2214 ;; \
        arm64) arch=arm64; sum=8ff111327573eb8a91bbf9d1915e467687788d766402b3cdd4bf3da5f1254fc35df18e5e0a406410f3fd8645b13a4b3cac7288ec36f3733b4b0f04dc71d9cd4a ;; \
    esac; \
    from=https://github.com/godotengine/godot/releases/download/4.7-stable; \
    curl -fsSLo godot.zip "$from/Godot_v4.7-stable_linux.$arch.zip"; \
    curl -fsSLo templates.tpz "$from/Godot_v4.7-stable_export_templates.tpz"; \
    echo "$sum  godot.zip" | sha512sum -c; \
    echo "1035dfde4edcc2472bb0c0b9610ce3ee9302642c2b9957e9066372f9f6bb759ab250c8887551a66f0bc5f51bbd9a58bb45e33a0f29844e97615a9b1138c1120e  templates.tpz" | sha512sum -c; \
    unzip -q godot.zip; \
    mv "Godot_v4.7-stable_linux.$arch" /usr/local/bin/godot; \
    templates=/root/.local/share/godot/export_templates/4.7.stable; \
    mkdir -p "$templates"; \
    unzip -qj templates.tpz 'templates/web_nothreads_*.zip' templates/version.txt -d "$templates"; \
    rm godot.zip templates.tpz
COPY game /src/game
# Godot can fail to export and still exit without an error, so check the result.
RUN mkdir -p /src/build/web \
    && godot --headless --path /src/game --import \
    && godot --headless --path /src/game --export-release Web ../build/web/index.html \
    && test -s /src/build/web/index.wasm && test -s /src/build/web/index.pck \
    && gzip -9k /src/build/web/index.wasm /src/build/web/index.js /src/build/web/index.pck

FROM rust:1.98-slim-trixie AS server
WORKDIR /src/server
COPY docs /src/docs
COPY examples /src/examples
COPY game/assets/fonts /src/game/assets/fonts
COPY server .
RUN cargo build --release --locked

FROM rust:1.98-slim-trixie AS sandbox
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl unzip protobuf-compiler
COPY scripts/get-monty.sh scripts/get-monty-web.sh /
RUN /get-monty.sh /out/monty && /get-monty-web.sh /web-monty
WORKDIR /src/sandbox
COPY sandbox .
RUN cargo build --release --locked && mv target/release/rally-sandbox /out/

FROM debian:trixie-slim
RUN install -d -o 10001 -m 700 /data
COPY --from=server /src/server/target/release/rally-server /usr/local/bin/
COPY --from=sandbox /out/ /usr/local/bin/
COPY --from=web /src/build/web /app/web
COPY --from=sandbox /web-monty /app/python
ENV RALLY_MONTY=/usr/local/bin/monty RALLY_ADDR=0.0.0.0:8788 RALLY_WEB_DIR=/app/web RALLY_PYTHON_DIR=/app/python RALLY_DATA_DIR=/data
USER 10001
EXPOSE 8788
CMD ["rally-server"]
