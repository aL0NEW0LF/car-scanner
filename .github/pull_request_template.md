## What and why

<!-- What does this change, and why? Link the issue: "Fixes #123". -->

## How it was tested

<!-- Unit tests, the simulator (which demo scenario), or a real car and adapter (which ones, on which system). -->

## Checklist

- [ ] Commit messages follow Conventional Commits (`type(scope): summary`)
- [ ] Tests added or updated for behaviour changes
- [ ] Anything that changes the car's state stays behind the write guard and asks the user in the app
- [ ] No VIN or other personal data in code, tests, screenshots or logs

Android app and Kotlin library:

- [ ] `./gradlew check` passes locally
- [ ] `libs/obd-kotlin/` still doesn't depend on `apps/`; no `java.*` or Android APIs in `obd-core` common code
- [ ] Public library API changed: `.api` files updated with `./gradlew updateKotlinAbi`, KDoc and `libs/obd-kotlin/README.md` updated

Desktop app and Rust library:

- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass locally
- [ ] `Cargo.lock` only changed by the dependency updates this PR needs (not regenerated)
- [ ] `libs/obdii-rust/` still doesn't depend on `apps/` or GPUI, and builds on its MSRV (Rust 1.85)
- [ ] Public library API changed: rustdoc and `libs/obdii-rust/README.md` updated; breaking changes agreed in an issue
