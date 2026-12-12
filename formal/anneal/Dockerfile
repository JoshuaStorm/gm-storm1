# Run cargo-anneal verification on x86_64 Linux (or macOS via Docker --platform linux/amd64)
FROM --platform=linux/amd64 rust:bookworm

RUN apt-get update && apt-get install -y --no-install-recommends \
    curl git ca-certificates build-essential bubblewrap && \
    rm -rf /var/lib/apt/lists/*

RUN cargo install --locked cargo-anneal --version 0.2.0-alpha.18 && \
    cargo anneal setup --clear-old < /dev/null

WORKDIR /workspace
COPY . .

CMD ["cargo", "anneal", "verify", "--request", "formal/anneal/request.json", "--receipt-out", "/tmp/anneal_receipt.json"]
