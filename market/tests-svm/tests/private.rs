#![allow(dead_code)]
//! LiteSVM tests for the PRIVATE (commit-reveal) mode. Needs the SBF build: `cargo build-sbf --manifest-path ../program/Cargo.toml`.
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

const WRONG_MODE: u32 = 6018;
const BAD_REVEAL: u32 = 6019;
const REVEAL_CLOSED: u32 = 6020;
const ALREADY_REVEALED: u32 = 6021;
const REVEAL_OPEN: u32 = 6022;
const BAD_DATA: u32 = 6000;
const ALREADY_INIT: u32 = 6002;
use sha2::{Digest, Sha256};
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


const STRIKE: i64 = 100_00000000;
const CLOSE: u64 = 1_000_000_000;
const WIN: u64 = 500; // settle window
const RW: u64 = 100; // reveal window
const STAKE: u64 = SOL;

fn new_private(strike: i64, close: u64, window: u64, rw: u64) -> (W, Keypair) {
    let mut svm = LiteSVM::new().with_sigverify(false);
    let prog = pid();
    svm.add_program_from_file(prog, so()).expect("run cargo build-sbf first");
    let market = pid();
    svm.set_account(market, prog_acct(prog, 128)).unwrap();
    let receiver: Address = RECEIVER.parse().unwrap();
    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 100 * SOL).unwrap();
    let mut w = W { svm, prog, market, receiver };
    let mut d = vec![4u8];
    d.extend_from_slice(&FEED);
    d.extend_from_slice(&strike.to_le_bytes());
    d.extend_from_slice(&(-8i32).to_le_bytes());
    d.extend_from_slice(&close.to_le_bytes());
    d.extend_from_slice(&window.to_le_bytes());
    d.extend_from_slice(&STAKE.to_le_bytes());
    d.extend_from_slice(&rw.to_le_bytes());
    let ix = Instruction { program_id: w.prog, accounts: vec![AccountMeta::new(w.market, false)], data: d };
    send(&mut w, ix, &payer).expect("create_private_market");
    (w, payer)
}

struct Bet {
    kp: Keypair,
    cm: Address,
    side: u8,
    salt: [u8; 32],
}

fn commitment(side: u8, salt: &[u8; 32], market: &Address, bettor: &Address) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update([side]);
    h.update(salt);
    h.update(market.as_ref());
    h.update(bettor.as_ref());
    h.finalize().into()
}

fn commit_raw(w: &mut W, kp: &Keypair, cm: Address, c: [u8; 32]) -> Result<(), u32> {
    let mut d = vec![5u8];
    d.extend_from_slice(&c);
    let ix = Instruction {
        program_id: w.prog,
        accounts: vec![
            AccountMeta::new(w.market, false),
            AccountMeta::new(cm, false),
            AccountMeta::new(kp.pubkey(), true),
            AccountMeta::new_readonly(Address::default(), false),
        ],
        data: d,
    };
    send(w, ix, kp)
}

/// commit a bet; the salt is derived from a counter so tests are deterministic
fn place(w: &mut W, side: u8, n: u8) -> Bet {
    let kp = Keypair::new();
    w.svm.airdrop(&kp.pubkey(), 10 * SOL).unwrap();
    let cm = pid();
    w.svm.set_account(cm, prog_acct(w.prog, 112)).unwrap();
    let salt = [n.wrapping_mul(31).wrapping_add(7); 32];
    let c = commitment(side, &salt, &w.market, &kp.pubkey());
    commit_raw(w, &kp, cm, c).expect("commit");
    Bet { kp, cm, side, salt }
}

fn reveal_with(w: &mut W, b: &Bet, side: u8, salt: [u8; 32], signer: &Keypair) -> Result<(), u32> {
    let mut d = vec![6u8, side];
    d.extend_from_slice(&salt);
    let ix = Instruction {
        program_id: w.prog,
        accounts: vec![
            AccountMeta::new(w.market, false),
            AccountMeta::new(b.cm, false),
            AccountMeta::new_readonly(signer.pubkey(), true),
        ],
        data: d,
    };
    send(w, ix, signer)
}

