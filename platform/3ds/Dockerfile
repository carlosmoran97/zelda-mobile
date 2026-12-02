FROM devkitpro/devkitarm@sha256:116afba8df8453961de2936ffab20dd441edf4d682856c1ec8b0e53d7ed0bbf5
RUN apt-get update -qq && apt-get install -y --no-install-recommends clang libclang-dev \
    && rm -rf /var/lib/apt/lists/*
RUN curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs -o /tmp/rustup-init.sh \
    && sh /tmp/rustup-init.sh -y --profile minimal --default-toolchain nightly-2025-07-25 --component rust-src \
    && rm /tmp/rustup-init.sh
WORKDIR /project
ENV PATH="/root/.cargo/bin:/opt/devkitpro/devkitARM/bin:/opt/devkitpro/tools/bin:${PATH}"
CMD ["sleep", "infinity"]
