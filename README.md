# Private Prediction Market (Solana)

Prediction market on Solana devnet, settled permissionlessly from a Pyth price account. Private mode (commit-reveal): a bet's side is stored on chain only as a hash until betting closes. Every bet has the same fixed stake, so the amount is public but reveals nothing about the side. Design, threat model and limits in `docs/PRIVACY_DESIGN.md`. Shielded-note privacy (hiding the wallet too) is NOT built.

- `market/`: Pinocchio program + LiteSVM tests
- `e2e/`: devnet end-to-end script
- `web/`: recorded devnet run and a live devnet "try it" page
- `docs/ROADMAP.md`: proposed next milestones

Built for the Solana Foundation Perps & Prediction Markets hackathon.

## Build and test (verified 2026-11-24)

```
cargo build-sbf --manifest-path market/program/Cargo.toml   # -> market/target/deploy/pyth_market.so (30 KB)
cd market/tests-svm && cargo test                           # 14 public + 16 private LiteSVM tests, all pass
node e2e/commit_vector.mjs                                  # offline commitment test vector; web/commit.html computes the same hash
```

If `cargo build-sbf` and your platform-tools version disagree, this also works: `cd market/program && RUSTC=$HOME/.cache/solana/v1.53/platform-tools/rust/bin/rustc cargo build --release --target sbpf-solana-solana`, then copy `market/target/sbpf-solana-solana/release/pyth_market.so` to `market/target/deploy/`.
