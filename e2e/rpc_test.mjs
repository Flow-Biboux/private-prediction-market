// Offline check of the RPC proxy (web/api/rpc.mjs) and of the page's use of it.
import assert from "node:assert/strict";
import fs from "node:fs";
const read = p => fs.readFileSync(new URL(p, import.meta.url), "utf8");
const { default: handler } = await import("data:text/javascript," + encodeURIComponent(read("../web/api/rpc.mjs")));
const call = async (url, body, upstream, method = "POST") => {
  const out = {};
  const res = { setHeader() {}, status(c) { out.code = c; return this; }, json(b) { out.body = b; return this; }, send(b) { out.body = b; return this; } };
  if (url) process.env.DEVNET_RPC_URL = url; else delete process.env.DEVNET_RPC_URL;
  globalThis.fetch = upstream || (() => { throw Error("must not be called"); });
  await handler({ method, body }, res);
  return out;
};
const req = (method, params = []) => ({ jsonrpc: "2.0", id: 1, method, params });
const URL_ = "https://rpc.example/?api-key=s3cret";
assert.equal((await call(null, req("getSlot"))).code, 503);
let asked;
const ok = await call(URL_, req("getSlot"), async (u, o) => { asked = { u, o }; return { status: 200, text: async () => '{"result":1}' }; });
assert.deepEqual([ok.code, ok.body, asked.u, JSON.parse(asked.o.body).method], [200, '{"result":1}', URL_, "getSlot"]);
assert.equal((await call(URL_, req("requestAirdrop"))).code, 403);
assert.equal((await call(URL_, [req("getSlot"), req("getBlock")])).code, 403);
assert.equal((await call(URL_, req("getProgramAccounts", ["TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"]))).code, 403);
const status = await call(URL_, undefined, undefined, "GET");
assert.deepEqual([status.code, status.body], [200, { configured: true }]);
assert.deepEqual((await call(null, undefined, undefined, "GET")).body, { configured: false });
assert.equal((await call(URL_, undefined, undefined, "PUT")).code, 405);
const bad = await call(URL_, req("getSlot"), async () => { throw Error(URL_); });
assert.equal(bad.code, 502); assert.ok(!JSON.stringify(bad.body).includes("s3cret"));

for (const name of ["RPC_URL", "rpc_url"]) {
  delete process.env.DEVNET_RPC_URL; process.env[name] = URL_;
  const out = {}; globalThis.fetch = async u => (out.u = u, { status: 200, text: async () => "{}" });
  await handler({ method: "POST", body: req("getSlot") }, { setHeader() {}, status() { return this; }, json() {}, send() {} });
  assert.equal(out.u, URL_, name + " is ignored");
  delete process.env[name];
}

// Page: use the proxy when configured, the public RPC otherwise. Retries on 429 stay on.
const page = read("../web/try.html");
const src = page.slice(page.indexOf("let proxy ="), page.indexOf("const conn ="));
const run = async status => {
  const seen = [], rpcFetch = new Function("fetch", src + "return rpcFetch;")(async u => (seen.push(u), { status: u === "/api/rpc" ? status : 200 }));
  await rpcFetch("https://public", {}); await rpcFetch("https://public", {});
  return seen;
};
assert.deepEqual(await run(200), ["/api/rpc", "/api/rpc"]);
assert.deepEqual(await run(503), ["/api/rpc", "https://public", "https://public"]);
assert.ok(!page.includes("disableRetryOnRateLimit"));
console.log("rpc proxy OK");
