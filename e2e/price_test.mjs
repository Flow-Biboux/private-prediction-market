// Offline check of the price proxy (web/api/price.mjs) and the post-price-then-settle flow. No network.
import * as web3 from "@solana/web3.js";
import assert from "node:assert/strict";
import fs from "node:fs";
const load = p => import("data:text/javascript," + encodeURIComponent(fs.readFileSync(new URL(p, import.meta.url), "utf8")));
const { default: handler } = await load("../web/api/price.mjs");
const call = async (key, upstream) => {
  const out = { headers: {} };
  const res = { setHeader: (k, v) => (out.headers[k] = v), status(c) { out.code = c; return this; }, json(b) { out.body = b; return this; } };
  if (key) process.env.PYTH_API_KEY = key; else delete process.env.PYTH_API_KEY;
  globalThis.fetch = upstream || (() => { throw Error("must not be called"); });
  await handler({ method: "GET" }, res);
  return out;
};
assert.equal((await call()).code, 503);
let asked;
const ok = await call("k3y", async (url, o) => { asked = { url, o }; return { ok: true, json: async () => ({ binary: { data: ["AAA="] } }) }; });
assert.equal(ok.code, 200);
assert.deepEqual(ok.body, { data: ["AAA="] });
assert.equal(asked.o.headers.Authorization, "Bearer k3y");
assert.match(asked.url, /^https:\/\/pyth\.dourolabs\.app\/hermes\/v2\/updates\/price\/latest\?ids\[\]=ef0d8b6f.*b56d&encoding=base64$/);
for (const upstream of [async () => ({ ok: false, status: 401 }), async () => { throw Error("k3y leaked"); }]) {
  const bad = await call("k3y", upstream);
  assert.equal(bad.code, 502);
  assert.ok(!JSON.stringify(bad.body).includes("k3y"));
}

// settleWithPrice: posts the update, settles on the freshly posted account, signs once, sends in order.
const { makeClient } = await load("../web/market.js");
const sent = [], priceAccount = web3.Keypair.generate().publicKey, kp = web3.Keypair.generate(), extra = web3.Keypair.generate();
let signCalls = 0, consumer, posted;
const conn = {
  getLatestBlockhash: async () => ({ blockhash: "11111111111111111111111111111111", lastValidBlockHeight: 10 }),
  sendRawTransaction: async raw => { sent.push(web3.VersionedTransaction.deserialize(raw)); return "sig" + sent.length; },
  getSignatureStatuses: async () => ({ value: [{ err: null, confirmationStatus: "confirmed" }] }),
  getBlockHeight: async () => 0,
};
const tx = signers => {
  const ixs = [web3.SystemProgram.transfer({ fromPubkey: kp.publicKey, toPubkey: signers[0]?.publicKey || kp.publicKey, lamports: 1 })];
  if (signers.length) ixs.push(web3.SystemProgram.transfer({ fromPubkey: signers[0].publicKey, toPubkey: kp.publicKey, lamports: 1 }));
  return { tx: new web3.VersionedTransaction(new web3.TransactionMessage({ payerKey: kp.publicKey, recentBlockhash: "11111111111111111111111111111111", instructions: ixs }).compileToV0Message()), signers };
};
const receiver = { newTransactionBuilder: cfg => (assert.equal(cfg.closeUpdateAccounts, true), {
  addPostPriceUpdates: async u => (posted = u),
  addPriceConsumerInstructions: async get => (consumer = await get(() => priceAccount)),
  buildVersionedTransactions: async () => [tx([extra]), tx([])],
}) };
const wallet = { publicKey: kp.publicKey, signAllTransactions: async txs => { signCalls++; txs.forEach(t => t.sign([kp])); return txs; } };
const market = web3.Keypair.generate().publicKey.toBase58();
const sig = await makeClient(web3, conn, { pollMs: 1 }).settleWithPrice(wallet, market, true, ["AAA="], receiver);
assert.deepEqual(posted, ["AAA="]);
const { instruction } = consumer[0];
assert.equal(instruction.programId.toBase58(), "4Zqoqp2FqcxJ4GT7TTpv7RoMspzZvrAdD4YjVpPm3Hyc");
assert.deepEqual([...instruction.data], [2]);
assert.equal(instruction.keys[1].pubkey, priceAccount);
assert.equal(signCalls, 1);
assert.equal(sent.length, 2);
assert.ok(sent[0].signatures.every(s => s.some(b => b)), "ephemeral signer must sign too");
assert.equal(sig, "sig2");
console.log("price proxy and settle-with-price OK");

// readMarket: reveal progress, used by the page to unlock Claim early
const raw = Buffer.alloc(128); raw[2] = 1;
const put = (o, n) => raw.writeBigUInt64LE(BigInt(n), o);
put(104, 1e7); put(120, 3); put(40, 1e7); put(48, 1e7);
const reader = makeClient(web3, { getAccountInfo: async () => ({ data: raw }) });
let got = await reader.readMarket(market);
assert.deepEqual([got.revealed, got.commits, got.allRevealed], [2, 3, false]);
put(48, 2e7);
got = await reader.readMarket(market);
assert.deepEqual([got.revealed, got.commits, got.allRevealed], [3, 3, true]);
console.log("reveal progress OK");