fn reveal(w: &mut W, b: &Bet) -> Result<(), u32> {
    reveal_with(w, b, b.side, b.salt, &b.kp)
}

fn settle(w: &mut W, price: Address, payer: &Keypair) -> Result<(), u32> {
    let ix = Instruction {
        program_id: w.prog,
        accounts: vec![AccountMeta::new(w.market, false), AccountMeta::new_readonly(price, false)],
        data: vec![2u8],
    };
    send(w, ix, payer)
}

fn claim(w: &mut W, b: &Bet) -> Result<(), u32> {
    let ix = Instruction {
        program_id: w.prog,
        accounts: vec![
            AccountMeta::new(w.market, false),
            AccountMeta::new(b.cm, false),
            AccountMeta::new(b.kp.pubkey(), true),
        ],
        data: vec![3u8],
    };
    send(w, ix, &b.kp)
}

fn put_price(w: &mut W, a: Account) -> Address {
    let k = pid();
    w.svm.set_account(k, a).unwrap();
    k
}

fn bal(w: &W, a: &Address) -> u64 {
    w.svm.get_account(a).map(|x| x.lamports).unwrap_or(0)
}

fn data(w: &W, a: &Address) -> Vec<u8> {
    w.svm.get_account(a).unwrap().data
}

/// payout received by claiming (adds back the 5000 lamport tx fee)
fn claim_payout(w: &mut W, b: &Bet) -> u64 {
    let before = bal(w, &b.kp.pubkey());
    claim(w, b).unwrap();
    (bal(w, &b.kp.pubkey()) + 5_000 - before) as u64
}

fn settle_yes(w: &mut W, payer: &Keypair) {
    let px = put_price(w, price_acct(recv(), 1, FEED, 101_00000000, 1_000000, -8, CLOSE + 5));
    settle(w, px, payer).unwrap();
}

#[test]
fn t1_happy_path_commit_reveal_settle_claim_pool_conserved() {
    let (mut w, payer) = new_private(STRIKE, CLOSE, WIN, RW);
    let a = place(&mut w, 1, 1);
    let b = place(&mut w, 1, 2);
    let c = place(&mut w, 2, 3);
    assert_eq!(bal(&w, &w.market), 3 * STAKE + 3_000_000);
    w.svm.warp_to_slot(CLOSE + 10);
    reveal(&mut w, &a).unwrap();
    reveal(&mut w, &b).unwrap();
    reveal(&mut w, &c).unwrap();
    settle_yes(&mut w, &payer);
    w.svm.warp_to_slot(CLOSE + RW + 1);
    // pool 3 SOL, YES side 2 SOL: A and B get 1.5 SOL each, C (loser) 0
    assert_eq!(claim_payout(&mut w, &a), 3 * STAKE / 2);
    assert_eq!(claim_payout(&mut w, &b), 3 * STAKE / 2);
    assert_eq!(claim_payout(&mut w, &c), 0);
    assert_eq!(bal(&w, &w.market), 3_000_000, "pool fully paid out, only the rent floor remains");
}

