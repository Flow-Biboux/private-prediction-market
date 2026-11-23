// PRIVATE mode devnet e2e (commit-reveal). NOT YET RUN: needs the private program deployed (PRIVATE_PROGRAM env) + HELIUS_API_KEY + DEVNET_TEST_SECRET.
// A REAL Pyth sponsored push-feed account (Pyth Core Compatible, SOL/USD, shard 0) settles a market.
// No Hermes key needed. Devnet test wallet only.
// env: HELIUS_API_KEY, DEVNET_TEST_SECRET (never printed). Usage: node e2e.mjs
import { Connection, Keypair, PublicKey, SystemProgram, Transaction, TransactionInstruction, sendAndConfirmTransaction, LAMPORTS_PER_SOL } from "@solana/web3.js";
import bs58 from "bs58";
import fs from "node:fs";

if (!process.env.PRIVATE_PROGRAM) throw new Error("set PRIVATE_PROGRAM to the devnet id of the build that includes instructions 4-6");
const PROGRAM = new PublicKey(process.env.PRIVATE_PROGRAM);
import crypto from "node:crypto";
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
const window = 2500;
const revealWindow = 400; // ~3 min after close; claim only after close + revealWindow
const stake = 0.01 * LAMPORTS_PER_SOL; // ~17 min: the devnet feed posts every few minutes
step("plan", { revealWindow, stake, feedAccount: FEED_ACCT.toBase58(), feedOwner: f0.owner, price: px0, strikeUsd, slot0, close, window });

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
const createData = Buffer.concat([Buffer.from([4]), Buffer.from(FEED, "hex"), i64(strike), i32(-8), u64(close), u64(window), u64(stake), u64(revealWindow)]);
await send([m.ix, new TransactionInstruction({ programId: PROGRAM, keys: [{ pubkey: m.kp.publicKey, isSigner: false, isWritable: true }], data: createData })], [payer, m.kp], "create_private_market");
step("market", { address: m.kp.publicKey.toBase58() });

const noBettor = Keypair.generate();
await send([SystemProgram.transfer({ fromPubkey: payer.publicKey, toPubkey: noBettor.publicKey, lamports: 0.03 * LAMPORTS_PER_SOL })], [payer], "fund_no_bettor");

const commitment = (side, salt, who) => crypto.createHash("sha256").update(Buffer.from([side])).update(salt).update(m.kp.publicKey.toBytes()).update(who.publicKey.toBytes()).digest();
async function commit(who, side, label) {
  const c = await acct(112);
  const salt = crypto.randomBytes(32);
  const keys = [
    { pubkey: m.kp.publicKey, isSigner: false, isWritable: true },
    { pubkey: c.kp.publicKey, isSigner: false, isWritable: true },
    { pubkey: who.publicKey, isSigner: true, isWritable: true },
    { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
  ];
  const ix = new TransactionInstruction({ programId: PROGRAM, keys, data: Buffer.concat([Buffer.from([5]), commitment(side, salt, who)]) });
  const signers = who.publicKey.equals(payer.publicKey) ? [payer, c.kp] : [payer, who, c.kp];
  await send([c.ix, ix], signers, label);
  // what an observer can read before reveal: side byte must be 0
  const cd = (await conn.getAccountInfo(c.kp.publicKey)).data;
  step(label + "_onchain_view", { sideByte: cd[0], revealed: cd[2], commitmentHex: cd.subarray(80, 112).toString("hex") });
  return { who, side, salt, acct: c.kp.publicKey };
}
const bYes = await commit(payer, 1, "commit_yes");
const bNo = await commit(noBettor, 2, "commit_no");
const mv = (await conn.getAccountInfo(m.kp.publicKey)).data;
step("market_view_before_reveal", { yesTotal: Number(mv.readBigUInt64LE(40)), noTotal: Number(mv.readBigUInt64LE(48)), commits: Number(mv.readBigUInt64LE(120)) });

while ((await conn.getSlot()) <= close) await new Promise((r) => setTimeout(r, 2000));
step("closed", { slot: await conn.getSlot() });

async function reveal(b, label) {
  const keys = [
    { pubkey: m.kp.publicKey, isSigner: false, isWritable: true },
    { pubkey: b.acct, isSigner: false, isWritable: true },
    { pubkey: b.who.publicKey, isSigner: true, isWritable: false },
  ];
  const ix = new TransactionInstruction({ programId: PROGRAM, keys, data: Buffer.concat([Buffer.from([6, b.side]), b.salt]) });
  const signers = b.who.publicKey.equals(payer.publicKey) ? [payer] : [payer, b.who];
  await send([ix], signers, label);
}
await reveal(bYes, "reveal_yes");
await reveal(bNo, "reveal_no");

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
step("market_state", { status: md[0], outcome: md[1], settledPrice: Number(md.readBigInt64LE(88)) / 1e8, yesTotal: Number(md.readBigUInt64LE(40)), noTotal: Number(md.readBigUInt64LE(48)) });

while ((await conn.getSlot()) <= close + revealWindow) await new Promise((r) => setTimeout(r, 2000));
async function claim(b, label) {
  const before = await conn.getBalance(b.who.publicKey);
  const ix = new TransactionInstruction({
    programId: PROGRAM,
    keys: [
      { pubkey: m.kp.publicKey, isSigner: false, isWritable: true },
      { pubkey: b.acct, isSigner: false, isWritable: true },
      { pubkey: b.who.publicKey, isSigner: true, isWritable: true },
    ],
    data: Buffer.from([3]),
  });
  const signers = b.who.publicKey.equals(payer.publicKey) ? [payer] : [payer, b.who];
  try {
    const sig = await send([ix], signers, label);
    step(label + "_balance", { sig, deltaLamports: (await conn.getBalance(b.who.publicKey)) - before });
  } catch (e) { step(label + "_error", { err: String(e.message).slice(0, 200) }); }
}
await claim(bYes, "claim_yes");
await claim(bNo, "claim_no");
fs.writeFileSync("RESULT_PRIVATE.json", JSON.stringify(log, null, 1));
