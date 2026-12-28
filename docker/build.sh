#!/bin/sh
set -eu

native=$(dpkg --print-architecture)
cargo build --workspace --locked --release
install -D target/release/updater /out/bin/updater
install -D -m 0644 agent/install.sh /out/agent/install.sh

export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=x86_64-linux-gnu-gcc
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc
export CARGO_TARGET_ARM_UNKNOWN_LINUX_GNUEABIHF_LINKER=arm-linux-gnueabihf-gcc
export X86_64_UNKNOWN_LINUX_GNU_OPENSSL_LIB_DIR=/usr/lib/x86_64-linux-gnu
export AARCH64_UNKNOWN_LINUX_GNU_OPENSSL_LIB_DIR=/usr/lib/aarch64-linux-gnu
export ARM_UNKNOWN_LINUX_GNUEABIHF_OPENSSL_LIB_DIR=/usr/lib/arm-linux-gnueabihf
export OPENSSL_INCLUDE_DIR=/usr/include

for arch in amd64 arm64 armhf; do
    case "$arch" in
        "$native") dir=target/release ;;
        amd64) target=x86_64-unknown-linux-gnu ;;
        arm64) target=aarch64-unknown-linux-gnu ;;
        armhf) target=arm-unknown-linux-gnueabihf ;;
    esac
    if [ "$arch" != "$native" ]; then
        cargo build --locked --release -p updater-agent --target "$target"
        dir=target/$target/release
    fi
    binary=/out/dist/updater-agent-$arch
    install -D "$dir/updater-agent" "$binary"
    # The authenticated SHA-256 of install.sh also pins each binary.
    hash=$(sha256sum "$binary")
    sed -i "s/@sha256-$arch@/${hash%% *}/" /out/agent/install.sh
done
ln -s "updater-agent-$native" /out/dist/updater-agent
target/release/updater-agent version > /out/dist/agent-version
