# Fortress Rollback Development Container
#
# Optimized for fast builds using cargo-binstall (pre-built binaries).
# Full build: ~3-5 min (vs ~25 min compiling from source).
# With pre-built image from GHCR: ~30 seconds (pull only).
#
# Tools included:
# - TLA+ model checker
# - Kani bounded model checker
# - Miri (undefined behavior detection)
# - Z3 theorem prover
# - Various cargo tools for testing, coverage, and profiling

FROM mcr.microsoft.com/devcontainers/rust:2-1-trixie

# Use bash for all RUN commands to ensure consistent shell behavior
SHELL ["/bin/bash", "-c"]

# Avoid prompts from apt
ENV DEBIAN_FRONTEND=noninteractive

# ============================================================================
# Layer 1: System dependencies (apt)
# ============================================================================
RUN apt-get update && apt-get install -y --no-install-recommends \
    # Build essentials
    build-essential \
    cmake \
    pkg-config \
    libssl-dev \
    # LLVM/Clang (for Kani, Z3 Rust bindings via bindgen, and other tools)
    clang \
    llvm \
    lld \
    libclang-dev \
    # Java (for TLA+)
    default-jdk \
    # Visualization
    graphviz \
    # Networking tools (for network testing)
    iproute2 \
    iputils-ping \
    netcat-openbsd \
    bubblewrap \
    socat \
    tcpdump \
    # Debugging and profiling
    valgrind \
    gdb \
    strace \
    ltrace \
    # Python (for Z3 and scripting)
    python3 \
    python3-pip \
    python3-venv \
    # Additional utilities
    curl \
    wget \
    git \
    jq \
    yq \
    # High-performance CLI tools available in apt
    ripgrep \
    fd-find \
    fzf \
    bat \
    htop \
    ncdu \
    silversearcher-ag \
    && rm -rf /var/lib/apt/lists/*

# Install linux-perf if available (architecture dependent)
RUN apt-get update && \
    if apt-get install -y --no-install-recommends linux-perf; then \
        echo "linux-perf: installed"; \
    else \
        echo "linux-perf: skipped (not available for this architecture)"; \
    fi && \
    rm -rf /var/lib/apt/lists/*

# ============================================================================
# Layer 2: Direct downloads (TLA+, actionlint, Vale)
# ============================================================================
COPY .tla-tools-version /tmp/tla-tools-version
COPY .tla-tools-digest /tmp/tla-tools-digest
RUN TLA_TOOLS_VERSION="$(tr -d '[:space:]' < /tmp/tla-tools-version)" && \
    TLA_TOOLS_DIGEST="$(tr -d '[:space:]' < /tmp/tla-tools-digest)" && \
    mkdir -p /opt/tla && \
    curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-delay 2 --retry-all-errors --max-time 120 \
      "https://github.com/Ambiguous-Interactive/fortress-rollback/releases/download/tla-tools-v${TLA_TOOLS_VERSION}/tla2tools.jar" \
      -o /opt/tla/tla2tools.jar && \
    printf '%s  %s\n' "${TLA_TOOLS_DIGEST}" /opt/tla/tla2tools.jar | sha256sum -c - && \
    printf '%s\n' "${TLA_TOOLS_VERSION}" > /opt/tla/.version

# Note: devcontainer.json containerEnv overrides this to the workspace copy
ENV TLA_TOOLS_JAR=/opt/tla/tla2tools.jar

# Install the Z3 version matched by the Rust bindings, pytest for the agent
# preflight's release/toolchain suites, pytest-xdist at the version CI's Script
# Tests job pins (`-n auto`), and yamllint; make Z3's shared library the
# default for both development builds and verification binaries.
RUN pip3 install --no-cache-dir --break-system-packages \
      z3-solver==5.1.0.0 yamllint pytest==9.2.0 pytest-xdist==3.8.0 && \
    Z3_PACKAGE_DIR="$(python3 -c \
      'from pathlib import Path; import z3; print(Path(z3.__file__).parent)')" && \
    printf '%s\n' "${Z3_PACKAGE_DIR}/lib" > /etc/ld.so.conf.d/z3-solver.conf && \
    ldconfig

# Install actionlint (GitHub Actions linter): a fixed release, the same one as
# ci-lint.yml, checked against the digests from its checksums file.
RUN ACTIONLINT_VERSION="1.7.12" && \
    ARCH="$(uname -m)" && \
    if [ "$ARCH" = "aarch64" ] || [ "$ARCH" = "arm64" ]; then \
        ACTIONLINT_ARCH="arm64"; \
        ACTIONLINT_SHA256="325e971b6ba9bfa504672e29be93c24981eeb1c07576d730e9f7c8805afff0c6"; \
    else \
        ACTIONLINT_ARCH="amd64"; \
        ACTIONLINT_SHA256="8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8"; \
    fi && \
    curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-delay 2 --retry-all-errors --max-time 120 \
      "https://github.com/rhysd/actionlint/releases/download/v${ACTIONLINT_VERSION}/actionlint_${ACTIONLINT_VERSION}_linux_${ACTIONLINT_ARCH}.tar.gz" \
      -o /tmp/actionlint.tar.gz && \
    printf '%s  %s\n' "${ACTIONLINT_SHA256}" /tmp/actionlint.tar.gz | sha256sum -c - && \
    tar -xzf /tmp/actionlint.tar.gz -C /usr/local/bin actionlint && \
    rm /tmp/actionlint.tar.gz && \
    chmod +x /usr/local/bin/actionlint

# Install Vale (prose linter) - architecture aware
RUN VALE_VERSION="3.19.0" && \
    ARCH="$(uname -m)" && \
    if [ "$ARCH" = "aarch64" ] || [ "$ARCH" = "arm64" ]; then VALE_ARCH="arm64"; else VALE_ARCH="64-bit"; fi && \
        curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-delay 2 --retry-all-errors --max-time 120 "https://github.com/errata-ai/vale/releases/download/v${VALE_VERSION}/vale_${VALE_VERSION}_Linux_${VALE_ARCH}.tar.gz" \
      -o /tmp/vale.tar.gz && \
    tar -xzf /tmp/vale.tar.gz -C /usr/local/bin vale && \
    rm /tmp/vale.tar.gz && \
    chmod +x /usr/local/bin/vale

# Install rumdl (Rust Markdown linter/formatter) and lychee (Rust link checker).
# Both releases publish checksums; verify them before installing.
RUN set -eux; \
    RUMDL_VERSION="0.3.11"; \
    LYCHEE_VERSION="0.24.2"; \
    ARCH="$(uname -m)"; \
    if [ "$ARCH" = "aarch64" ] || [ "$ARCH" = "arm64" ]; then \
        TARGET="aarch64-unknown-linux-gnu"; \
    else \
        TARGET="x86_64-unknown-linux-gnu"; \
    fi; \
    curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-delay 2 --retry-all-errors --max-time 120 \
        "https://github.com/rvben/rumdl/releases/download/v${RUMDL_VERSION}/rumdl-v${RUMDL_VERSION}-${TARGET}.tar.gz" \
        -o /tmp/rumdl.tar.gz; \
    curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-delay 2 --retry-all-errors --max-time 120 \
        "https://github.com/rvben/rumdl/releases/download/v${RUMDL_VERSION}/rumdl-v${RUMDL_VERSION}-${TARGET}.tar.gz.sha256" \
        -o /tmp/rumdl.tar.gz.sha256; \
    printf '%s  %s\n' "$(awk '{print $1}' /tmp/rumdl.tar.gz.sha256)" /tmp/rumdl.tar.gz | sha256sum -c -; \
    tar -xzf /tmp/rumdl.tar.gz -C /usr/local/bin rumdl; \
    curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-delay 2 --retry-all-errors --max-time 120 \
        "https://github.com/lycheeverse/lychee/releases/download/lychee-v${LYCHEE_VERSION}/lychee-${TARGET}.tar.gz" \
        -o /tmp/lychee.tar.gz; \
    curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-delay 2 --retry-all-errors --max-time 120 \
        "https://github.com/lycheeverse/lychee/releases/download/lychee-v${LYCHEE_VERSION}/lychee-${TARGET}.tar.gz.sha256" \
        -o /tmp/lychee.tar.gz.sha256; \
    printf '%s  %s\n' "$(awk '{print $1}' /tmp/lychee.tar.gz.sha256)" /tmp/lychee.tar.gz | sha256sum -c -; \
    tar -xzf /tmp/lychee.tar.gz -C /tmp "lychee-${TARGET}/lychee"; \
    install -m 0755 "/tmp/lychee-${TARGET}/lychee" /usr/local/bin/lychee; \
    rm -rf /tmp/rumdl.tar.gz* /tmp/lychee.tar.gz* "/tmp/lychee-${TARGET}"; \
    rumdl --version; \
    lychee --version

# ============================================================================
# Layer 3: Node.js and linting tools
# ============================================================================
RUN curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-delay 2 --retry-all-errors --max-time 120 https://deb.nodesource.com/setup_22.x -o /tmp/nodesource_setup.sh && \
    bash /tmp/nodesource_setup.sh && \
    rm /tmp/nodesource_setup.sh && \
    apt-get install -y --no-install-recommends nodejs && \
    pip3 install --no-cache-dir --break-system-packages --ignore-installed prek==0.6.1 && \
    rm -rf /var/lib/apt/lists/*

# ============================================================================
# Layer 4: Rust toolchains and components (as vscode user)
# ============================================================================
USER vscode

# Keep global npm installs writable by the remote user. Explicit @latest tags
# resolve when the image is built; the post-create hook refreshes them again so
# a cached image does not pin stale AI CLI versions.
ENV NPM_CONFIG_PREFIX=/home/vscode/.local
ENV NPM_CONFIG_CACHE=/home/vscode/.cache/npm
ENV PATH=/home/vscode/.local/bin:${PATH}
RUN mkdir -p "${NPM_CONFIG_PREFIX}/bin" "${NPM_CONFIG_PREFIX}/lib/node_modules" "${NPM_CONFIG_CACHE}" && \
    npm install --global --no-audit --no-fund \
        --allow-scripts=@opencode/cli,@anthropic-ai/claude-code \
        @nanocollective/nanocoder@latest \
        @opencode/cli@latest \
        @openai/codex@latest \
        @anthropic-ai/claude-code@latest \
        @github/copilot@latest \
        mcp-remote@latest \
        @z_ai/mcp-server@latest && \
    npm cache clean --force

# Install Rust nightly toolchain (required for Miri and some Kani features)
RUN rustup install nightly && \
    rustup component add rust-src --toolchain nightly && \
    rustup component add llvm-tools-preview --toolchain nightly

# Install Miri (undefined behavior detector)
RUN rustup +nightly component add miri

# ============================================================================
# Layer 5: cargo-binstall (enables fast pre-built binary downloads)
# ~10 seconds instead of ~18 minutes compiling from source
# ============================================================================
ENV BINSTALL_DISABLE_TELEMETRY=true
RUN set -e && \
    ARCH="$(uname -m)" && \
    CARGO_BIN_DIR="${CARGO_HOME:-$HOME/.cargo}/bin" && \
    if [ "$ARCH" = "aarch64" ] || [ "$ARCH" = "arm64" ]; then \
        BINSTALL_ARCH="aarch64-unknown-linux-musl"; \
    else \
        BINSTALL_ARCH="x86_64-unknown-linux-musl"; \
    fi && \
    mkdir -p "$CARGO_BIN_DIR" && \
    echo "Installing cargo-binstall for ${BINSTALL_ARCH}" && \
    curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-delay 2 --retry-all-errors --max-time 120 "https://github.com/cargo-bins/cargo-binstall/releases/latest/download/cargo-binstall-${BINSTALL_ARCH}.tgz" \
      -o /tmp/cargo-binstall.tgz && \
    tar -xzf /tmp/cargo-binstall.tgz -C "$CARGO_BIN_DIR" && \
    rm /tmp/cargo-binstall.tgz && \
        cargo-binstall -V

# ============================================================================
# Layer 6: Verification & testing tools (via binstall - pre-built binaries)
# These are the most critical tools, installed first for cache stability
# ============================================================================
RUN for tool in cargo-nextest cargo-audit cargo-deny cargo-tarpaulin cargo-llvm-cov cargo-mutants cargo-careful flamegraph; do \
        cargo binstall --no-confirm "$tool" \
            || echo "$tool: failed to install"; \
    done

# ============================================================================
# Layer 7: Development workflow tools (via binstall)
# ============================================================================
RUN for tool in cargo-watch sccache; do \
        cargo binstall --no-confirm "$tool" \
            || echo "$tool: failed to install"; \
    done

# cargo-shear at the exact release CI pins in ci-quality.yml (#792). The asset
# reports `Version: dev`, so only the digest proves which build is installed.
RUN set -eux; \
    CARGO_SHEAR_VERSION="1.13.3"; \
    ARCH="$(uname -m)"; \
    if [ "$ARCH" = "aarch64" ] || [ "$ARCH" = "arm64" ]; then \
        TARGET="aarch64-unknown-linux-musl"; \
        CARGO_SHEAR_SHA256="189c2f1974d677951c8990716624fdabd31bf9dc342f2f1cb7785f89c78c3ab3"; \
    else \
        TARGET="x86_64-unknown-linux-musl"; \
        CARGO_SHEAR_SHA256="21ba04662e0eaa6059ca7e1adf48f3bdf1c6656b613b926f3bda0dc6f5b38f82"; \
    fi; \
    curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-delay 2 --retry-all-errors --max-time 120 \
        "https://github.com/Boshen/cargo-shear/releases/download/v${CARGO_SHEAR_VERSION}/cargo-shear-${TARGET}.tar.gz" \
        -o /tmp/cargo-shear.tar.gz; \
    printf '%s  %s\n' "${CARGO_SHEAR_SHA256}" /tmp/cargo-shear.tar.gz | sha256sum -c -; \
    tar -xzf /tmp/cargo-shear.tar.gz -C /tmp cargo-shear; \
    install -m 0755 /tmp/cargo-shear "${CARGO_HOME:-$HOME/.cargo}/bin/cargo-shear"; \
    rm -f /tmp/cargo-shear /tmp/cargo-shear.tar.gz; \
    cargo shear --version

# typos at the release CI's crate-ci/typos action pins in ci-quality.yml. The
# agent-typos hook skips silently without it, while CI blocks on it.
RUN set -eux; \
    TYPOS_VERSION="1.53.0"; \
    ARCH="$(uname -m)"; \
    if [ "$ARCH" = "aarch64" ] || [ "$ARCH" = "arm64" ]; then \
        TARGET="aarch64-unknown-linux-musl"; \
        TYPOS_SHA256="836dc050ba38f728ec8ed35ecb6d47d2959a8a6a9f22003c2dac0e08e605f7e6"; \
    else \
        TARGET="x86_64-unknown-linux-musl"; \
        TYPOS_SHA256="e9f7ad767336661a22b4977e929bdb8fef3d3d1ddb630e0cace651058e762681"; \
    fi; \
    curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-delay 2 --retry-all-errors --max-time 120 \
        "https://github.com/crate-ci/typos/releases/download/v${TYPOS_VERSION}/typos-v${TYPOS_VERSION}-${TARGET}.tar.gz" \
        -o /tmp/typos.tar.gz; \
    printf '%s  %s\n' "${TYPOS_SHA256}" /tmp/typos.tar.gz | sha256sum -c -; \
    tar -xzf /tmp/typos.tar.gz -C /tmp ./typos; \
    install -m 0755 /tmp/typos "${CARGO_HOME:-$HOME/.cargo}/bin/typos"; \
    rm -f /tmp/typos /tmp/typos.tar.gz; \
    typos --version | grep -F "typos-cli ${TYPOS_VERSION}"

# ============================================================================
# Layer 8: High-performance CLI tools (via binstall)
# These are optional -- each tool installs independently so one failure
# does not block the others.
# ============================================================================
RUN for tool in eza git-delta du-dust duf procs sd hyperfine tokei zoxide tealdeer bottom; do \
        cargo binstall --no-confirm "$tool" \
            || echo "$tool: skipped (no prebuilt binary)"; \
    done

# Tools the repository's skills and scripts call that previously existed only
# in a hand-maintained cargo volume. wasm-bindgen-cli must match the locked
# `wasm-bindgen` crate and the ci-wasm-runtime.yml pin.
RUN for tool in cargo-semver-checks cross cargo-outdated wasm-bindgen-cli@0.2.130; do \
        cargo binstall --no-confirm "$tool" \
            || echo "$tool: skipped (no prebuilt binary)"; \
    done

# ============================================================================
# Layer 9: Kani verifier (compiled from source - no pre-built binary available)
# This is the heaviest layer (~3-4 min). Cached unless the `.kani-version` pin
# changes; the exact pin keeps local `cargo kani --only-codegen` behavior aligned
# with the required PR gate.
# ============================================================================
COPY .kani-version /tmp/kani-version
RUN KANI_VERSION="$(tr -d '[:space:]' < /tmp/kani-version)" && \
    cargo install --locked kani-verifier --version "=${KANI_VERSION}" && \
    (cargo kani setup || echo "Kani setup may need to complete on first use")

# ============================================================================
# Layer 10: Remaining source-compiled tools (each isolated for cache stability)
# ============================================================================
RUN cargo install cargo-fuzz || echo "cargo-fuzz requires nightly"

RUN cargo install cargo-geiger || echo "cargo-geiger optional"

RUN cargo install cargo-spellcheck || echo "cargo-spellcheck optional"

# ============================================================================
# Layer 11: Environment and helper scripts
# ============================================================================
ENV RUST_BACKTRACE=1
# Keep incremental builds enabled in the interactive dev container. CI
# workflows set CARGO_INCREMENTAL=0 explicitly for reproducible clean builds.
ENV CARGO_INCREMENTAL=1

USER root

# Create Cargo's cache mount points (devcontainer.json mounts volumes on
# registry/ and git/ only) with the toolchain group's ownership. Docker seeds a
# new named volume from the image directory, so the volumes start writable.
RUN mkdir -p /usr/local/cargo/registry /usr/local/cargo/git && \
    chown vscode:rustlang /usr/local/cargo/registry /usr/local/cargo/git && \
    chmod 2775 /usr/local/cargo/registry /usr/local/cargo/git

# Create helper script for running TLA+
RUN echo '#!/bin/bash\njava -XX:+UseParallelGC -Xmx4g -jar /opt/tla/tla2tools.jar "$@"' > /usr/local/bin/tlc && \
    chmod +x /usr/local/bin/tlc

# Create helper script for SANY (TLA+ parser)
RUN echo '#!/bin/bash\njava -cp /opt/tla/tla2tools.jar tla2sany.SANY "$@"' > /usr/local/bin/sany && \
    chmod +x /usr/local/bin/sany

COPY --chmod=0755 .devcontainer/zai-mcp-vision.sh /usr/local/bin/zai-mcp-vision
COPY --chmod=0755 .devcontainer/zai-mcp-remote.sh /usr/local/bin/zai-mcp-remote

# Record every build input this image COPYs, so post-start can warn when the
# workspace has changed them without a rebuild (.devcontainer/check-image-inputs.sh).
# Keep this after the other COPYs: the layer changes with every input edit.
COPY .devcontainer/Dockerfile .devcontainer/zai-mcp-vision.sh .devcontainer/zai-mcp-remote.sh /etc/fortress-devcontainer/inputs/.devcontainer/
COPY .kani-version .tla-tools-version .tla-tools-digest /etc/fortress-devcontainer/inputs/
RUN cd /etc/fortress-devcontainer/inputs && \
    sha256sum .devcontainer/Dockerfile .devcontainer/zai-mcp-vision.sh .devcontainer/zai-mcp-remote.sh \
        .kani-version .tla-tools-version .tla-tools-digest \
        > /etc/fortress-devcontainer/build-inputs.sha256 && \
    rm -rf /etc/fortress-devcontainer/inputs

# Switch back to vscode user
USER vscode

WORKDIR /workspaces/fortress-rollback

# Fail the build when the image lacks a tool that repository hooks, scripts, or
# skills call, or when Kani differs from the `.kani-version` pin (issue #889).
# Kani 0.67 prints "cargo-kani X" on stdout; later releases print
# "Kani Rust Verifier X (cargo plugin)" on stderr. Accept either form exactly.
# devcontainer.json must keep every mount off /usr/local/cargo/bin so the
# container sees these binaries; test_devcontainer_layout.py enforces that.
RUN for tool in rumdl lychee typos sccache sd hyperfine cargo-binstall cargo-shear \
        cargo-kani cargo-semver-checks cross cargo-outdated wasm-bindgen-test-runner; do \
        command -v "$tool" >/dev/null 2>&1 \
            || { echo "missing from image: $tool" >&2; exit 1; }; \
    done && \
    KANI_VERSION="$(tr -d '[:space:]' < /tmp/kani-version)" && \
    cargo kani --version 2>&1 \
        | grep -qE "^(cargo-kani|Kani Rust Verifier) ${KANI_VERSION//./\\.}( |\$)" \
        || { echo "Kani does not match the ${KANI_VERSION} pin" >&2; exit 1; }

# Set up aliases for high-performance tools
# Note: fd-find installs as 'fdfind' on Debian, bat as 'batcat'
# eza, delta, dust, duf, procs are installed via binstall and have standard names
# tealdeer installs as 'tldr'
RUN echo '\n# High-performance tool aliases\nalias fd="fdfind"\nalias bat="batcat"\nalias cat="batcat --paging=never"\nalias top="htop"\n\n# Optional tool aliases (installed via binstall; may not be present)\ncommand -v eza >/dev/null 2>&1 && alias ls="eza"\ncommand -v eza >/dev/null 2>&1 && alias ll="eza -la"\ncommand -v eza >/dev/null 2>&1 && alias la="eza -la"\ncommand -v eza >/dev/null 2>&1 && alias tree="eza --tree"\ncommand -v delta >/dev/null 2>&1 && alias diff="delta"\ncommand -v dust >/dev/null 2>&1 && alias du="dust"\ncommand -v duf >/dev/null 2>&1 && alias df="duf"\ncommand -v procs >/dev/null 2>&1 && alias ps="procs"\n\n# Initialize zoxide (smart cd) if available\ncommand -v zoxide >/dev/null 2>&1 && eval "$(zoxide init bash)"\n\n# Conditionally enable sccache if available\nif command -v sccache >/dev/null 2>&1; then\n  export RUSTC_WRAPPER=sccache\nfi\n' >> ~/.bashrc

# Print tool versions on first login (via .bashrc)
RUN echo '\n# Fortress Rollback Development Environment\nif [ -f /workspaces/fortress-rollback/.devcontainer/welcome.sh ]; then\n  source /workspaces/fortress-rollback/.devcontainer/welcome.sh\nfi' >> ~/.bashrc
