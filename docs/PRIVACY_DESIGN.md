# Privacy layer design (commit-reveal)
Status 2026-11-23: step 1 IMPLEMENTED in `market/program/src/lib.rs` and tested (`market/tests-svm/tests/private.rs`, 16 tests). Step 2 (shielded notes) is NOT built.

## Goal (DECISIONS 2026-11-23)
Side and amount of a bet hidden until settlement. Permissionless Pyth settle stays unchanged.

## Step 1 (always shippable): commit-reveal, fixed stake
- commit(market, commitment[32]): bettor pays ONE fixed stake (STAKE lamports, set at create_market).
  commitment = sha256(side u8 || salt[32] || market || bettor). Stored in a Commit account (len ~80).
  Fixed stake = amount is not leaked by the transfer (a bigger position = several commits).
  Side is hidden: only the hash is on chain before close.
- Betting stops at close_slot. reveal(side, salt) is allowed in [close_slot, reveal_deadline]; program recomputes the hash,
  adds STAKE to yes_total/no_total, marks revealed. Wrong preimage fails.
- settle() unchanged (reads Pyth, permissionless). It does not need reveals, so it cannot be blocked by hidden bets.
- claim() requires settled AND clock.slot > reveal_deadline (totals final). Winners revealed on the winning side split the whole
  pool (incl. forfeited unrevealed stakes) pro rata. Unrevealed commits are forfeited. Refund path (oracle stale) refunds
  STAKE for every commit, revealed or not.
- Why a bettor cannot cheat by seeing the price first: the side is fixed by the hash before close, they can only reveal or stay silent.
- Known limits to state honestly: privacy ends at reveal (not at settlement of funds); wallet address and the fact of betting are public;
  fixed stake only; hash is only as hidden as the salt is random; same-slot ordering not hidden.

## Threat model (what is and is not hidden)
Hidden before close: side (hash only), amount (fixed stake, so every bet looks identical). Observers, other bettors and bots cannot copy-trade a side.
Public always: wallet address of each bettor, that they bet, number of commits (so total pool size), market params.
Revealed at reveal: side of each revealed bet (so per-bettor side is public after reveal; hidden only DURING betting). Honest claim: "hidden until reveal/settlement", not "private forever".
Attacks: (a) salt brute force: salt is 32 random bytes, so side hash is not guessable; (b) switch side after seeing price: impossible, hash binds side; (c) grief by not revealing: unrevealed stake is forfeited, no gain to the griefer; (d) block settle via hidden bets: settle never reads reveals; (e) last-slot sniping on oracle: unchanged from public version, see settlement window limit.
Not covered: wallet-level privacy (needs the shielded step 2), validators/RPC seeing the tx before the hash lands (the hash reveals nothing).

## Instruction layout (implemented)
- `4 create_private_market(feed, strike, expo, close_slot, settle_window, stake, reveal_window)`: same market account, `m[2]=1`.
- `5 commit(commitment[32])`: pays `stake`, stores only the hash. Fails at or after `close_slot`.
- `6 reveal(side, salt[32])`: signer must be the committing wallet; allowed in `[close_slot, close_slot + reveal_window]`.
- `2 settle` (unchanged, permissionless) and `3 claim` (private branch: only after `close_slot + reveal_window`).
- Public `bet` is rejected on a private market and `commit` on a public one (`WrongMode`), so the public market keeps working unchanged.

## Step 2 (only if shielded path is ready by 11-30): shielded notes (pescrow / Helius Privacy SPP approach)
Bet = shielded note deposit, so bettor wallet linkage is also hidden. Needs prover access; heavy. Not promised before it is tested.

## LiteSVM tests (all exist and pass; `tests/private.rs`)
1. happy path: 2 commits, reveal, settle, claim, pool conserved
2. reading a hidden bet: market/commit accounts hold no side before reveal (assert bytes do not contain side or salt)
3. early reveal rejected (slot < close)
4. wrong salt / wrong side reveal rejected
5. double reveal and double claim rejected
6. unrevealed stake forfeited to winners
7. claim before reveal_deadline rejected
8. wrong feed, stale price, low confidence still rejected (existing)
9. oracle never settles: refund of all commits (also: nobody revealed the winning side => refund all; commit rejected on a public market)
10. commit rejected at close slot, no stake moved (t12)
11. cannot overwrite another bettor's commit account (t13)
12. reveal side must be 1 or 2 even with a matching hash (t14)
13. commit account must be program-owned (t15)
14. copying someone's commitment hash gains nothing: reveal is bound to the committing wallet (t16)
