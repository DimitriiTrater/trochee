# Contributing to Trochee

## Building

See the [build instructions](README.md#build-and-run) for prerequisites.
`cargo build --locked` includes audio calls.

## Pull Requests

When making changes to `trochee`, please make sure to:

- Add new tests for fixed bugs and new features whenever possible
- Add new documentation with new features

If you're adding a large amount of new code, please make sure to look at a test
coverage report and ensure that your tests sufficiently cover your changes.

You can generate an HTML report with [cargo-tarpaulin] by running:

```
% cargo tarpaulin --avoid-cfg-tarpaulin --out html
```

## Tests

```sh
cargo test --locked
cargo test --locked --no-default-features --features bundled,desktop
cargo clippy --locked --all-targets -- -D warnings
cargo +nightly fmt --all -- --check
```

Call tests use a virtual audio device and local WebRTC peers. If you test
against a real Matrix client, include its version and the result in the PR.

[cargo-tarpaulin]: https://github.com/xd009642/tarpaulin

<!-- Modified by DimitriiTrater for Trochee, a fork of iamb. -->
