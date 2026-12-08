// Vercel function: fetches the latest signed Pyth SOL/USD update. The API key stays on the server.
const FEED = "ef0d8b6fda2ceba41da15d4095d1da392a0d2f8ed0c6c7bc0f4cfac8c280b56d";
const URL_ = `https://pyth.dourolabs.app/hermes/v2/updates/price/latest?ids[]=${FEED}&encoding=base64`;

export default async function handler(req, res) {
  res.setHeader("Cache-Control", "s-maxage=2"); // many visitors share one upstream request
  const key = process.env.PYTH_API_KEY;
  if (!key) return res.status(503).json({ error: "no Pyth key configured" });
  try {
    const r = await fetch(URL_, { headers: { Authorization: `Bearer ${key}` } });
    if (!r.ok) return res.status(502).json({ error: `Pyth answered ${r.status}` });
    return res.status(200).json({ data: (await r.json()).binary.data });
  } catch {
    return res.status(502).json({ error: "could not reach Pyth" });
  }
}
