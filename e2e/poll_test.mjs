// Runs the script of web/try.html with a fake DOM, clock and chain, and counts RPC reads over time.
import { readFileSync } from "node:fs";
import assert from "node:assert";
const src = readFileSync(new URL("../web/try.html", import.meta.url), "utf8").split('<script type="module">')[1].split("</script>")[0].replace(/^import .*$/gm, "");
const calls = { feed: 0, slot: 0, market: 0, bets: 0 };
let now = 0, tick, every, options;
const els = {}, el = () => ({ value: "", textContent: "", dataset: {}, replaceChildren() {}, append() {}, prepend() {} });
const doc = { getElementById: id => (els[id] ||= el()), createElement: el, hidden: false };
const saved = { game: JSON.stringify({ market: "M", positions: [] }) };
const wallet = { connect: async () => {}, publicKey: { toBase58: () => "me" } };
const web3 = { Connection: class { constructor(_, o) { options = o; } getSlot = async () => (calls.slot++, 10); getBalance = async () => 0; }, clusterApiUrl: () => "", Keypair: { generate: () => ({ secretKey: [1] }), fromSecretKey: () => ({ publicKey: wallet.publicKey }) } };
const makeClient = () => ({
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
await run(60000);
assert(calls.feed <= 1, `price read ${calls.feed} times a minute`);
assert(calls.bets <= 1, `own bets scanned ${calls.bets} times a minute`);
assert(calls.market >= 3 && calls.market <= 4, `market read ${calls.market} times a minute`);
doc.hidden = true; const before = { ...calls }; await run(60000);
assert.deepStrictEqual(calls, before, "hidden tab keeps polling");
assert.strictEqual(options.disableRetryOnRateLimit, true, "web3.js retries 429 on its own");
console.log("polling OK", calls);
