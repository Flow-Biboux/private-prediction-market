// Public and private (commit-reveal) client. Instruction layouts match market/program/src/lib.rs and e2e/e2e.mjs.
export function makeClient(web3, conn, { pollMs = 1500 } = {}) {
  const { PublicKey, Keypair, SystemProgram, Transaction, TransactionInstruction } = web3;
  const PROGRAM = new PublicKey("BBdMhhhLDFujmy7h3rR8Qn9e16AGibzevMAzVPf46e4A");
  const FEED = Uint8Array.from("ef0d8b6fda2ceba41da15d4095d1da392a0d2f8ed0c6c7bc0f4cfac8c280b56d".match(/../g), h => parseInt(h, 16)); // SOL/USD
  const FEED_ACCT = PublicKey.findProgramAddressSync([Uint8Array.of(0, 0), FEED], new PublicKey("pyt2F414BA6dPttK6RddPZUdHfapoBN24GL5wbrPCou"))[0];
  const PRIVATE_PROGRAM = new PublicKey("V8WbMn5goJGZvw8yQ9jqx9QteJ4uTMMwKF2h85qt3sV");
  // The first private deployment still holds bets. Only these programs are ever signed for.
  const OLD_PRIVATE_PROGRAM = new PublicKey("4Zqoqp2FqcxJ4GT7TTpv7RoMspzZvrAdD4YjVpPm3Hyc");
  const privateOf = new Map(); // market address -> private program that owns it
  const hex = u => Array.from(u, b => b.toString(16).padStart(2, "0")).join("");
  const unhex = s => Uint8Array.from(s.match(/../g), h => parseInt(h, 16));
  const bytes = (...parts) => { const out = []; for (const p of parts) out.push(...p); return Uint8Array.from(out); };
  const le = (n, len) => { let v = BigInt.asUintN(len * 8, BigInt(n)); return Array.from({ length: len }, () => { const b = Number(v & 255n); v >>= 8n; return b; }); };
  const view = d => new DataView(d.buffer, d.byteOffset, d.byteLength);
  const w = (pubkey, isSigner = false) => ({ pubkey, isSigner, isWritable: true });
  const ix = (keys, data, programId = PROGRAM) => new TransactionInstruction({ programId, keys, data });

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
  async function newAccount(wallet, space, programId = PROGRAM) {
    const kp = Keypair.generate();
    const lamports = await conn.getMinimumBalanceForRentExemption(space);
    return { kp, create: SystemProgram.createAccount({ fromPubkey: wallet.publicKey, newAccountPubkey: kp.publicKey, lamports, space, programId }) };
  }
  async function readFeed() {
    const a = await conn.getAccountInfo(FEED_ACCT);
    if (!a) throw Error("Pyth feed account not found: are you on devnet?");
    return parseFeed(a.data);
  }
  function parseFeed(data) {
    const v = view(data);
    return { price: Number(v.getBigInt64(73, true)) / 1e8, posted: Number(v.getBigUint64(125, true)) };
  }
  async function readMarket(address) {
    const a = await conn.getAccountInfo(new PublicKey(address));
    if (!a) throw Error("market not found");
    const d = a.data, v = view(d), u = o => Number(v.getBigUint64(o, true));
    const owner = a.owner?.toBase58(), old = owner === OLD_PRIVATE_PROGRAM.toBase58();
    if (owner && ![PROGRAM, PRIVATE_PROGRAM, OLD_PRIVATE_PROGRAM].some(p => p.toBase58() === owner)) throw Error("this market belongs to an unknown program");
    if (d[2] === 1) privateOf.set(String(address), old ? OLD_PRIVATE_PROGRAM : PRIVATE_PROGRAM);
    const revealed = d[2] === 1 && u(104) ? Math.round((u(40) + u(48)) / u(104)) : 0;
    return { revealed, allRevealed: !old && d[2] === 1 && u(120) > 0 && revealed === u(120), status: d[0], outcome: d[1], close: u(8), window: u(16), strike: Number(v.getBigInt64(24, true)) / 1e8,
      isPrivate: d[2] === 1, stake: u(104) / 1e9, revealWindow: u(112), commits: u(120), yes: u(40) / 1e9, no: u(48) / 1e9, settledPrice: Number(v.getBigInt64(88, true)) / 1e8 };
  }
  async function createMarket(wallet, strikeUsd, closeInSlots = 600, windowSlots = 9000) {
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
  const settle = (wallet, market, isPrivate = false) => send(wallet, [ix([w(new PublicKey(market)), { pubkey: FEED_ACCT, isSigner: false, isWritable: false }], bytes([2]), pid(isPrivate, market))]);
  // Post a signed Pyth update and settle on it. `receiver` is a PythSolanaReceiver (pro-compatible ids).
  // Full verification takes more than one transaction: sign them all at once, send in order.
  async function settleWithPrice(wallet, market, isPrivate, updates, receiver) {
    const builder = receiver.newTransactionBuilder({ closeUpdateAccounts: true });
    await builder.addPostPriceUpdates(updates);
    await builder.addPriceConsumerInstructions(async priceAccountFor => [{ signers: [], instruction:
      ix([w(new PublicKey(market)), { pubkey: priceAccountFor("0x" + hex(FEED)), isSigner: false, isWritable: false }], bytes([2]), pid(isPrivate, market)) }]);
    const built = await builder.buildVersionedTransactions({ computeUnitPriceMicroLamports: 50000 });
    const { blockhash, lastValidBlockHeight } = await conn.getLatestBlockhash("confirmed");
    for (const { tx, signers } of built) {
      tx.message.recentBlockhash = blockhash;
      if (signers.length) tx.sign(signers);
    }
    const signed = await wallet.signAllTransactions(built.map(b => b.tx));
    let signature;
    for (const tx of signed) {
      const raw = tx.serialize();
      signature = await confirm(await conn.sendRawTransaction(raw), raw, lastValidBlockHeight);
    }
    return signature;
  }
  const claimIx = (wallet, market, position, isPrivate) => ix([w(new PublicKey(market)), w(new PublicKey(position)), w(wallet.publicKey, true)], bytes([3]), pid(isPrivate, market));
  const claim = (wallet, market, position, isPrivate = false) => send(wallet, [claimIx(wallet, market, position, isPrivate)]);
  // One approval for all your claims. Ten per transaction keeps it under the size limit.
  async function claimAll(wallet, market, positions, isPrivate = false) {
    let sig;
    for (let i = 0; i < positions.length; i += 10) sig = await send(wallet, positions.slice(i, i + 10).map(p => claimIx(wallet, market, p, isPrivate)));
    return sig;
  }
  const privateProgram = market => privateOf.get(String(market)) || PRIVATE_PROGRAM;
  const pid = (isPrivate, market) => isPrivate ? privateProgram(market) : PROGRAM;
  // Every market where this wallet still has an unclaimed private bet, on either deployment.
  async function myMarkets(owner) {
    const list = [];
    for (const program of [PRIVATE_PROGRAM, OLD_PRIVATE_PROGRAM]) {
      const found = await conn.getProgramAccounts(program, { commitment: "confirmed", filters: [{ dataSize: 112 }, { memcmp: { offset: 48, bytes: owner.toBase58() } }] });
      const open = found.map(f => f.account.data).filter(d => d[1] !== 1).map(d => ({ d, market: new PublicKey(d.slice(16, 48)).toBase58() }));
      const keys = [...new Set(open.map(o => o.market))], markets = new Map();
      for (let i = 0; i < keys.length; i += 100)
        (await conn.getMultipleAccountsInfo(keys.slice(i, i + 100).map(k => new PublicKey(k)))).forEach((a, j) => markets.set(keys[i + j], a?.data));
      const count = new Map();
      for (const { d, market } of open) {
        const m = markets.get(market);
        // Lost: settled, someone revealed the winning side, and this bet is not one of them.
        if (m && m[0] === 2 && (m[1] === 1 || m[1] === 2) && view(m).getBigUint64(m[1] === 1 ? 40 : 48, true) > 0n && (d[2] !== 1 || d[0] !== m[1])) continue;
        count.set(market, (count.get(market) || 0) + 1);
      }
      for (const [market, bets] of count) list.push({ market, bets, old: program === OLD_PRIVATE_PROGRAM });
    }
    return list;
  }
  const system = { pubkey: SystemProgram.programId, isSigner: false, isWritable: false };
  async function createPrivateMarket(wallet, strikeUsd, closeInSlots = 600, windowSlots = 9000, stakeSol = 0.01, revealSlots = 2400) {
    const m = await newAccount(wallet, 128, PRIVATE_PROGRAM);
    const close = (await conn.getSlot("confirmed")) + closeInSlots;
    const data = bytes([4], FEED, le(Math.round(strikeUsd * 1e8), 8), le(-8, 4), le(close, 8), le(windowSlots, 8), le(Math.round(stakeSol * 1e9), 8), le(revealSlots, 8));
    const sig = await send(wallet, [m.create, ix([w(m.kp.publicKey)], data, PRIVATE_PROGRAM)], [m.kp]);
    return { sig, market: m.kp.publicKey.toBase58() };
  }
  // onSecret runs BEFORE sending: a bet whose salt is lost can never be revealed.
  async function commit(wallet, market, side, onSecret) {
    const cm = await newAccount(wallet, 112, privateProgram(market));
    const salt = crypto.getRandomValues(new Uint8Array(32));
    const marketKey = new PublicKey(market);
    const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes([side], salt, marketKey.toBytes(), wallet.publicKey.toBytes())));
    onSecret(hex(hash), { side, salt: hex(salt) });
    const keys = [w(marketKey), w(cm.kp.publicKey), w(wallet.publicKey, true), system];
    return send(wallet, [cm.create, ix(keys, bytes([5], hash), privateProgram(market))], [cm.kp]);
  }
  const revealIx = (wallet, market, position, side, salt) => ix([w(new PublicKey(market)), w(new PublicKey(position)), { pubkey: wallet.publicKey, isSigner: true, isWritable: false }], bytes([6, side], unhex(salt)), privateProgram(market));
  const reveal = (wallet, market, position, side, salt) => send(wallet, [revealIx(wallet, market, position, side, salt)]);
  // One approval for all your reveals. Eight per transaction keeps it under the size limit.
  async function revealAll(wallet, market, bets) {
    let sig;
    for (let i = 0; i < bets.length; i += 8) sig = await send(wallet, bets.slice(i, i + 8).map(b => revealIx(wallet, market, b.position, b.side, b.salt)));
    return sig;
  }
  async function findCommits(market, owner) {
    const found = await conn.getProgramAccounts(privateProgram(market), { commitment: "confirmed", filters: [{ dataSize: 112 }, { memcmp: { offset: 16, bytes: market } }, { memcmp: { offset: 48, bytes: owner.toBase58() } }] });
    return found.map(({ pubkey, account: { data: d } }) => ({ address: pubkey.toBase58(), side: d[0], claimed: d[1] === 1, revealed: d[2] === 1, commitment: hex(d.slice(80, 112)) }));
  }
  // Bets are recovered from the chain, so a lost confirmation or a cleared browser does not lose them.
  async function findPositions(market, owner) {
    const found = await conn.getProgramAccounts(PROGRAM, { commitment: "confirmed", filters: [{ dataSize: 80 }, { memcmp: { offset: 16, bytes: market } }, { memcmp: { offset: 48, bytes: owner.toBase58() } }] });
    return found.map(({ pubkey, account }) => ({ address: pubkey.toBase58(), side: account.data[0], claimed: account.data[1] === 1 }));
  }
  return { revealAll, claimAll, myMarkets, settleWithPrice, createPrivateMarket, commit, reveal, findCommits, findPositions, readFeed, parseFeed, readMarket, createMarket, bet, settle, claim, FEED_ACCT };
}
