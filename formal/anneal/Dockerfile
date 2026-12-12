# Run cargo-anneal verification on x86_64 Linux (or macOS via Docker --platform linux/amd64)
FROM --platform=linux/amd64 rust:1.85-bookworm

RUN apt-get update && apt-get install -y --no-install-recommends \
    curl git ca-certificates build-essential && \
    rm -rf /var/lib/apt/lists/*

RUN cargo install --locked cargo-anneal --version 0.2.0-alpha.18 && \
    cargo anneal setup

WORKDIR /workspace
COPY . .

CMD ["cargo", "anneal", "verify", "--manifest-path", "crates/gm1-lut/Cargo.toml", "--proof-dir", "formal/anneal", "--select", "gm1_lut::pipeline::select_tetrahedron_33"]
