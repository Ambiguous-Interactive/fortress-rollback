#!/usr/bin/env bash
# Install the Rust version and the components that rust-toolchain.toml names (#1303). Without a
# component, rustup installs it at the first use of cargo. Several processes then get in each
# other's way.

set -euo pipefail

pin_file="${GITHUB_WORKSPACE:-.}/rust-toolchain.toml"
toolchain="$(sed -n 's/^channel = "\([^"]*\)"[[:space:]]*$/\1/p' "$pin_file")"
if [[ ! "$toolchain" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "::error::rust-toolchain.toml must name one exact version, such as 1.101.0; got '$toolchain'."
  exit 1
fi

pinned_components="$(sed -n 's/^components = \[\(.*\)\][[:space:]]*$/\1/p' "$pin_file" | tr -d '"')"

for item in "$pinned_components" "${REQUESTED_COMPONENTS:-}" "${REQUESTED_TARGETS:-}"; do
  if [[ ! "$item" =~ ^[A-Za-z0-9._,\ -]*$ ]]; then
    echo "::error::Invalid component or target list '$item'."
    exit 1
  fi
done

# macOS ships Bash 3.2, where an empty array fails under `set -u`. This one is never empty.
install_args=(--profile minimal --no-self-update)
components="$pinned_components ${REQUESTED_COMPONENTS:-}"
targets="${REQUESTED_TARGETS:-}"
for component in ${components//,/ }; do
  install_args+=(--component "$component")
done
for target in ${targets//,/ }; do
  install_args+=(--target "$target")
done

for attempt in 1 2 3; do
  if rustup toolchain install "$toolchain" "${install_args[@]}"; then
    rustup default "$toolchain"
    echo "toolchain=$toolchain" >> "$GITHUB_OUTPUT"
    rustup run "$toolchain" rustc --version --verbose
    exit 0
  fi
  echo "::warning::rustup attempt $attempt of 3 failed."
  sleep 10
done
echo "::error::Could not install Rust $toolchain."
exit 1
