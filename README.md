# Private Prediction Market (Solana)

Prediction market on Solana devnet, settled permissionlessly from a Pyth price account. Private mode (commit-reveal): a bet's side is a hash on chain and every bet has the same fixed stake, so side and amount are hidden until the reveal phase after close. Design, threat model and limits in `docs/PRIVACY_DESIGN.md`. Shielded-note privacy (hiding the wallet too) is NOT built.

- `market/`: Pinocchio program + LiteSVM tests
- `e2e/`: devnet end-to-end script
- `web/`: static viewer of the recorded devnet run

Built for the Solana Foundation Perps & Prediction Markets hackathon.
