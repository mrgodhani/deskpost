# Databases of earlier releases

There is no way back after an update has changed someone's database. So each stable release leaves one here, with made-up mail, and `tests/released.rs` opens a copy of every one with the present code. `<version>.db` is the database and `<version>.json` what has to be found in it.

`pnpm release:prepare` records the last release with the code at its tag, when its database is missing. By hand it is:

```sh
git switch --detach v1.2.0
cargo test --manifest-path crates/core/Cargo.toml --test released record -- --exact --ignored
```

Both files are new, so they stay when you switch to a branch from `main`. Commit them there. The tests stop at the next version if they are missing.

Never record a version again or edit its files: people already have databases like it. If the test fails, correct the code or the migration.
