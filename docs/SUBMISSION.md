# Submission text (EN). Facts only, verified 2026-11-22. Biboux pastes; AI does not submit.

Name: Pyth Settle (working name)

Short: A binary prediction market on Solana whose outcome is decided by the program reading a Pyth price account, not by an admin or an oracle signer.

Text:
"Pyth Settle is a prediction market where anyone can call settle() and the program itself reads a Pyth price account to decide YES or NO. There is no admin key and no resolver. It is written in Pinocchio (no_std, 22 KB) and tested with 14 LiteSVM tests: pro rata payout and pool conservation, wrong feed, price posted before close or after the settlement window, low confidence (>1% of price), fake oracle owner, partially verified update, wrong exponent, double claim, claim by a non-owner, bet after close, and refunds when nobody settles or the winning side is empty. One test settles a market with a real Pyth SOL/USD account dumped from devnet.
Deployed on devnet at BBdMhhhLDFujmy7h3rR8Qn9e16AGibzevMAzVPf46e4A. A full devnet run (create, two bets, wait for close, settle with the live Pyth Core Compatible push feed account, both claims) is recorded with signatures in e2e/RESULT.json.
Known limits: demo quality, not audited, native SOL only, no frontend, and the settlement price is the latest push-feed update inside a settlement window (a production version should bind to the first update after close). Earlier work by the same builder: pescrow (private two-sided escrow, Pinocchio + Groth16), solana-clock-slot (how programs measure time)."

Links to give: repo URL (public repo needed: BIB-103), program id above, devnet market BihfWfU1asYEcbxH1Y6y8ouZFPB7AYZMBiWpc6CHx1ma (run of 2026-11-22: YES won at 69.56 USD vs strike 64, settle sig 3xJ2qvpBsgPYNhMQEioUuz4LmeTZwVTDJXMGyKGYMmhUgjSe97HJCS3YFVPsY5cxLSrqLGmwiGm81ppVTjwdE8eh).
