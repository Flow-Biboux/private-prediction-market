//! LiteSVM tests for the Pyth-settled market. Needs the SBF build: `cargo build-sbf --manifest-path ../program/Cargo.toml`.
use litesvm::LiteSVM;
use solana_account::Account;
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_message::{Message, VersionedMessage};
use solana_signer::Signer;
use solana_transaction::versioned::VersionedTransaction;

const SOL: u64 = 1_000_000_000;
const RECEIVER: &str = "rec5EKMGg6MxZYaMdyBfgwp4d5rB9T1VQH5pJv5LtFJ";
const FEED: [u8; 32] = [7u8; 32];
// error codes (6000 + enum index)
const BAD_ACCOUNT: u32 = 6001;
const NOT_OPEN: u32 = 6003;
const BETTING_CLOSED: u32 = 6004;
const TOO_EARLY: u32 = 6005;
const BAD_ORACLE_OWNER: u32 = 6006;
const BAD_FEED: u32 = 6007;
const NOT_FULLY_VERIFIED: u32 = 6008;
const LOW_CONF: u32 = 6009;
const OUTSIDE_WINDOW: u32 = 6010;
const NOT_SETTLED: u32 = 6011;
const ALREADY_CLAIMED: u32 = 6012;
const NOT_OWNER: u32 = 6013;
const BAD_EXPO: u32 = 6016;
const ALREADY_SETTLED: u32 = 6017;

fn recv() -> Address {
    RECEIVER.parse().unwrap()
}

fn pid() -> Address {
    Address::new_unique()
}

struct W {
    svm: LiteSVM,
    prog: Address,
    market: Address,
    receiver: Address,
}

fn so() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/deploy/pyth_market.so")
}

/// Build a PriceUpdateV2-shaped account (layout verified against a real devnet account, see real_devnet_account test).
fn price_acct(owner: Address, level: u8, feed: [u8; 32], px: i64, conf: u64, expo: i32, posted: u64) -> Account {
    let mut d = vec![0u8; 134];
    d[40] = level;
    d[41..73].copy_from_slice(&feed);
    d[73..81].copy_from_slice(&px.to_le_bytes());
    d[81..89].copy_from_slice(&conf.to_le_bytes());
    d[89..93].copy_from_slice(&expo.to_le_bytes());
    d[125..133].copy_from_slice(&posted.to_le_bytes());
    Account { lamports: 5_000_000, data: d, owner, executable: false, rent_epoch: 0 }
}

fn prog_acct(owner: Address, len: usize) -> Account {
    Account { lamports: 3_000_000, data: vec![0u8; len], owner, executable: false, rent_epoch: 0 }
}

fn send(w: &mut W, ix: Instruction, payer: &Keypair) -> Result<(), u32> {
    w.svm.expire_blockhash();
    let msg = Message::new_with_blockhash(&[ix], Some(&payer.pubkey()), &w.svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[payer]).unwrap();
    match w.svm.send_transaction(tx) {
        Ok(_) => Ok(()),
        Err(f) => {
            let s = format!("{:?}", f.err);
            // InstructionError(0, Custom(N))
            if let Some(i) = s.find("Custom(") {
                let n: String = s[i + 7..].chars().take_while(|c| c.is_ascii_digit()).collect();
                Err(n.parse().unwrap())
            } else {
                eprintln!("non-custom error: {s}");
                Err(0)
            }
        }
    }
}

fn new_world(strike: i64, expo: i32, close: u64, window: u64) -> (W, Keypair) {
    let mut svm = LiteSVM::new().with_sigverify(false);
    let prog = pid();
    svm.add_program_from_file(prog, so()).expect("run cargo build-sbf first");
    let market = pid();
    svm.set_account(market, prog_acct(prog, 128)).unwrap();
    let receiver: Address = RECEIVER.parse().unwrap();
    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 100 * SOL).unwrap();
    let mut w = W { svm, prog, market, receiver };
    let mut d = vec![0u8];
    d.extend_from_slice(&FEED);
    d.extend_from_slice(&strike.to_le_bytes());
    d.extend_from_slice(&expo.to_le_bytes());
    d.extend_from_slice(&close.to_le_bytes());
    d.extend_from_slice(&window.to_le_bytes());
    let ix = Instruction { program_id: w.prog, accounts: vec![AccountMeta::new(w.market, false)], data: d };
    send(&mut w, ix, &payer).expect("create_market");
    (w, payer)
}

