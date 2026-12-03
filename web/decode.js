// Pure decoders for the private market accounts (layouts: market/program/src/lib.rs header).
const A="123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
function b58enc(u){let n=0n;for(const x of u)n=n*256n+BigInt(x);let s="";while(n>0n){s=A[Number(n%58n)]+s;n/=58n}
 for(const x of u){if(x===0)s="1"+s;else break}return s}
const dv=u=>new DataView(u.buffer,u.byteOffset,u.byteLength);
function decodeMarket(u){if(u.length!==128)throw Error("not a market account (len "+u.length+")");const d=dv(u);
 return{status:u[0],outcome:u[1],private:u[2]===1,close:d.getBigUint64(8,true),window:d.getBigUint64(16,true),
 strike:d.getBigInt64(24,true),yes:d.getBigUint64(40,true),no:d.getBigUint64(48,true),stake:d.getBigUint64(104,true),
 revealWindow:d.getBigUint64(112,true),commitCount:d.getBigUint64(120,true)}}
function decodeCommit(u){if(u.length!==112)throw Error("not a commit account (len "+u.length+")");const d=dv(u);
 return{side:u[0],claimed:u[1]===1,revealed:u[2]===1,stake:d.getBigUint64(8,true),market:b58enc(u.slice(16,48)),bettor:b58enc(u.slice(48,80))}}
// Mirrors claim_private. Returns {phase, payout} (payout in lamports, null if not claimable yet).
function phase(m,c,slot){slot=BigInt(slot);const revealEnd=m.close+m.revealWindow;
 if(slot<m.close)return{phase:"betting open",payout:null};
 if(slot<=revealEnd)return{phase:c.revealed?"reveal window (revealed)":"reveal window (reveal now)",payout:null};
 if(c.claimed)return{phase:"already claimed",payout:0n};
 let outcome;if(m.status===2)outcome=m.outcome;else if(m.status===1&&slot>m.close+m.window)outcome=3;else return{phase:"awaiting settle()",payout:null};
 if(outcome===3)return{phase:"refund",payout:c.stake};
 const win=outcome===1?m.yes:m.no;if(win===0n)return{phase:"nobody revealed winner: refund",payout:c.stake};
 if(!c.revealed||(outcome===1)!==(c.side===1))return{phase:"lost / unrevealed",payout:0n};
 return{phase:"won",payout:c.stake*(m.commitCount*c.stake)/win}}
if(typeof module!=="undefined")module.exports={decodeMarket,decodeCommit,phase,b58enc};
