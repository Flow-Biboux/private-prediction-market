// Bets on the earlier private deployment stay visible and claimable; unknown programs are never signed for.
import assert from "node:assert";
import { createRequire } from "node:module";
import { makeClient } from "../web/market.js";
const web3 = createRequire(import.meta.url)("@solana/web3.js");
const { PublicKey, Keypair } = web3;
const NEW = "V8WbMn5goJGZvw8yQ9jqx9QteJ4uTMMwKF2h85qt3sV", OLD = "4Zqoqp2FqcxJ4GT7TTpv7RoMspzZvrAdD4YjVpPm3Hyc";
const me = Keypair.generate().publicKey, mOld = Keypair.generate().publicKey, mNew = Keypair.generate().publicKey, mBad = Keypair.generate().publicKey;
const owners = { [mOld]: OLD, [mNew]: NEW, [mBad]: Keypair.generate().publicKey.toBase58() };
const market = () => { const d = Buffer.alloc(128); d[0] = 2; d[1] = 1; d[2] = 1; d.writeBigUInt64LE(10000000n, 104); d.writeBigUInt64LE(20000000n, 40); d.writeBigUInt64LE(10000000n, 48); d.writeBigUInt64LE(3n, 120); return d; };
const commit = (m, claimed = 0) => { const d = Buffer.alloc(112); d[0] = 1; d[1] = claimed; d[2] = 1; m.toBuffer().copy(d, 16); return { pubkey: Keypair.generate().publicKey, account: { data: d } }; };
const accounts = { [OLD]: [commit(mOld), commit(mOld), commit(mOld)], [NEW]: [commit(mNew), commit(mNew), commit(mNew), commit(mNew, 1)] };
let sent;
const conn = {
  getMultipleAccountsInfo: async ks => ks.map(() => ({ data: market() })),
  getAccountInfo: async k => ({ data: market(), owner: new PublicKey(owners[k]) }),
  getProgramAccounts: async p => accounts[p.toBase58()] || [],
  getLatestBlockhash: async () => ({ blockhash: "11111111111111111111111111111111", lastValidBlockHeight: 1 }),
  sendRawTransaction: async () => "sig", getSignatureStatuses: async () => ({ value: [{ confirmationStatus: "confirmed" }] }),
};
const wallet = { publicKey: me, signTransaction: async tx => (sent = tx, { serialize: () => new Uint8Array() }) };
const c = makeClient(web3, conn);
assert.deepStrictEqual((await c.myMarkets(me)).map(x => [x.market, x.bets, x.old]), [[mNew.toBase58(), 3, false], [mOld.toBase58(), 3, true]]);
for (const [m, program] of [[mOld, OLD], [mNew, NEW]]) {
  const read = await c.readMarket(m.toBase58());
  assert.strictEqual(read.allRevealed, program === NEW, "the old program only opens claims at the reveal deadline");
  assert.strictEqual((await c.findCommits(m.toBase58(), me)).length, program === OLD ? 3 : 4);
  await c.claim(wallet, m.toBase58(), Keypair.generate().publicKey.toBase58(), true);
  assert.strictEqual(sent.instructions[0].programId.toBase58(), program);
}
await assert.rejects(c.readMarket(mBad.toBase58()), /unknown program/);
// All claims go in one transaction (ten per transaction at most).
const keys = n => Array.from({ length: n }, () => Keypair.generate().publicKey.toBase58());
let txs = 0; const counting = { ...wallet, signTransaction: async tx => (txs++, wallet.signTransaction(tx)) };
await c.claimAll(counting, mOld.toBase58(), keys(2), true);
assert.deepStrictEqual([txs, sent.instructions.length, sent.instructions[1].programId.toBase58()], [1, 2, OLD]);
txs = 0; await c.claimAll(counting, mNew.toBase58(), keys(12), true);
assert.deepStrictEqual([txs, sent.instructions.length], [2, 2]);

// All reveals go in one transaction too (eight per transaction at most), and stay under the size limit.
const secrets = n => keys(n).map(position => ({ position, side: 1, salt: "ab".repeat(32) }));
txs = 0; await c.revealAll(counting, mNew.toBase58(), secrets(8));
assert.deepStrictEqual([txs, sent.instructions.length, sent.instructions[7].programId.toBase58()], [1, 8, NEW]);
sent.feePayer = me; assert.ok(sent.compileMessage().serialize().length + 65 <= 1232, "reveal transaction too large");
txs = 0; await c.revealAll(counting, mOld.toBase58(), secrets(9));
assert.deepStrictEqual([txs, sent.instructions.length, sent.instructions[0].programId.toBase58()], [2, 1, OLD]);

// A bet that lost has nothing to claim, so it is not listed. The fixture market settled YES.
const lost = commit(mOld); lost.account.data[0] = 2;
accounts[OLD] = [lost]; accounts[NEW] = [];
assert.deepStrictEqual(await c.myMarkets(me), []);
console.log("old and new private bets OK");