#[test]
fn t2_hidden_bet_leaves_no_side_or_salt_on_chain_before_reveal() {
    let (mut w, _payer) = new_private(STRIKE, CLOSE, WIN, RW);
    let a = place(&mut w, 1, 1);
    let b = place(&mut w, 2, 2);
    for x in [&a, &b] {
        let d = data(&w, &x.cm);
        assert_eq!(d[0], 0, "side byte is zero before reveal");
        assert_eq!(d[2], 0, "not revealed");
        assert!(!d.windows(32).any(|win| win == x.salt), "salt never stored");
        assert_eq!(u64::from_le_bytes(d[8..16].try_into().unwrap()), STAKE, "every bet looks identical: fixed stake");
    }
    let m = data(&w, &w.market);
    assert_eq!(&m[40..56], &[0u8; 16], "yes/no totals stay zero until reveals");
    assert_eq!(u64::from_le_bytes(m[120..128].try_into().unwrap()), 2, "only the number of commits is public");
    // the two commit accounts differ only in hash, nothing distinguishes sides
    assert_ne!(&data(&w, &a.cm)[80..112], &data(&w, &b.cm)[80..112]);
    // modes are not mixable
    let kp = Keypair::new();
    w.svm.airdrop(&kp.pubkey(), 10 * SOL).unwrap();
    let pos = pid();
    w.svm.set_account(pos, prog_acct(w.prog, 80)).unwrap();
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
    assert_eq!(send(&mut w, ix, &kp), Err(WRONG_MODE), "public bet (visible side) rejected on a private market");
}

#[test]
fn t3_early_reveal_rejected_before_close() {
    let (mut w, _payer) = new_private(STRIKE, CLOSE, WIN, RW);
    let a = place(&mut w, 1, 1);
    w.svm.warp_to_slot(CLOSE - 1);
    assert_eq!(reveal(&mut w, &a), Err(TOO_EARLY));
    // betting is closed from close_slot, reveal opens at the same slot
    w.svm.warp_to_slot(CLOSE);
    let kp = Keypair::new();
    w.svm.airdrop(&kp.pubkey(), 10 * SOL).unwrap();
    let cm = pid();
    w.svm.set_account(cm, prog_acct(w.prog, 112)).unwrap();
    assert_eq!(commit_raw(&mut w, &kp, cm, [9u8; 32]), Err(BETTING_CLOSED));
    reveal(&mut w, &a).unwrap();
}

#[test]
fn t4_wrong_salt_wrong_side_and_wrong_signer_rejected() {
    let (mut w, _payer) = new_private(STRIKE, CLOSE, WIN, RW);
    let a = place(&mut w, 1, 1);
    w.svm.warp_to_slot(CLOSE + 1);
    assert_eq!(reveal_with(&mut w, &a, 1, [0xAA; 32], &a.kp), Err(BAD_REVEAL), "wrong salt");
    assert_eq!(reveal_with(&mut w, &a, 2, a.salt, &a.kp), Err(BAD_REVEAL), "wrong side");
    let thief = Keypair::new();
    w.svm.airdrop(&thief.pubkey(), SOL).unwrap();
    assert_eq!(reveal_with(&mut w, &a, 1, a.salt, &thief), Err(NOT_OWNER), "someone else cannot reveal my bet");
    assert_eq!(data(&w, &a.cm)[2], 0, "still unrevealed");
    assert_eq!(&data(&w, &w.market)[40..56], &[0u8; 16]);
    reveal(&mut w, &a).unwrap();
}

#[test]
fn t5_double_reveal_double_claim_and_late_reveal_rejected() {
    let (mut w, payer) = new_private(STRIKE, CLOSE, WIN, RW);
    let a = place(&mut w, 1, 1);
    let b = place(&mut w, 2, 2);
    w.svm.warp_to_slot(CLOSE + 1);
    reveal(&mut w, &a).unwrap();
    assert_eq!(reveal(&mut w, &a), Err(ALREADY_REVEALED));
    settle_yes(&mut w, &payer);
    w.svm.warp_to_slot(CLOSE + RW + 1);
    assert_eq!(reveal(&mut w, &b), Err(REVEAL_CLOSED), "reveal window is over");
    claim_payout(&mut w, &a);
    assert_eq!(claim(&mut w, &a), Err(ALREADY_CLAIMED));
}

