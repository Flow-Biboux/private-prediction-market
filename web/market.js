// Public-mode client. Instruction layouts match market/program/src/lib.rs and e2e/e2e.mjs.
export function makeClient(web3, conn, { pollMs = 1500 } = {}) {
  const { PublicKey, Keypair, SystemProgram, Transaction, TransactionInstruction } = web3;
  const PROGRAM = new PublicKey("BBdMhhhLDFujmy7h3rR8Qn9e16AGibzevMAzVPf46e4A");
  const FEED = Uint8Array.from("ef0d8b6fda2ceba41da15d4095d1da392a0d2f8ed0c6c7bc0f4cfac8c280b56d".match(/../g), h => parseInt(h, 16)); // SOL/USD
  const FEED_ACCT = PublicKey.findProgramAddressSync([Uint8Array.of(0, 0), FEED], new PublicKey("pyt2F414BA6dPttK6RddPZUdHfapoBN24GL5wbrPCou"))[0];
  const bytes = (...parts) => { const out = []; for (const p of parts) out.push(...p); return Uint8Array.from(out); };
  const le = (n, len) => { let v = BigInt.asUintN(len * 8, BigInt(n)); return Array.from({ length: len }, () => { const b = Number(v & 255n); v >>= 8n; return b; }); };
  const view = d => new DataView(d.buffer, d.byteOffset, d.byteLength);
  const w = (pubkey, isSigner = false) => ({ pubkey, isSigner, isWritable: true });
  const ix = (keys, data) => new TransactionInstruction({ programId: PROGRAM, keys, data });

  async function send(wallet, ixs, extra = []) {
    const tx = new Transaction().add(...ixs);
    const { blockhash, lastValidBlockHeight } = await conn.getLatestBlockhash("confirmed");
    tx.recentBlockhash = blockhash;
    tx.feePayer = wallet.publicKey;
    if (extra.length) tx.partialSign(...extra);
    const signed = await wallet.signTransaction(tx);
    const raw = signed.serialize();
    const signature = await conn.sendRawTransaction(raw);
    return confirm(signature, raw, lastValidBlockHeight);
  }
  // Poll over HTTP: no websocket. Rebroadcast while pending. Give up only after the blockhash has
  // expired AND a last status lookup still finds nothing.
  async function confirm(signature, raw, lastValidBlockHeight) {
    const status = async () => (await conn.getSignatureStatuses([signature], { searchTransactionHistory: true })).value[0];
    const done = s => s && (s.err || s.confirmationStatus === "confirmed" || s.confirmationStatus === "finalized");
    const end = Date.now() + 120000;
    for (let i = 0; Date.now() < end; i++) {
      let s = null, expired = false;
      try {
        s = await status();
        if (!done(s)) {
          expired = (await conn.getBlockHeight("confirmed")) > lastValidBlockHeight;
          if (expired) s = await status();
          else if (i % 3 === 2) await conn.sendRawTransaction(raw, { skipPreflight: true });
        }
      } catch {} // RPC hiccup or rate limit: try again
      if (done(s)) {
        if (s.err) throw Error("transaction failed: " + JSON.stringify(s.err) + " " + signature);
        return signature;
      }
      if (expired && !s) throw Error("transaction expired without landing, safe to retry: " + signature);
      await new Promise(r => setTimeout(r, pollMs));
    }
    throw Error("no answer from the RPC. Check the explorer before retrying: " + signature);
  }
  async function newAccount(wallet, space) {
    const kp = Keypair.generate();
    const lamports = await conn.getMinimumBalanceForRentExemption(space);
    return { kp, create: SystemProgram.createAccount({ fromPubkey: wallet.publicKey, newAccountPubkey: kp.publicKey, lamports, space, programId: PROGRAM }) };
  }
  async function readFeed() {
    const a = await conn.getAccountInfo(FEED_ACCT);
    if (!a) throw Error("Pyth feed account not found: are you on devnet?");
    const v = view(a.data);
    return { price: Number(v.getBigInt64(73, true)) / 1e8, posted: Number(v.getBigUint64(125, true)) };
  }
  async function readMarket(address) {
    const a = await conn.getAccountInfo(new PublicKey(address));
    if (!a) throw Error("market not found");
    const d = a.data, v = view(d), u = o => Number(v.getBigUint64(o, true));
    return { status: d[0], outcome: d[1], close: u(8), window: u(16), strike: Number(v.getBigInt64(24, true)) / 1e8,
      yes: u(40) / 1e9, no: u(48) / 1e9, settledPrice: Number(v.getBigInt64(88, true)) / 1e8 };
  }
  async function createMarket(wallet, strikeUsd, closeInSlots = 300, windowSlots = 9000) {
    const m = await newAccount(wallet, 128);
    const close = (await conn.getSlot("confirmed")) + closeInSlots;
    const data = bytes([0], FEED, le(Math.round(strikeUsd * 1e8), 8), le(-8, 4), le(close, 8), le(windowSlots, 8));
    const sig = await send(wallet, [m.create, ix([w(m.kp.publicKey)], data)], [m.kp]);
    return { sig, market: m.kp.publicKey.toBase58() };
  }
  async function bet(wallet, market, side, sol) {
    const p = await newAccount(wallet, 80);
    const keys = [w(new PublicKey(market)), w(p.kp.publicKey), w(wallet.publicKey, true), { pubkey: SystemProgram.programId, isSigner: false, isWritable: false }];
    const sig = await send(wallet, [p.create, ix(keys, bytes([1, side], le(Math.round(sol * 1e9), 8)))], [p.kp]);
    return { sig, position: p.kp.publicKey.toBase58() };
  }
  const settle = (wallet, market) => send(wallet, [ix([w(new PublicKey(market)), { pubkey: FEED_ACCT, isSigner: false, isWritable: false }], bytes([2]))]);
  const claim = (wallet, market, position) => send(wallet, [ix([w(new PublicKey(market)), w(new PublicKey(position)), w(wallet.publicKey, true)], bytes([3]))]);
  // Bets are recovered from the chain, so a lost confirmation or a cleared browser does not lose them.
  async function findPositions(market, owner) {
    const found = await conn.getProgramAccounts(PROGRAM, { commitment: "confirmed", filters: [{ dataSize: 80 }, { memcmp: { offset: 16, bytes: market } }, { memcmp: { offset: 48, bytes: owner.toBase58() } }] });
    return found.map(({ pubkey, account }) => ({ address: pubkey.toBase58(), side: account.data[0], claimed: account.data[1] === 1 }));
  }
  return { findPositions, readFeed, readMarket, createMarket, bet, settle, claim, FEED_ACCT };
}
