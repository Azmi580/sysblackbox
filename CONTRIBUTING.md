# Contributing

Thanks for helping. Turkish and English are both welcome in issues and pull requests.
*Katkılarını Türkçe de yazabilirsin.*

## Before you start

- **Bug?** Open an issue with the bug form. The system report in the app menu contains no user name, host name or
  serial number, so it is safe to paste; read it once before posting.
- **New feature?** Open an issue first, so nobody writes code that will not be merged.
- **Security problem?** Do not open an issue. See [SECURITY.md](SECURITY.md).

## Rules that code must follow

Decisions and their reasons are in [docs/architecture.md](docs/architecture.md), security rules in
[docs/security.md](docs/security.md) (both Turkish). The short version:

- The app and the agent never ask for root and never connect to the internet.
- Command lines, window titles and file paths are never recorded.
- A missing sensor or driver hides a value. It must not crash the program or show a guess.
- Thresholds and intervals live in `config/`, with a comment, not in the code.
- User-visible text goes to the language table, in both Turkish and English.
- `unsafe` only where there is no safe alternative, with a `SAFETY` comment.

## Build and test

Build steps are in the [README](README.md#build-from-source). Before opening a pull request:

```sh
cargo build --workspace --all-features --all-targets --locked
cargo test --workspace --all-features --locked
```

Add a test that fails without your change. In the pull request, say what you tested on real hardware and what you did not.

## License

Contributions are accepted under [GPL-3.0-or-later](LICENSE).
