# List the available recipes.
@_default:
    just --list --unsorted

# Print the toolchain versions this checkout resolves to.
doctor:
    @echo "rustc   $(rustc --version)"
    @echo "rustfmt $(rustfmt --version)"
    @echo "clippy  $(cargo clippy --version)"
    @echo "just    $(just --version)"

# Install the toolchain components the recipes rely on.
setup:
    rustup show
    rustup component add rustfmt clippy
    @echo "ready"

# Format every crate.
fmt:
    cargo fmt --all

# Verify formatting without touching the files.
fmt-check:
    cargo fmt --all --check

# Lint every target with warnings promoted to errors.
clippy:
    cargo clippy --workspace --all-targets --all-features -- -D warnings

# Run the unit and integration tests.
test:
    cargo test --workspace --all-features

# Run the tests with stdout shown.
test-nocapture:
    cargo test --workspace --all-features -- --nocapture

# The full local gate: formatting, lints, tests and docs.
check: fmt-check clippy test doc

# Build all targets in debug mode.
build:
    cargo build --workspace --all-targets

# Build optimised binaries into target/release.
release:
    cargo build --workspace --release

# Run the CLI; arguments are forwarded.
run *args:
    cargo run --quiet --package blpconvert -- {{args}}

# Decode every sample into `out/`.
samples:
    @mkdir -p out
    cargo run --quiet --package blpconvert -- --output out samples/*.blp

# Show the metadata of every sample.
info:
    cargo run --quiet --package blpconvert -- --info --verbose samples/*.blp

# Build the API documentation, failing on rustdoc warnings.
doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features

# Build the API documentation and open it.
doc-open:
    cargo doc --workspace --no-deps --all-features --open

# Line coverage report in LCOV format (requires `cargo install cargo-llvm-cov`).
coverage:
    cargo llvm-cov --workspace --all-features --lcov --output-path lcov.info
    @echo "report written to lcov.info"

# Check dependencies for known advisories (requires `cargo install cargo-audit`).
audit:
    cargo audit

# Check licences, duplicates and sources (requires `cargo install cargo-deny`).
deny:
    cargo deny check

# List dependencies that have newer versions (requires `cargo install cargo-outdated`).
outdated:
    cargo outdated --workspace

# Install the binary into ~/.cargo/bin.
install:
    cargo install --path crates/blpconvert --locked

# Install a pre-commit hook that runs the quick gate.
hooks:
    mkdir -p .git/hooks
    printf '#!/bin/sh\nexec just check\n' > .git/hooks/pre-commit
    chmod +x .git/hooks/pre-commit
    @echo "installed .git/hooks/pre-commit"

# Remove build artefacts and generated output.
clean:
    cargo clean
    rm -rf out lcov.info
