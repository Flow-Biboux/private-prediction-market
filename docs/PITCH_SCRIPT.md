# 3-minute pitch script (Biboux records; read as is, ~430 words)

[0:00] Prediction markets have one weak point: who decides the outcome. Many use an admin or a small committee. If that key is wrong or bought, the market is wrong.

[0:20] Pyth Settle removes that step. A market is a question: will the Pyth price of a feed be above a strike at a close slot. After close, anyone can call settle. The program reads the Pyth price account itself and decides.

[0:45] What does the program check? That the account is owned by a Pyth receiver program. That the update is fully verified. That the feed id matches the market. That the confidence is under one percent of the price. And that the price was posted after the close and inside a settlement window. If any check fails, settle fails.

[1:15] If nobody settles in the window, or nobody bet on the winning side, everyone gets their stake back. Winners split the pool pro rata. Losers get nothing.

[1:25] And there is a private mode. A bet is only a hash of the side plus a random salt, with one fixed stake, so before close nobody can see which side you took or copy it. After close you reveal. Skip the reveal and you forfeit your stake. Settle never needs the reveals, so hidden bets cannot block it.

[1:35] It is written in Pinocchio, thirty-four kilobytes, no dependencies besides the system program. Thirty LiteSVM tests cover the happy path and each rejection, sixteen of them for the private mode, and one test settles with a real Pyth SOL/USD account taken from devnet.

[2:00] Demo. [Show e2e/RESULT.json or the terminal run.] Devnet program BBdMh... I create a market with strike 64 dollars for SOL/USD, two bets of 0.01 SOL, one YES, one NO. After the close, I settle with the live Pyth Core Compatible push feed. The market reads 69.56, outcome YES, and the YES bettor claims 0.02 SOL while the NO bettor gets zero.

[2:20] Private demo, devnet program 4Zqoq... Two commits are on chain: the side byte reads zero until reveal. After close both reveal, settle reads the live Pyth SOL/USD at 70.16, YES wins, the YES bettor claims 0.02 SOL, the NO bettor zero. Signatures are in e2e/RESULT_PRIVATE.json.

[2:30] Limits, honestly. This is a demo, not audited. Native SOL only. No wallet-connected app yet, only a browser commitment helper and a run viewer. Privacy ends at reveal, wallets are still public, and the private mode is a commit-reveal scheme, not a shielded-note one. And the price used is the latest update inside the window, so a production version should lock to the first update after close, or use a TWAP.

[2:50] Same builder earlier shipped pescrow, a private escrow, and a write-up on how Solana programs measure time. Thanks.
