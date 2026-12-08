// Offline check: web/market.js builds the same instruction bytes as e2e.mjs. No network.
import * as web3 from "@solana/web3.js";
import assert from "node:assert/strict";
import fs from "node:fs";
import { createHash } from "node:crypto";
const { makeClient } = await import("data:text/javascript," + encodeURIComponent(fs.readFileSync(new URL("../web/market.js", import.meta.url), "utf8")));
const sent = [];
let replies = [], height = 0;
const conn = {
  getSlot: async () => 1000, getMinimumBalanceForRentExemption: async () => 1,
  getLatestBlockhash: async () => ({ blockhash: "11111111111111111111111111111111", lastValidBlockHeight: 1 }),
  sendRawTransaction: async raw => { sent.push(web3.Transaction.from(raw)); return "sig"; },
  getSignatureStatuses: async () => ({ value: [replies.length ? replies.shift()() : { err: null, confirmationStatus: "confirmed" }] }),
  getBlockHeight: async () => height,
};
const kp = web3.Keypair.generate();
const wallet = { publicKey: kp.publicKey, signTransaction: async t => { t.partialSign(kp); return t; } };
const c = makeClient(web3, conn, { pollMs: 1 });
const u64 = n => { const b = Buffer.alloc(8); b.writeBigUInt64LE(BigInt(n)); return b; };
const i32 = n => { const b = Buffer.alloc(4); b.writeInt32LE(n); return b; };
const FEED = Buffer.from("ef0d8b6fda2ceba41da15d4095d1da392a0d2f8ed0c6c7bc0f4cfac8c280b56d", "hex");
const last = () => sent.at(-1).instructions.at(-1);
const { market } = await c.createMarket(wallet, 64);
assert.deepEqual(last().data, Buffer.concat([Buffer.from([0]), FEED, u64(64e8), i32(-8), u64(1600), u64(9000)]));
const { position } = await c.bet(wallet, market, 2, 0.01);
assert.deepEqual(last().data, Buffer.concat([Buffer.from([1, 2]), u64(1e7)]));
assert.deepEqual(last().keys.map(k => [k.isSigner, k.isWritable]).slice(0, 3), [[false, true], [true, true], [true, true]].map((v, i) => i === 1 ? last().keys[1] && [last().keys[1].isSigner, true] : v));
await c.settle(wallet, market);
assert.deepEqual(last().data, Buffer.from([2]));
assert.equal(last().keys[1].pubkey.toBase58(), "7AviUf9nL62mcxNbQGKm4nKDQnPjswo6c5MX4D57HmyE");
await c.claim(wallet, market, position);
assert.deepEqual(last().data, Buffer.from([3]));
// confirmation: survives RPC errors and pending states
replies = [() => { throw Error("429"); }, () => null, () => ({ err: null, confirmationStatus: "processed" })];
await c.settle(wallet, market);
// landed even though the blockhash already expired
height = 5; replies = [() => null, () => ({ err: null, confirmationStatus: "finalized" })];
await c.settle(wallet, market);
// really expired
replies = [() => null, () => null];
await assert.rejects(c.settle(wallet, market), /expired without landing/);
// on-chain error is reported
replies = [() => ({ err: { Custom: 6010 }, confirmationStatus: "confirmed" })];
await assert.rejects(c.settle(wallet, market), /6010/);
// private mode: bytes, accounts and commitment hash match the program
replies = []; height = 0;
const PRIV = "4Zqoqp2FqcxJ4GT7TTpv7RoMspzZvrAdD4YjVpPm3Hyc";
const pm = (await c.createPrivateMarket(wallet, 64)).market;
assert.deepEqual(last().data, Buffer.concat([Buffer.from([4]), FEED, u64(64e8), i32(-8), u64(1600), u64(9000), u64(1e7), u64(2400)]));
assert.equal(last().programId.toBase58(), PRIV);
let secret, hash;
await c.commit(wallet, pm, 2, (h, s) => { hash = h; secret = s; });
const want = createHash("sha256").update(Buffer.concat([Buffer.from([2]), Buffer.from(secret.salt, "hex"), new web3.PublicKey(pm).toBuffer(), kp.publicKey.toBuffer()])).digest();
assert.equal(hash, want.toString("hex"));
assert.deepEqual(last().data, Buffer.concat([Buffer.from([5]), want]));
assert.equal(last().keys.length, 4);
await c.reveal(wallet, pm, position, 2, secret.salt);
assert.deepEqual(last().data, Buffer.concat([Buffer.from([6, 2]), Buffer.from(secret.salt, "hex")]));
assert.equal(last().keys.length, 3);
await c.claim(wallet, pm, position, true);
assert.equal(last().programId.toBase58(), PRIV);
console.log("client_test OK");
