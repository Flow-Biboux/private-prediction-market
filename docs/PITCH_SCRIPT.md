# 3-minute video: what to show and what to say

Record on https://pyth-settle-demo.vercel.app/try.html with Solflare on devnet (at least 0.1 devnet SOL). Cut the waiting in the edit.

## Before recording
- Close other tabs of the page, hide bookmarks and unrelated wallets or balances, never open Vercel, Helius or a terminal showing a URL with a key.
- If an old market is shown, click Start over. Select Private mode. Connect the wallet.

## Shots

| Time | On screen | Say |
|---|---|---|
| 0:00 | Home page, title | Prediction markets have one weak point: who decides the outcome. Often it is an admin or a committee. If that key is wrong or bought, the market is wrong. |
| 0:20 | Click "Try it yourself" | Pyth Settle removes that step. Anyone can settle. The program reads a Pyth price itself and decides YES or NO. No admin, no resolver. |
| 0:35 | Private mode selected, wallet connected | This is live on Solana devnet. I use private mode: your side stays hidden until betting closes. |
| 0:50 | Leave the prefilled strike, Create market, approve | I create a market: will SOL be at or above this price when betting closes? |
| 1:00 | Bet YES, approve. Bet NO, approve | I bet on both sides so you see a winner and a loser. |
| 1:15 | Open one bet on the explorer, then show "2 hidden bet(s)" | On chain there is only a hash and a fixed stake. Nobody can see my side or copy it. |
| 1:30 | (cut the wait, about 2.5 minutes) Click Reveal, one approval | Betting is closed. Now I reveal. A bet that is not revealed loses its stake when the other side reveals winners. |
| 1:50 | Click Settle, approve | Settle posts a signed Pyth price to Solana and the program reads it in the same flow. It checks the owner, full verification, the feed id, the confidence, and that the price was posted after close. |
| 2:10 | Show "Settled at $...: YES wins" | The price decided. Nobody else did. |
| 2:20 | Click Claim, approve, show the balance | All bets are revealed, so claims open immediately. The winner takes the pool in one transaction. If nobody settles in time, everyone is refunded. |
| 2:35 | GitHub repo | Written in Pinocchio, 30 kilobytes, with 31 LiteSVM tests. |
| 2:42 | Stay on the repo | Limits, honestly: not audited, native SOL only, wallets stay public. And a known issue: settle checks when a price was posted on chain, not when Pyth published it. Rejecting old prices is the next fix. Thanks. |

## If something goes wrong
- Settle greyed out right after close: wait a few seconds, then reload and reconnect.
- A transaction fails: click the same button again, and cut it in the edit.