fn bettor(w: &mut W, side: u8, amount: u64) -> (Keypair, Address, Result<(), u32>) {
    let kp = Keypair::new();
    w.svm.airdrop(&kp.pubkey(), 10 * SOL).unwrap();
    let pos = pid();
    w.svm.set_account(pos, prog_acct(w.prog, 80)).unwrap();
    let mut d = vec![1u8, side];
    d.extend_from_slice(&amount.to_le_bytes());
    let ix = Instruction {
        program_id: w.prog,
        accounts: vec![
            AccountMeta::new(w.market, false),
            AccountMeta::new(pos, false),
            AccountMeta::new(kp.pubkey(), true),
            AccountMeta::new_readonly(Address::default(), false),
        ],
        data: d,
    };
    let r = send(w, ix, &kp);
    (kp, pos, r)
}

fn settle(w: &mut W, price: Address, payer: &Keypair) -> Result<(), u32> {
    let ix = Instruction {
        program_id: w.prog,
        accounts: vec![AccountMeta::new(w.market, false), AccountMeta::new_readonly(price, false)],
        data: vec![2u8],
    };
    send(w, ix, payer)
}

fn claim(w: &mut W, pos: Address, owner: &Keypair) -> Result<(), u32> {
    let ix = Instruction {
        program_id: w.prog,
        accounts: vec![
            AccountMeta::new(w.market, false),
            AccountMeta::new(pos, false),
            AccountMeta::new(owner.pubkey(), true),
        ],
        data: vec![3u8],
    };
    send(w, ix, owner)
}

fn put_price(w: &mut W, a: Account) -> Address {
    let k = pid();
    w.svm.set_account(k, a).unwrap();
    k
}

fn bal(w: &W, a: &Address) -> u64 {
    w.svm.get_account(a).map(|x| x.lamports).unwrap_or(0)
}

const STRIKE: i64 = 100_00000000; // 100.00 with expo -8
const CLOSE: u64 = 1_000_000_000; // above LiteSVM's default start slot
const WIN: u64 = 500;

#[test]
fn yes_wins_pro_rata_and_pool_is_conserved() {
    let (mut w, payer) = new_world(STRIKE, -8, CLOSE, WIN);
    let (a, pa, r1) = bettor(&mut w, 1, 1 * SOL);
    let (c, pc, r2) = bettor(&mut w, 1, 3 * SOL);
    let (b, pb, r3) = bettor(&mut w, 2, 4 * SOL);
    r1.unwrap();
    r2.unwrap();
    r3.unwrap();
    let market_before = bal(&w, &w.market);
    w.svm.warp_to_slot(CLOSE + 10);
    let px = put_price(&mut w, price_acct(recv(), 1, FEED, 101_00000000, 1_000000, -8, CLOSE + 5));
    settle(&mut w, px, &payer).unwrap();
    let (ba, bc, bb) = (bal(&w, &a.pubkey()), bal(&w, &c.pubkey()), bal(&w, &b.pubkey()));
    claim(&mut w, pa, &a).unwrap();
    claim(&mut w, pc, &c).unwrap();
    claim(&mut w, pb, &b).unwrap(); // loser: succeeds with 0 payout
    // pool = 8 SOL, yes side = 4 SOL: A gets 1/4 of 8 = 2, C gets 6
    let d = |x: u64, y: u64| x as i128 - y as i128 + 5_000; // add back the tx fee
    assert_eq!(d(bal(&w, &a.pubkey()), ba), 2 * SOL as i128, "A payout");
    assert_eq!(d(bal(&w, &c.pubkey()), bc), 6 * SOL as i128);
    assert_eq!(d(bal(&w, &b.pubkey()), bb), 0);
    assert_eq!(market_before, 8 * SOL + 3_000_000);
    assert_eq!(bal(&w, &w.market), 3_000_000, "pool fully paid out, only the rent floor remains");
}

