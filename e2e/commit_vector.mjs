// Offline check: prints the commitment for a fixed vector (side 1, salt 0x01*32, market/bettor 0x02/0x03*32).
// The LiteSVM tests and web/commit.html must agree with this value. No network, no secrets.
import crypto from "node:crypto";
const h = crypto.createHash("sha256").update(Buffer.from([1])).update(Buffer.alloc(32, 1)).update(Buffer.alloc(32, 2)).update(Buffer.alloc(32, 3)).digest("hex");
console.log(h);
