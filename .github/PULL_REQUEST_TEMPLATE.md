## What and why

<!-- What does this change, and what problem does it solve? Link issues with "Fixes #123". -->

## Type of change

- [ ] Bug fix
- [ ] New feature or option (updated `docs/CONFIG.md` and the CLI/UI together)
- [ ] Docs only
- [ ] Refactor / tests / CI

## Checklist

- [ ] `cargo fmt --all` and `cargo clippy --workspace --all-targets -- -D warnings` are clean
- [ ] `cargo test --workspace` passes (fontTools cross-validation too, if `MYFONTY_PYTHON` is set)
- [ ] Types live in `myfonty-model`; front ends contain no font logic (see `docs/ARCHITECTURE.md`)
- [ ] New diagnostics have a stable `MFxxx` code and are documented
- [ ] `docs/CHANGELOG.md` updated under "Unreleased"
- [ ] No new dependency, or its license is allowed by `deny.toml`
- [ ] SVG fixtures added to `tests/fixtures` are original or CC0/MIT and tiny