#[test]
fn no_wins_when_price_below_strike() {
    let (mut w, payer) = new_world(STRIKE, -8, CLOSE, WIN);
    let (a, pa, _) = bettor(&mut w, 1, 1 * SOL);
    let (b, pb, _) = bettor(&mut w, 2, 1 * SOL);
    w.svm.warp_to_slot(CLOSE + 1);
    let px = put_price(&mut w, price_acct(recv(), 1, FEED, 99_00000000, 1_000000, -8, CLOSE + 1));
    settle(&mut w, px, &payer).unwrap();
    let before = bal(&w, &b.pubkey());
    claim(&mut w, pb, &b).unwrap();
    assert!(bal(&w, &b.pubkey()) + 5_000 - before >= 2 * SOL - 1);
    let after_a = bal(&w, &a.pubkey());
    claim(&mut w, pa, &a).unwrap();
    assert!(bal(&w, &a.pubkey()) <= after_a, "loser gets nothing");
}

#[test]
fn settle_rejects_wrong_feed() {
    let (mut w, payer) = new_world(STRIKE, -8, CLOSE, WIN);
    bettor(&mut w, 1, SOL);
    w.svm.warp_to_slot(CLOSE + 1);
    let px = put_price(&mut w, price_acct(recv(), 1, [9u8; 32], 200_00000000, 1, -8, CLOSE + 1));
    assert_eq!(settle(&mut w, px, &payer), Err(BAD_FEED));
}

#[test]
fn settle_rejects_price_posted_before_close_or_after_window() {
    let (mut w, payer) = new_world(STRIKE, -8, CLOSE, WIN);
    bettor(&mut w, 1, SOL);
    w.svm.warp_to_slot(CLOSE + WIN + 50);
    let early = put_price(&mut w, price_acct(recv(), 1, FEED, 200_00000000, 1, -8, CLOSE - 1));
    assert_eq!(settle(&mut w, early, &payer), Err(OUTSIDE_WINDOW), "stale: posted before close");
    let late = put_price(&mut w, price_acct(recv(), 1, FEED, 200_00000000, 1, -8, CLOSE + WIN + 1));
    assert_eq!(settle(&mut w, late, &payer), Err(OUTSIDE_WINDOW), "posted after window");
}

#[test]
fn settle_rejects_low_confidence() {
    let (mut w, payer) = new_world(STRIKE, -8, CLOSE, WIN);
    bettor(&mut w, 1, SOL);
    w.svm.warp_to_slot(CLOSE + 1);
    // conf 2% of price > 1% limit
    let px = put_price(&mut w, price_acct(recv(), 1, FEED, 100_00000000, 2_00000000, -8, CLOSE + 1));
    assert_eq!(settle(&mut w, px, &payer), Err(LOW_CONF));
    // exactly 1% passes
    let ok = put_price(&mut w, price_acct(recv(), 1, FEED, 100_00000000, 1_00000000, -8, CLOSE + 1));
    // (only one-sided pool: outcome becomes refund, but settle itself succeeds)
    assert_eq!(settle(&mut w, ok, &payer), Ok(()));
}

#[test]
fn settle_rejects_fake_oracle_owner_partial_verification_and_bad_expo() {
    let (mut w, payer) = new_world(STRIKE, -8, CLOSE, WIN);
    bettor(&mut w, 1, SOL);
    w.svm.warp_to_slot(CLOSE + 1);
    let fake = put_price(&mut w, price_acct(pid(), 1, FEED, 200_00000000, 1, -8, CLOSE + 1));
    assert_eq!(settle(&mut w, fake, &payer), Err(BAD_ORACLE_OWNER), "attacker-owned account");
    let partial = put_price(&mut w, price_acct(recv(), 0, FEED, 200_00000000, 1, -8, CLOSE + 1));
    assert_eq!(settle(&mut w, partial, &payer), Err(NOT_FULLY_VERIFIED));
    let expo = put_price(&mut w, price_acct(recv(), 1, FEED, 200_00000000, 1, -6, CLOSE + 1));
    assert_eq!(settle(&mut w, expo, &payer), Err(BAD_EXPO));
}

