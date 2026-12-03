import {createRequire} from "module";import assert from "assert";
const {decodeMarket,decodeCommit,phase}=createRequire(import.meta.url)("../web/decode.js");
const m=new Uint8Array(128),d=new DataView(m.buffer);m[0]=2;m[1]=1;m[2]=1;d.setBigUint64(8,100n,true);d.setBigUint64(16,2500n,true);d.setBigUint64(40,20n,true);d.setBigUint64(48,10n,true);d.setBigUint64(104,10n,true);d.setBigUint64(112,400n,true);d.setBigUint64(120,3n,true);
const c=new Uint8Array(112),e=new DataView(c.buffer);c[0]=1;c[2]=1;e.setBigUint64(8,10n,true);
const M=decodeMarket(m),C=decodeCommit(c);
assert.equal(phase(M,C,50).payout,null);
assert.equal(phase(M,C,300).payout,null);
assert.equal(phase(M,C,501).payout,15n); // 10*(3*10)/20
assert.equal(phase(M,{...C,side:2},501).payout,0n);
assert.equal(phase(M,{...C,claimed:true},501).payout,0n);
assert.equal(phase({...M,status:1,yes:0n},C,3000).payout,10n);
console.log("decode tests ok");
