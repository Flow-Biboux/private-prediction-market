import { Connection, PublicKey } from "@solana/web3.js";
const conn = new Connection(`https://devnet.helius-rpc.com/?api-key=${process.env.HELIUS_API_KEY}`);
const feed = Buffer.from("ef0d8b6fda2ceba41da15d4095d1da392a0d2f8ed0c6c7bc0f4cfac8c280b56d", "hex");
for (const [name, prog] of [["core", "pythWSnswVUd12oZpeFP8e9CVaEqJg25g1Vtc2biRsT"], ["compat", "pyt2F414BA6dPttK6RddPZUdHfapoBN24GL5wbrPCou"]]) {
  const [addr] = PublicKey.findProgramAddressSync([Buffer.from([0, 0]), feed], new PublicKey(prog));
  const a = await conn.getAccountInfo(addr);
  if (!a) { console.log(name, addr.toBase58(), "missing"); continue; }
  const d = a.data;
  console.log(name, addr.toBase58(), "owner", a.owner.toBase58(), "len", d.length, "lvl", d[40], "px", Number(d.readBigInt64LE(73)) / 1e8, "posted", Number(d.readBigUInt64LE(125)), "slot now", await conn.getSlot(), "t", Number(d.readBigInt64LE(93)), "now", Math.floor(Date.now() / 1000));
}