#[test]
fn settle_accepts_pyth_core_compatible_receiver() {
    let (mut w, payer) = new_world(STRIKE, -8, CLOSE, WIN);
    bettor(&mut w, 1, SOL);
    bettor(&mut w, 2, SOL);
    w.svm.warp_to_slot(CLOSE + 1);
    let compat: Address = "rec2HHDDnjLfj4kE7VyEtFA1HPGQLK33259532cRyHp".parse().unwrap();
    let px = put_price(&mut w, price_acct(compat, 1, FEED, 101_00000000, 1, -8, CLOSE + 1));
    assert_eq!(settle(&mut w, px, &payer), Ok(()));
}

#[test]
fn settle_too_early_and_twice() {
    let (mut w, payer) = new_world(STRIKE, -8, CLOSE, WIN);
    bettor(&mut w, 1, SOL);
    bettor(&mut w, 2, SOL);
    let px = put_price(&mut w, price_acct(recv(), 1, FEED, 101_00000000, 1, -8, CLOSE + 1));
    w.svm.warp_to_slot(CLOSE - 1);
    assert_eq!(settle(&mut w, px, &payer), Err(TOO_EARLY));
    w.svm.warp_to_slot(CLOSE + 1);
    assert_eq!(settle(&mut w, px, &payer), Ok(()));
    assert_eq!(settle(&mut w, px, &payer), Err(ALREADY_SETTLED));
}

#[test]
fn bet_rejected_after_close_and_after_settle() {
    let (mut w, payer) = new_world(STRIKE, -8, CLOSE, WIN);
    bettor(&mut w, 1, SOL);
    bettor(&mut w, 2, SOL);
    w.svm.warp_to_slot(CLOSE);
    assert_eq!(bettor(&mut w, 1, SOL).2, Err(BETTING_CLOSED));
    let px = put_price(&mut w, price_acct(recv(), 1, FEED, 101_00000000, 1, -8, CLOSE));
    settle(&mut w, px, &payer).unwrap();
    assert_eq!(bettor(&mut w, 1, SOL).2, Err(NOT_OPEN));
}

#[test]
fn double_claim_and_wrong_owner_rejected() {
    let (mut w, payer) = new_world(STRIKE, -8, CLOSE, WIN);
    let (a, pa, _) = bettor(&mut w, 1, SOL);
    let (_b, _pb, _) = bettor(&mut w, 2, SOL);
    w.svm.warp_to_slot(CLOSE + 1);
    let px = put_price(&mut w, price_acct(recv(), 1, FEED, 101_00000000, 1, -8, CLOSE + 1));
    settle(&mut w, px, &payer).unwrap();
    let thief = Keypair::new();
    w.svm.airdrop(&thief.pubkey(), SOL).unwrap();
    assert_eq!(claim(&mut w, pa, &thief), Err(NOT_OWNER));
    claim(&mut w, pa, &a).unwrap();
    assert_eq!(claim(&mut w, pa, &a), Err(ALREADY_CLAIMED));
}

#[test]
fn claim_before_settle_rejected_then_refund_when_oracle_never_settles() {
    let (mut w, _payer) = new_world(STRIKE, -8, CLOSE, WIN);
    let (a, pa, _) = bettor(&mut w, 1, 2 * SOL);
    let (_b, _pb, _) = bettor(&mut w, 2, SOL);
    w.svm.warp_to_slot(CLOSE + 10);
    assert_eq!(claim(&mut w, pa, &a), Err(NOT_SETTLED));
    w.svm.warp_to_slot(CLOSE + WIN + 1);
    let before = bal(&w, &a.pubkey());
    claim(&mut w, pa, &a).unwrap();
    assert_eq!(bal(&w, &a.pubkey()) + 5_000 - before, 2 * SOL, "full stake refunded");
}