#[test]
fn t6_unrevealed_stake_is_forfeited_to_revealed_winners() {
    let (mut w, payer) = new_private(STRIKE, CLOSE, WIN, RW);
    let a = place(&mut w, 1, 1); // revealed winner
    let b = place(&mut w, 2, 2); // revealed loser
    let c = place(&mut w, 1, 3); // would have won but never reveals
    w.svm.warp_to_slot(CLOSE + 10);
    reveal(&mut w, &a).unwrap();
    reveal(&mut w, &b).unwrap();
    settle_yes(&mut w, &payer);
    w.svm.warp_to_slot(CLOSE + RW + 1);
    assert_eq!(claim_payout(&mut w, &a), 3 * STAKE, "winner takes the whole pool incl. forfeited stake");
    assert_eq!(claim_payout(&mut w, &c), 0, "never revealed: forfeited");
    assert_eq!(claim_payout(&mut w, &b), 0);
    assert_eq!(bal(&w, &w.market), 3_000_000);
}

#[test]
fn t7_claim_before_reveal_deadline_rejected_while_a_bet_is_unrevealed() {
    let (mut w, payer) = new_private(STRIKE, CLOSE, WIN, RW);
    let a = place(&mut w, 1, 1);
    let _silent = place(&mut w, 2, 2);
    w.svm.warp_to_slot(CLOSE + 5);
    reveal(&mut w, &a).unwrap();
    settle_yes(&mut w, &payer);
    assert_eq!(claim(&mut w, &a), Err(REVEAL_OPEN), "1/2 revealed: totals are not final yet");
    w.svm.warp_to_slot(CLOSE + RW); // deadline slot itself still allows reveals
    assert_eq!(claim(&mut w, &a), Err(REVEAL_OPEN));
    w.svm.warp_to_slot(CLOSE + RW + 1);
    assert_eq!(claim_payout(&mut w, &a), 2 * STAKE);
}

#[test]
fn t17_claim_opens_early_once_every_bet_is_revealed() {
    let (mut w, payer) = new_private(STRIKE, CLOSE, WIN, RW);
    let a = place(&mut w, 1, 1);
    let b = place(&mut w, 2, 2);
    w.svm.warp_to_slot(CLOSE + 5);
    reveal(&mut w, &a).unwrap();
    reveal(&mut w, &b).unwrap();
    assert_eq!(claim(&mut w, &a), Err(NOT_SETTLED), "all revealed but no price yet");
    settle_yes(&mut w, &payer);
    // 2/2 revealed: no need to wait for the reveal deadline
    assert_eq!(claim_payout(&mut w, &a), 2 * STAKE);
    assert_eq!(claim_payout(&mut w, &b), 0);
    assert_eq!(bal(&w, &w.market), 3_000_000);
}

#[test]
fn t8_settle_still_rejects_wrong_feed_stale_price_and_low_confidence() {
    let (mut w, payer) = new_private(STRIKE, CLOSE, WIN, RW);
    let _a = place(&mut w, 1, 1);
    w.svm.warp_to_slot(CLOSE + 10);
    let wrong = put_price(&mut w, price_acct(recv(), 1, [9u8; 32], 101_00000000, 1_000000, -8, CLOSE + 5));
    assert_eq!(settle(&mut w, wrong, &payer), Err(BAD_FEED));
    let stale = put_price(&mut w, price_acct(recv(), 1, FEED, 101_00000000, 1_000000, -8, CLOSE - 1));
    assert_eq!(settle(&mut w, stale, &payer), Err(OUTSIDE_WINDOW));
    let noisy = put_price(&mut w, price_acct(recv(), 1, FEED, 100_00000000, 50_00000000, -8, CLOSE + 5));
    assert_eq!(settle(&mut w, noisy, &payer), Err(LOW_CONF));
    let fake = put_price(&mut w, price_acct(Address::new_unique(), 1, FEED, 101_00000000, 1_000000, -8, CLOSE + 5));
    assert_eq!(settle(&mut w, fake, &payer), Err(BAD_ORACLE_OWNER));
    // settle works while reveals are pending (it never reads them)
    settle_yes(&mut w, &payer);
}

