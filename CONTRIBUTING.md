# Contributing to herder

Thanks for helping. herder is pre-1.0 and moves fast, so a short note first saves everyone
time:

- **Bugs:** open an [issue](https://github.com/herder-sh/herder/issues/new/choose) with your
  herder version (`herder --version`), OS, and the output of `herder doctor`.
- **Ideas:** open an issue before a large change, so we can agree on the shape first.
- **Security issues:** never in a public issue. See [SECURITY.md](SECURITY.md).

## Pull requests

[AGENTS.md](AGENTS.md) holds the working rules for every contributor, human or agent: branch
names, which crates own which contracts, code rules and tests. Before you push, run:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Tests use the fake adapter and recorded fixtures; never call a real provider in a test.

By contributing you agree that your work is licensed under [Apache-2.0](LICENSE).