#[test]
fn refund_when_winning_side_is_empty() {
    let (mut w, payer) = new_world(STRIKE, -8, CLOSE, WIN);
    let (a, pa, _) = bettor(&mut w, 2, SOL); // only NO bets
    w.svm.warp_to_slot(CLOSE + 1);
    let px = put_price(&mut w, price_acct(recv(), 1, FEED, 150_00000000, 1, -8, CLOSE + 1)); // YES wins, nobody on YES
    settle(&mut w, px, &payer).unwrap();
    let before = bal(&w, &a.pubkey());
    claim(&mut w, pa, &a).unwrap();
    assert_eq!(bal(&w, &a.pubkey()) + 5_000 - before, SOL);
}

#[test]
fn position_account_must_be_program_owned() {
    let (mut w, _payer) = new_world(STRIKE, -8, CLOSE, WIN);
    let kp = Keypair::new();
    w.svm.airdrop(&kp.pubkey(), 10 * SOL).unwrap();
    let pos = pid();
    w.svm.set_account(pos, prog_acct(pid(), 80)).unwrap(); // wrong owner
    let mut d = vec![1u8, 1];
    d.extend_from_slice(&SOL.to_le_bytes());
    let ix = Instruction {
        program_id: w.prog,
        accounts: vec![
            AccountMeta::new(w.market, false),
            AccountMeta::new(pos, false),
            AccountMeta::new(kp.pubkey(), true),
            AccountMeta::new_readonly(Address::default(), false),
        ],
        data: d,
    };
    assert_eq!(send(&mut w, ix, &kp), Err(BAD_ACCOUNT));
}

/// A REAL Pyth SOL/USD PriceUpdateV2 account dumped from devnet (fixtures/sol_usd_devnet.json)
/// parses with the program's offsets and settles the market.
#[test]
fn real_devnet_account_settles() {
    let j: serde_json::Value = serde_json::from_str(include_str!("../../fixtures/sol_usd_devnet.json")).unwrap();
    let v = &j["result"]["value"];
    let data = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.decode(v["data"][0].as_str().unwrap()).unwrap()
    };
    let feed: [u8; 32] = data[41..73].try_into().unwrap();
    assert_eq!(v["owner"].as_str().unwrap(), RECEIVER);
    let posted = u64::from_le_bytes(data[125..133].try_into().unwrap());
    let expo = i32::from_le_bytes(data[89..93].try_into().unwrap());
    // market on the real feed: SOL/USD >= 60 USD at a close slot just before the posted slot
    let mut svm = LiteSVM::new().with_sigverify(false);
    let prog = pid();
    svm.add_program_from_file(prog, so()).unwrap();
    let market = pid();
    svm.set_account(market, prog_acct(prog, 128)).unwrap();
    let receiver: Address = RECEIVER.parse().unwrap();
    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 100 * SOL).unwrap();
    let mut w = W { svm, prog, market, receiver };
    let close = posted - 100;
    let mut d = vec![0u8];
    d.extend_from_slice(&feed);
    d.extend_from_slice(&(60_00000000i64).to_le_bytes());
    d.extend_from_slice(&expo.to_le_bytes());
    d.extend_from_slice(&close.to_le_bytes());
    d.extend_from_slice(&1000u64.to_le_bytes());
    let ix = Instruction { program_id: w.prog, accounts: vec![AccountMeta::new(w.market, false)], data: d };
    send(&mut w, ix, &payer).unwrap();
    let (_a, _pa, r1) = bettor(&mut w, 1, SOL);
    let (_b, _pb, r2) = bettor(&mut w, 2, SOL);
    r1.unwrap();
    r2.unwrap();
    w.svm.warp_to_slot(posted + 1);
    let key = pid();
    w.svm
        .set_account(key, Account { lamports: v["lamports"].as_u64().unwrap(), data, owner: receiver, executable: false, rent_epoch: 0 })
        .unwrap();
    // bets were placed at slot 0 (< close); settle with the real account
    settle(&mut w, key, &payer).unwrap();
    let m = w.svm.get_account(&w.market).unwrap().data;
    assert_eq!(m[0], 2, "settled");
    assert_eq!(m[1], 1, "YES: real price (~69 USD) >= 60");
}
