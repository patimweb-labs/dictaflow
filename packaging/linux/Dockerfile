# Build image for the Rust/egui app on Linux. Mirrors what CI uses, so a
# failure here is a failure there.
#
# The speech engine links prebuilt static sherpa-onnx libraries that its build
# script downloads from GitHub, so no C++ build step or cmake is needed — the
# toolchain only has to provide the native libs eframe (glow, x11, wayland),
# cpal (ALSA + PipeWire-Systemton), arboard, rfd (xdg-portal) and ashpd (zbus)
# depend on, plus Xvfb and mesa software rendering for the headless end-to-end
# run. Das PipeWire-Backend von cpal baut pipewire-sys/libspa-sys über bindgen;
# dafür braucht es libpipewire-0.3-dev, libspa-0.2-dev und libclang.
#
# `BASE` can be overridden (e.g. to a locally cached image) when Docker Hub is
# rate-limited; the default tracks a recent Debian from the public ECR mirror.
ARG BASE=public.ecr.aws/docker/library/rust:1-slim-trixie
FROM ${BASE}

# Clippy and rustfmt for the CI lint gate (the slim image does not ship them).
RUN rustup component add clippy rustfmt

RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential pkg-config ca-certificates \
        libasound2-dev \
        libpipewire-0.3-dev libspa-0.2-dev \
        libclang-dev clang \
        libxkbcommon-dev libxkbcommon-x11-dev \
        libwayland-dev \
        libx11-dev libxcursor-dev libxrandr-dev libxi-dev \
        libxext-dev libxfixes-dev \
        libgl1-mesa-dev libegl1-mesa-dev \
        libdbus-1-dev \
        xvfb libgl1-mesa-dri mesa-vulkan-drivers \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src
ENV CARGO_TARGET_DIR=/src/target-linux
CMD ["cargo", "build", "--release"]
