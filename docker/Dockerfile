# Cross-compilation image for pibox-screen: Rust + zig (cargo-zigbuild) with the
# static musl targets for the Raspberry Pi. Built and used by the Makefile.
FROM ghcr.io/rust-cross/cargo-zigbuild:latest
RUN rustup target add armv7-unknown-linux-musleabihf arm-unknown-linux-musleabihf
