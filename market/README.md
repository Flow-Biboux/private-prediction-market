# pyth_market: permissionless Pyth-settled binary market (Pinocchio, devnet)

Question each market asks: "Will the Pyth price of FEED be >= STRIKE at close_slot?"
Outcome is decided by the program reading a Pyth price account. No admin key, no oracle signer.

## What exists (verified)
- Program: `program/src/lib.rs` (Pinocchio 0.12, no_std, ~34 KB). Devnet: `BBdMhhhLDFujmy7h3rR8Qn9e16AGibzevMAzVPf46e4A`.
- Instructions: `create_market`, `bet(side, amount)`, `settle()` (permissionless), `claim()`.
- Escrow: native SOL held in the market account. Pro rata payout: `stake * pool / winning_side_total`.
- Settlement checks: price account owned by a Pyth receiver (Core `rec5EK...` or Core Compatible `rec2HH...`), verification level Full,
  feed id equals the market's, exponent equal, confidence <= 1% of price, price posted inside `[close_slot, close_slot + settle_window]`.
- Refunds: if nobody settles by `close_slot + settle_window`, or the winning side has zero stake, everyone gets their stake back.
- Private mode (instructions 4-6, see `../docs/PRIVACY_DESIGN.md`): `create_private_market`, `commit`, `reveal`; `tests-svm/tests/private.rs` has 17 more LiteSVM tests (hidden side, early/wrong reveal, double reveal/claim, forfeited stakes, claim before reveal deadline, early claim once every bet is revealed, settle checks, refunds). Deployed on devnet: `V8WbMn5goJGZvw8yQ9jqx9QteJ4uTMMwKF2h85qt3sV` (with early claim). The run in `e2e/RESULT_PRIVATE.json` used the earlier deployment `4Zqoqp2FqcxJ4GT7TTpv7RoMspzZvrAdD4YjVpPm3Hyc`.
- Tests: `tests-svm/tests/market.rs` (14 LiteSVM tests): pro rata payout and pool conservation, NO wins, wrong feed, price posted before close / after window,
  low confidence, fake oracle owner, partial verification, wrong exponent, settle too early / twice, bet after close / after settle,
  double claim, claim by non-owner, claim before settle, refund on missing settlement, refund on empty winning side, non-program-owned
  position, Core Compatible receiver accepted, and a **real devnet Pyth SOL/USD account** (`fixtures/sol_usd_devnet.json`) settling a market.
- Devnet e2e: `e2e/e2e.mjs` (see `e2e/RESULT.json` for the signatures of the last run).

## Run
```
cargo build-sbf --manifest-path program/Cargo.toml
cd tests-svm && cargo test   # 31 tests (14 public + 17 private)
cd ../e2e && npm i && HELIUS_API_KEY=... DEVNET_TEST_SECRET=... node e2e.mjs   # devnet only
```

## Known limits (honest)
- Private mode hides the side only until reveal (after close); wallet addresses and the fact of betting are public; fixed stake per commit; an unrevealed bet forfeits its stake.
- Demo quality, NOT audited. Native SOL only (no SPL tokens). One position account per bet; accounts are created by the client.
- `settle` trusts the price account the caller passes, constrained by owner + feed id + posted slot window. A push feed account is
  overwritten by newer updates, so "posted slot inside the window" means "the latest update when someone settles". Anyone can settle,
  so the first valid price after close within the window wins; a bettor who can choose among several valid updates in the window has a small timing option.
  A production version should bind to the first update after close or use a TWAP.
- The devnet sponsored feed used by the e2e updates every few minutes; the Core feed account on devnet was stale (45 min) on 2026-11-22, the Core Compatible one was live.
- Hermes (the Pyth HTTP price API) requires an API key since 2026-08-26; this project does not need it because settlement reads the push feed account.
- Frontend: only a static viewer of the recorded runs and an offline commitment helper (web/); no wallet-connected bet UI.
- Dust (rounding) stays in the market account.