#[test]
fn t9_oracle_never_settles_everyone_is_refunded_even_unrevealed() {
    let (mut w, _payer) = new_private(STRIKE, CLOSE, WIN, RW);
    let a = place(&mut w, 1, 1);
    let b = place(&mut w, 2, 2); // never reveals
    w.svm.warp_to_slot(CLOSE + 10);
    reveal(&mut w, &a).unwrap();
    w.svm.warp_to_slot(CLOSE + RW + 1);
    assert_eq!(claim(&mut w, &a), Err(NOT_SETTLED), "still inside the settle window");
    w.svm.warp_to_slot(CLOSE + WIN + 1);
    assert_eq!(claim_payout(&mut w, &a), STAKE);
    assert_eq!(claim_payout(&mut w, &b), STAKE);
    assert_eq!(bal(&w, &w.market), 3_000_000);
}

#[test]
fn t10_nobody_revealed_the_winning_side_refunds_everyone() {
    let (mut w, payer) = new_private(STRIKE, CLOSE, WIN, RW);
    let a = place(&mut w, 1, 1); // YES wins but never reveals
    let b = place(&mut w, 2, 2);
    w.svm.warp_to_slot(CLOSE + 10);
    reveal(&mut w, &b).unwrap();
    settle_yes(&mut w, &payer);
    w.svm.warp_to_slot(CLOSE + RW + 1);
    assert_eq!(claim_payout(&mut w, &a), STAKE);
    assert_eq!(claim_payout(&mut w, &b), STAKE);
}

#[test]
fn t11_commit_rejected_on_public_market() {
    let (mut w, _p) = new_world_public();
    let kp = Keypair::new();
    w.svm.airdrop(&kp.pubkey(), 10 * SOL).unwrap();
    let cm = pid();
    w.svm.set_account(cm, prog_acct(w.prog, 112)).unwrap();
    assert_eq!(commit_raw(&mut w, &kp, cm, [1u8; 32]), Err(WRONG_MODE));
}

#[test]
fn t12_commit_rejected_at_close_slot_and_nothing_is_charged() {
    let (mut w, _p) = new_private(STRIKE, CLOSE, WIN, RW);
    let kp = Keypair::new();
    w.svm.airdrop(&kp.pubkey(), 10 * SOL).unwrap();
    let cm = pid();
    w.svm.set_account(cm, prog_acct(w.prog, 112)).unwrap();
    let c = commitment(1, &[9u8; 32], &w.market, &kp.pubkey());
    w.svm.warp_to_slot(CLOSE); // betting is closed AT close_slot
    let before = bal(&w, &w.market);
    assert_eq!(commit_raw(&mut w, &kp, cm, c), Err(BETTING_CLOSED));
    let mk = w.market;
    assert_eq!(bal(&w, &mk), before, "no stake moved");
    assert!(data(&w, &cm).iter().all(|b| *b == 0), "commit account untouched");
}

#[test]
fn t13_cannot_overwrite_an_existing_commit_account() {
    let (mut w, _p) = new_private(STRIKE, CLOSE, WIN, RW);
    let a = place(&mut w, 1, 1);
    let before_commit = data(&w, &a.cm);
    let before_market = data(&w, &w.market);
    let mallory = Keypair::new();
    w.svm.airdrop(&mallory.pubkey(), 10 * SOL).unwrap();
    let c = commitment(2, &[3u8; 32], &w.market, &mallory.pubkey());
    assert_eq!(commit_raw(&mut w, &mallory, a.cm, c), Err(ALREADY_INIT));
    assert_eq!(data(&w, &a.cm), before_commit, "victim commit intact");
    assert_eq!(data(&w, &w.market), before_market, "market counters intact");
}

