// Devnet end-to-end: a REAL Pyth sponsored push-feed account (Pyth Core Compatible, SOL/USD, shard 0) settles a market.
// No Hermes key needed. Devnet test wallet only.
// env: HELIUS_API_KEY, DEVNET_TEST_SECRET (never printed). Usage: node e2e.mjs
import { Connection, Keypair, PublicKey, SystemProgram, Transaction, TransactionInstruction, sendAndConfirmTransaction, LAMPORTS_PER_SOL } from "@solana/web3.js";
import bs58 from "bs58";
import fs from "node:fs";

const PROGRAM = new PublicKey("BBdMhhhLDFujmy7h3rR8Qn9e16AGibzevMAzVPf46e4A");
const FEED = "ef0d8b6fda2ceba41da15d4095d1da392a0d2f8ed0c6c7bc0f4cfac8c280b56d"; // SOL/USD
const conn = new Connection(`https://devnet.helius-rpc.com/?api-key=${process.env.HELIUS_API_KEY}`, "confirmed");
const payer = Keypair.fromSecretKey(bs58.decode(process.env.DEVNET_TEST_SECRET));
const log = { program: PROGRAM.toBase58(), steps: [] };
const step = (name, o) => { log.steps.push({ name, ...o }); console.log(name, JSON.stringify(o)); };
const u64 = (n) => { const b = Buffer.alloc(8); b.writeBigUInt64LE(BigInt(n)); return b; };
const i64 = (n) => { const b = Buffer.alloc(8); b.writeBigInt64LE(BigInt(n)); return b; };
const i32 = (n) => { const b = Buffer.alloc(4); b.writeInt32LE(n); return b; };

const [FEED_ACCT] = PublicKey.findProgramAddressSync([Buffer.from([0, 0]), Buffer.from(FEED, "hex")], new PublicKey("pyt2F414BA6dPttK6RddPZUdHfapoBN24GL5wbrPCou"));
const readFeed = async () => { const a = await conn.getAccountInfo(FEED_ACCT); const d = a.data; return { owner: a.owner.toBase58(), px: Number(d.readBigInt64LE(73)) / 1e8, conf: Number(d.readBigUInt64LE(81)) / 1e8, posted: Number(d.readBigUInt64LE(125)), lvl: d[40] }; };
const f0 = await readFeed();
const px0 = f0.px;
// strike 5 USD below the current price: YES is expected to win. Not a prediction, a deterministic test.
const strikeUsd = Math.floor(px0) - 5;
const strike = strikeUsd * 1e8;
const slot0 = await conn.getSlot();
const close = slot0 + 150; // ~1 min
const window = 2500; // ~17 min: the devnet feed posts every few minutes
step("plan", { feedAccount: FEED_ACCT.toBase58(), feedOwner: f0.owner, price: px0, strikeUsd, slot0, close, window });

async function acct(space) {
  const kp = Keypair.generate();
  const lamports = await conn.getMinimumBalanceForRentExemption(space);
  return { kp, ix: SystemProgram.createAccount({ fromPubkey: payer.publicKey, newAccountPubkey: kp.publicKey, lamports, space, programId: PROGRAM }) };
}
const send = async (ixs, signers, name) => {
  const sig = await sendAndConfirmTransaction(conn, new Transaction().add(...ixs), signers, { commitment: "confirmed" });
  step(name, { sig });
  return sig;
};

const m = await acct(128);
const createData = Buffer.concat([Buffer.from([0]), Buffer.from(FEED, "hex"), i64(strike), i32(-8), u64(close), u64(window)]);
await send([m.ix, new TransactionInstruction({ programId: PROGRAM, keys: [{ pubkey: m.kp.publicKey, isSigner: false, isWritable: true }], data: createData })], [payer, m.kp], "create_market");
step("market", { address: m.kp.publicKey.toBase58() });

const noBettor = Keypair.generate();
await send([SystemProgram.transfer({ fromPubkey: payer.publicKey, toPubkey: noBettor.publicKey, lamports: 0.03 * LAMPORTS_PER_SOL })], [payer], "fund_no_bettor");

async function bet(who, side, sol, label) {
  const pos = await acct(80);
  const keys = [
    { pubkey: m.kp.publicKey, isSigner: false, isWritable: true },
    { pubkey: pos.kp.publicKey, isSigner: false, isWritable: true },
    { pubkey: who.publicKey, isSigner: true, isWritable: true },
    { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
  ];
  const ix = new TransactionInstruction({ programId: PROGRAM, keys, data: Buffer.concat([Buffer.from([1, side]), u64(sol * LAMPORTS_PER_SOL)]) });
  const signers = who.publicKey.equals(payer.publicKey) ? [payer, pos.kp] : [payer, who, pos.kp];
  await send([pos.ix, ix], signers, label);
  return pos.kp.publicKey;
}
const posYes = await bet(payer, 1, 0.01, "bet_yes");
const posNo = await bet(noBettor, 2, 0.01, "bet_no");

// wait for close
while ((await conn.getSlot()) <= close) await new Promise((r) => setTimeout(r, 2000));
step("closed", { slot: await conn.getSlot() });

// wait for the live feed to be updated at/after close (feed posts every few minutes on devnet)
let f;
for (;;) { f = await readFeed(); if (f.posted >= close) break; await new Promise((r) => setTimeout(r, 4000)); }
step("feed_after_close", f);
const settleIx = new TransactionInstruction({
  programId: PROGRAM,
  keys: [{ pubkey: m.kp.publicKey, isSigner: false, isWritable: true }, { pubkey: FEED_ACCT, isSigner: false, isWritable: false }],
  data: Buffer.from([2]),
});
await send([settleIx], [payer], "settle");
const md = (await conn.getAccountInfo(m.kp.publicKey)).data;
step("market_state", { status: md[0], outcome: md[1], settledPrice: Number(md.readBigInt64LE(88)) / 1e8, settledSlot: Number(md.readBigUInt64LE(96)) });

async function claim(who, pos, label) {
  const before = await conn.getBalance(who.publicKey);
  const ix = new TransactionInstruction({
    programId: PROGRAM,
    keys: [
      { pubkey: m.kp.publicKey, isSigner: false, isWritable: true },
      { pubkey: pos, isSigner: false, isWritable: true },
      { pubkey: who.publicKey, isSigner: true, isWritable: true },
    ],
    data: Buffer.from([3]),
  });
  const signers = who.publicKey.equals(payer.publicKey) ? [payer] : [payer, who];
  try {
    const sig = await send([ix], signers, label);
    step(label + "_balance", { sig, deltaLamports: (await conn.getBalance(who.publicKey)) - before });
  } catch (e) { step(label + "_error", { err: String(e.message).slice(0, 200) }); }
}
await claim(payer, posYes, "claim_yes");
await claim(noBettor, posNo, "claim_no");
fs.writeFileSync("RESULT.json", JSON.stringify(log, null, 1));
