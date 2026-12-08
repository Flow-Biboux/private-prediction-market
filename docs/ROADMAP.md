# Roadmap (proposed, not built, not funded)

Today: commit-reveal hides a bet's side until betting closes. Stake (fixed) and wallet are public.

## 1. Fair settlement price
Settle on the first Pyth update at or after close (or a TWAP), so the caller of `settle()` cannot pick a favorable moment.
Done when: a test shows a later update is rejected.

## 2. Confidential stakes with Solana Privacy Rings
Research, then a devnet prototype: stakes held as shielded notes, with the program moving them by CPI into the shielded pool, so amounts can vary and stay hidden.
Known limit: the Default Ring hides asset and amount, not sender and recipient. Hiding wallets depends on anonymous Custom Rings, which are not on mainnet yet.
Done when: a written design says what still leaks, and one devnet bet and payout run through a ring.

## 3. Safer user flow
No accidental forfeits: reveal reminders, encrypted backup of the secret, account closing to return rent, a client that does not depend on the public RPC.
Done when: a first-time user completes a private market without help.

## 4. Review and limited mainnet
USDC stakes, external security review, fixes, then a capped mainnet launch.
Done when: the review report and fixes are public.

We plan to look for grant support for these milestones.