#[test]
fn t14_reveal_side_must_be_1_or_2_even_with_a_matching_hash() {
    let (mut w, _p) = new_private(STRIKE, CLOSE, WIN, RW);
    let kp = Keypair::new();
    w.svm.airdrop(&kp.pubkey(), 10 * SOL).unwrap();
    let cm = pid();
    w.svm.set_account(cm, prog_acct(w.prog, 112)).unwrap();
    let salt = [5u8; 32];
    let c3 = commitment(3, &salt, &w.market, &kp.pubkey());
    commit_raw(&mut w, &kp, cm, c3).unwrap();
    let b = Bet { kp, cm, side: 3, salt };
    w.svm.warp_to_slot(CLOSE + 1);
    assert_eq!(reveal(&mut w, &b), Err(BAD_DATA));
    assert_eq!(rd(&data(&w, &w.market), 40), 0, "yes_total unchanged");
    assert_eq!(rd(&data(&w, &w.market), 48), 0, "no_total unchanged");
}

#[test]
fn t15_commit_account_must_be_program_owned() {
    let (mut w, _p) = new_private(STRIKE, CLOSE, WIN, RW);
    let kp = Keypair::new();
    w.svm.airdrop(&kp.pubkey(), 10 * SOL).unwrap();
    let cm = pid();
    let mut acct = prog_acct(w.prog, 112);
    acct.owner = Address::default(); // system-owned, not ours
    w.svm.set_account(cm, acct).unwrap();
    let c = commitment(1, &[1u8; 32], &w.market, &kp.pubkey());
    assert_eq!(commit_raw(&mut w, &kp, cm, c), Err(BAD_ACCOUNT));
}

#[test]
fn t16_copying_someone_elses_commitment_hash_gains_nothing() {
    let (mut w, payer) = new_private(STRIKE, CLOSE, WIN, RW);
    let victim = place(&mut w, 1, 1);
    // the attacker sees the victim's hash on chain and commits the very same bytes
    let stolen: [u8; 32] = data(&w, &victim.cm)[80..112].try_into().unwrap();
    let mallory = Keypair::new();
    w.svm.airdrop(&mallory.pubkey(), 10 * SOL).unwrap();
    let mcm = pid();
    w.svm.set_account(mcm, prog_acct(w.prog, 112)).unwrap();
    commit_raw(&mut w, &mallory, mcm, stolen).unwrap(); // accepted: a hash is just bytes
    let m = Bet { kp: mallory, cm: mcm, side: 1, salt: victim.salt };
    w.svm.warp_to_slot(CLOSE + 1);
    reveal(&mut w, &victim).unwrap();
    // even after the victim published side+salt, the hash is bound to the victim's wallet
    assert_eq!(reveal(&mut w, &m), Err(BAD_REVEAL));
    settle_yes(&mut w, &payer);
    w.svm.warp_to_slot(CLOSE + RW + 1);
    // victim is the only revealed winner and takes the whole pool (own stake + forfeited copy-stake)
    assert_eq!(claim_payout(&mut w, &victim), 2 * STAKE);
    assert_eq!(claim_payout(&mut w, &m), 0, "copier forfeited");
}

fn rd(d: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(d[o..o + 8].try_into().unwrap())
}

fn new_world_public() -> (W, Keypair) {
    let mut svm = LiteSVM::new().with_sigverify(false);
    let prog = pid();
    svm.add_program_from_file(prog, so()).unwrap();
    let market = pid();
    svm.set_account(market, prog_acct(prog, 128)).unwrap();
    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 100 * SOL).unwrap();
    let mut w = W { svm, prog, market, receiver: recv() };
    let mut d = vec![0u8];
    d.extend_from_slice(&FEED);
    d.extend_from_slice(&STRIKE.to_le_bytes());
    d.extend_from_slice(&(-8i32).to_le_bytes());
    d.extend_from_slice(&CLOSE.to_le_bytes());
    d.extend_from_slice(&WIN.to_le_bytes());
    let ix = Instruction { program_id: w.prog, accounts: vec![AccountMeta::new(w.market, false)], data: d };
    send(&mut w, ix, &payer).unwrap();
    (w, payer)
}
