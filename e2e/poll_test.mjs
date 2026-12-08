// Runs the script of web/try.html with a fake DOM, clock and chain, and counts RPC reads over time.
import { readFileSync } from "node:fs";
import assert from "node:assert";
const src = readFileSync(new URL("../web/try.html", import.meta.url), "utf8").split('<script type="module">')[1].split("</script>")[0].replace(/^import .*$/gm, "");
const calls = { feed: 0, slot: 0, market: 0, bets: 0 };
let now = 0, tick, every, options, onSlot, subs = {}, removed = [];
const els = {}, el = () => ({ value: "", textContent: "", dataset: {}, replaceChildren() {}, append() {}, prepend() {} });
const doc = { getElementById: id => (els[id] ||= el()), createElement: el, hidden: false };
const saved = { game: JSON.stringify({ market: "M", positions: [] }) };
const wallet = { connect: async () => {}, publicKey: { toBase58: () => "me" } };
const web3 = { Connection: class { constructor(_, o) { options = o; } getSlot = async () => (calls.slot++, 10); getBalance = async () => 0; onSlotChange = f => (onSlot = f, 1); onAccountChange = (k, f) => (subs[k] = f, String(k) === "FEED" ? 2 : 3); removeAccountChangeListener = async id => removed.push(id); }, clusterApiUrl: () => "", Keypair: { generate: () => ({ secretKey: [1] }), fromSecretKey: () => ({ publicKey: wallet.publicKey }) } };
web3.PublicKey = class { constructor(k) { return new String(k); } };
const makeClient = () => ({
  FEED_ACCT: "FEED", parseFeed: d => d, myMarkets: async () => [],
  readFeed: async () => (calls.feed++, { price: 60, posted: 1 }),
  readMarket: async () => (calls.market++, { status: 1, close: 600, window: 9000, strike: 60, yes: 0, no: 0, isPrivate: false }),
  findPositions: async () => (calls.bets++, []),
});
new Function("web3", "makeClient", "document", "window", "localStorage", "location", "history", "fetch", "setInterval", "Date", src)(
  web3, makeClient, doc, {}, { getItem: k => saved[k] ?? null, setItem: (k, v) => saved[k] = v }, { search: "", origin: "", pathname: "" }, {},
  async () => ({ ok: false }), (f, ms) => { tick = f; every = ms; }, { now: () => now });
const flush = () => new Promise(r => setTimeout(r, 0));
const run = async ms => { for (const end = now + ms; now + every <= end;) { now += every; tick(); await flush(); } };
await flush(); await els.burner.onclick(); await flush();
for (const k in calls) calls[k] = 0;

// Healthy websocket: slot notifications keep arriving, so nothing is read over HTTP.
for (let i = 0; i < 60; i++) { now += 1000; onSlot({ slot: 100 + i }); if (now % every === 0) tick(); await flush(); }
assert.deepStrictEqual(calls, { feed: 0, slot: 0, market: 0, bets: 0 }, "HTTP polling while the websocket is alive");
// A pushed price is shown without a read.
subs.FEED({ data: { price: 61.5, posted: 700 } });
assert.match(els.price.textContent, /61\.50/); assert.strictEqual(calls.feed, 0);
// A change of the market account reads it once.
subs.M({}); await flush();
assert.strictEqual(calls.market, 1, "market change not picked up"); assert.strictEqual(calls.bets, 1);

// Silent websocket: fall back to slow HTTP polling.
for (const k in calls) calls[k] = 0;
now += every - (now % every);
await run(60000);
assert(calls.market >= 3 && calls.market <= 4, `fallback read the market ${calls.market} times a minute`);
assert(calls.feed <= 1 && calls.bets <= 1, "fallback reads price or bets too often");
doc.hidden = true; const before = { ...calls }; await run(60000);
assert.deepStrictEqual(calls, before, "hidden tab keeps polling");
// Start over drops the market subscription.
els.reset.onclick(); await flush();
assert.deepStrictEqual(removed, [3]);
assert.ok(!options.disableRetryOnRateLimit, "a 429 would kill a transaction without a retry");
console.log("polling OK", calls);
