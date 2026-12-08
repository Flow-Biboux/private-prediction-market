// Vercel function: forwards the page's devnet RPC calls to a private endpoint. Its URL (with key) stays on the server.
const METHODS = new Set(["getAccountInfo", "getMultipleAccounts", "getProgramAccounts", "getSlot", "getBlockHeight", "getBalance",
  "getLatestBlockhash", "getMinimumBalanceForRentExemption", "getSignatureStatuses", "getRecentPrioritizationFees",
  "getFeeForMessage", "simulateTransaction", "sendTransaction"]);
const PROGRAMS = new Set(["BBdMhhhLDFujmy7h3rR8Qn9e16AGibzevMAzVPf46e4A", "V8WbMn5goJGZvw8yQ9jqx9QteJ4uTMMwKF2h85qt3sV",
  "4Zqoqp2FqcxJ4GT7TTpv7RoMspzZvrAdD4YjVpPm3Hyc"]);
const allowed = c => METHODS.has(c?.method) && (c.method !== "getProgramAccounts" || PROGRAMS.has(c.params?.[0]));

export default async function handler(req, res) {
  const url = process.env.DEVNET_RPC_URL || process.env.RPC_URL || process.env.rpc_url;
  if (req.method === "GET") return res.status(200).json({ configured: !!url }); // says whether, never what
  if (req.method !== "POST") return res.status(405).json({ error: "POST only" });
  if (!url) return res.status(503).json({ error: "no private RPC configured" });
  const calls = Array.isArray(req.body) ? req.body : [req.body];
  if (!calls.length || calls.length > 10 || !calls.every(allowed)) return res.status(403).json({ error: "method not allowed" });
  try {
    const r = await fetch(url, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(req.body) });
    res.setHeader("Content-Type", "application/json");
    return res.status(r.status).send(await r.text());
  } catch {
    return res.status(502).json({ error: "could not reach the RPC" });
  }
}
