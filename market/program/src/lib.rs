//! Pyth-settled binary market (devnet demo). Pinocchio, no admin key.
//! Question: "will the Pyth price of FEED be >= STRIKE at close_slot?"
//! - Escrow is native SOL held in the market account itself.
//! - settle() is permissionless: it reads a Pyth PriceUpdateV2 account, checks owner,
//!   verification level, feed id, confidence, and that the price was posted inside
//!   [close_slot, close_slot + settle_window]. No signer decides the outcome.
//! - If nobody settles by close_slot + settle_window, or the winning side is empty,
//!   everyone gets a refund of their stake.
//!
//! PRIVATE mode (see docs/PRIVACY_DESIGN.md): create_private_market + commit + reveal.
//! A bettor pays one fixed stake with only sha256(side || salt || market || bettor) on chain.
//! The side is revealed in [close_slot, close_slot + reveal_window]; settle() never reads reveals.
#![no_std]

use pinocchio::{
    default_allocator, nostd_panic_handler, program_entrypoint, error::ProgramError, sysvars::clock::Clock, sysvars::Sysvar, AccountView, Address,
    ProgramResult,
};
use pinocchio_system::instructions::Transfer;

program_entrypoint!(process_instruction);
default_allocator!();
nostd_panic_handler!();

/// Pyth Solana Receiver program (owner of PriceUpdateV2 accounts): rec5EKMGg6MxZYaMdyBfgwp4d5rB9T1VQH5pJv5LtFJ
pub const PYTH_RECEIVER: Address =
    Address::from_str_const("rec5EKMGg6MxZYaMdyBfgwp4d5rB9T1VQH5pJv5LtFJ");
/// "Pyth Core Compatible" receiver (same interface, docs.pyth.network/pro/contract-addresses): rec2HHDDnjLfj4kE7VyEtFA1HPGQLK33259532cRyHp
pub const PYTH_RECEIVER_COMPAT: Address =
    Address::from_str_const("rec2HHDDnjLfj4kE7VyEtFA1HPGQLK33259532cRyHp");

pub const MARKET_LEN: usize = 128;
pub const POSITION_LEN: usize = 80;
pub const COMMIT_LEN: usize = 112;
pub const MAX_CONF_BPS: u64 = 100; // confidence must be <= 1% of price

// Market layout
// 0 status(1) 1 outcome(1) 2..8 pad | 8 close_slot u64 | 16 settle_window u64
// 24 strike i64 | 32 expo i32 +4 pad | 40 yes_total u64 | 48 no_total u64 | 56 feed_id[32]
// 88 settled_price i64 | 96 settled_slot u64 | 104 stake u64 | 112 reveal_window u64 | 120 commit_count u64
// (private markets only; m[2] = 1 marks a private market. Public markets leave 104..128 zero.)
// Commit account (len 112): 0 side (0 until revealed) | 1 claimed | 2 revealed | 8 stake u64
// 16 market[32] | 48 bettor[32] | 80 commitment[32]
const ST_UNINIT: u8 = 0;
const ST_OPEN: u8 = 1;
const ST_SETTLED: u8 = 2;
const OUT_NONE: u8 = 0;
const OUT_YES: u8 = 1;
const OUT_NO: u8 = 2;
const OUT_REFUND: u8 = 3;

#[repr(u32)]
pub enum E {
    BadData = 6000,
    BadAccount,
    AlreadyInit,
    NotOpen,
    BettingClosed,
    TooEarly,
    BadOracleOwner,
    BadFeed,
    NotFullyVerified,
    LowConfidence,
    PriceOutsideWindow,
    NotSettled,
    AlreadyClaimed,
    NotOwner,
    WrongMarket,
    ZeroAmount,
    BadExponent,
    AlreadySettled,
    WrongMode,
    BadReveal,
    RevealClosed,
    AlreadyRevealed,
    RevealOpen,
}
impl From<E> for ProgramError {
    fn from(e: E) -> Self {
        ProgramError::Custom(e as u32)
    }
}

fn rd_u64(d: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(d[o..o + 8].try_into().unwrap())
}
fn rd_i64(d: &[u8], o: usize) -> i64 {
    i64::from_le_bytes(d[o..o + 8].try_into().unwrap())
}
fn rd_i32(d: &[u8], o: usize) -> i32 {
    i32::from_le_bytes(d[o..o + 4].try_into().unwrap())
}

pub fn process_instruction(
    program_id: &Address,
    accounts: &mut [AccountView],
    data: &[u8],
) -> ProgramResult {
    let (tag, rest) = data.split_first().ok_or(E::BadData)?;
    match tag {
        0 => create_market(program_id, accounts, rest),
        1 => bet(program_id, accounts, rest),
        2 => settle(program_id, accounts),
        3 => claim(program_id, accounts),
        4 => create_private_market(program_id, accounts, rest),
        5 => commit(program_id, accounts, rest),
        6 => reveal(program_id, accounts, rest),
        _ => Err(E::BadData.into()),
    }
}

/// accounts: [market (writable, program-owned, zeroed, len 128)]
/// data: feed_id[32] strike i64 expo i32 close_slot u64 settle_window u64
fn create_market(pid: &Address, accounts: &mut [AccountView], d: &[u8]) -> ProgramResult {
    let [market] = accounts else {
        return Err(E::BadAccount.into());
    };
    if d.len() != 32 + 8 + 4 + 8 + 8 {
        return Err(E::BadData.into());
    }
    if !market.owned_by(pid) || !market.is_writable() || market.data_len() != MARKET_LEN {
        return Err(E::BadAccount.into());
    }
    let clock = Clock::get()?;
    let close_slot = rd_u64(d, 44);
    let window = rd_u64(d, 52);
    if close_slot <= clock.slot || window == 0 {
        return Err(E::BadData.into());
    }
    let mut m = market.try_borrow_mut()?;
    if m.iter().any(|b| *b != 0) {
        return Err(E::AlreadyInit.into());
    }
    m[0] = ST_OPEN;
    m[8..16].copy_from_slice(&d[44..52]);
    m[16..24].copy_from_slice(&d[52..60]);
    m[24..32].copy_from_slice(&d[32..40]);
    m[32..36].copy_from_slice(&d[40..44]);
    m[56..88].copy_from_slice(&d[0..32]);
    Ok(())
}

/// accounts: [market (w), position (w, program-owned, zeroed, len 80), bettor (signer, w), system]
/// data: side u8 (1 yes, 2 no) amount u64
fn bet(pid: &Address, accounts: &mut [AccountView], d: &[u8]) -> ProgramResult {
    let [market, position, bettor, _system] = accounts else {
        return Err(E::BadAccount.into());
    };
    if d.len() != 9 {
        return Err(E::BadData.into());
    }
    let side = d[0];
    let amount = rd_u64(d, 1);
    if side != 1 && side != 2 {
        return Err(E::BadData.into());
    }
    if amount == 0 {
        return Err(E::ZeroAmount.into());
    }
    if !market.owned_by(pid) || !market.is_writable() || market.data_len() != MARKET_LEN {
        return Err(E::BadAccount.into());
    }
    if !position.owned_by(pid) || !position.is_writable() || position.data_len() != POSITION_LEN {
        return Err(E::BadAccount.into());
    }
    if !bettor.is_signer() || !bettor.is_writable() {
        return Err(E::BadAccount.into());
    }
    let clock = Clock::get()?;
    let market_addr = *market.address();
    {
        let mut m = market.try_borrow_mut()?;
        if m[0] != ST_OPEN {
            return Err(E::NotOpen.into());
        }
        if m[2] != 0 {
            return Err(E::WrongMode.into()); // private markets only take commits
        }
        if clock.slot >= rd_u64(&m, 8) {
            return Err(E::BettingClosed.into());
        }
        let off = if side == 1 { 40 } else { 48 };
        let t = rd_u64(&m, off).checked_add(amount).ok_or(E::BadData)?;
        m[off..off + 8].copy_from_slice(&t.to_le_bytes());
        let mut p = position.try_borrow_mut()?;
        if p.iter().any(|b| *b != 0) {
            return Err(E::AlreadyInit.into());
        }
        p[0] = side;
        p[8..16].copy_from_slice(&amount.to_le_bytes());
        p[16..48].copy_from_slice(market_addr.as_ref());
        p[48..80].copy_from_slice(bettor.address().as_ref());
    }
    Transfer {
        from: bettor,
        to: market,
        lamports: amount,
    }
    .invoke()
}

/// accounts: [market (w), pyth price update account]
/// PriceUpdateV2 layout (borsh, verified against a real devnet account, see fixtures/):
/// 0..8 disc, 8..40 write_authority, 40 verification level (1 = Full, 1 byte), then
/// 41..73 feed_id, 73 price i64, 81 conf u64, 89 expo i32, 93 publish_time i64,
/// 101 prev_publish_time, 109 ema_price, 117 ema_conf, 125 posted_slot u64. Account len 134.
fn settle(pid: &Address, accounts: &mut [AccountView]) -> ProgramResult {
    let [market, price] = accounts else {
        return Err(E::BadAccount.into());
    };
    if !market.owned_by(pid) || !market.is_writable() || market.data_len() != MARKET_LEN {
        return Err(E::BadAccount.into());
    }
    if !price.owned_by(&PYTH_RECEIVER) && !price.owned_by(&PYTH_RECEIVER_COMPAT) {
        return Err(E::BadOracleOwner.into());
    }
    let clock = Clock::get()?;
    let p = price.try_borrow()?;
    if p.len() < 134 {
        return Err(E::BadOracleOwner.into());
    }
    if p[40] != 1 {
        return Err(E::NotFullyVerified.into());
    }
    let mut m = market.try_borrow_mut()?;
    if m[0] == ST_SETTLED {
        return Err(E::AlreadySettled.into());
    }
    if m[0] != ST_OPEN {
        return Err(E::NotOpen.into());
    }
    let close = rd_u64(&m, 8);
    let window = rd_u64(&m, 16);
    if clock.slot < close {
        return Err(E::TooEarly.into());
    }
    if p[41..73] != m[56..88] {
        return Err(E::BadFeed.into());
    }
    let px = rd_i64(&p, 73);
    let conf = rd_u64(&p, 81);
    let expo = rd_i32(&p, 89);
    let posted = rd_u64(&p, 125);
    if expo != rd_i32(&m, 32) {
        return Err(E::BadExponent.into());
    }
    // The price must have been posted inside the settlement window after close.
    if posted < close || posted > close.saturating_add(window) {
        return Err(E::PriceOutsideWindow.into());
    }
    if px <= 0 || (conf as u128) * 10_000 > (px as u128) * (MAX_CONF_BPS as u128) {
        return Err(E::LowConfidence.into());
    }
    let strike = rd_i64(&m, 24);
    let yes = rd_u64(&m, 40);
    let no = rd_u64(&m, 48);
    let outcome = if px >= strike { OUT_YES } else { OUT_NO };
    // Empty winning side: nobody to pay, refund everyone.
    // Private markets: reveals may still be pending, so totals are not final. Decided at claim.
    let outcome = if m[2] != 0 {
        outcome
    } else {
        match outcome {
            OUT_YES if yes == 0 => OUT_REFUND,
            OUT_NO if no == 0 => OUT_REFUND,
            o => o,
        }
    };
    m[0] = ST_SETTLED;
    m[1] = outcome;
    m[88..96].copy_from_slice(&px.to_le_bytes());
    m[96..104].copy_from_slice(&clock.slot.to_le_bytes());
    Ok(())
}

/// accounts: [market (w), position (w), owner (signer, w)]
/// Pays winners pro rata, or refunds if refund outcome, or if unsettled past close+window.
fn claim(pid: &Address, accounts: &mut [AccountView]) -> ProgramResult {
    let [market, position, owner] = accounts else {
        return Err(E::BadAccount.into());
    };
    if !market.owned_by(pid) || !market.is_writable() || market.data_len() != MARKET_LEN {
        return Err(E::BadAccount.into());
    }
    if market.try_borrow()?[2] != 0 {
        return claim_private(pid, market, position, owner);
    }
    if !position.owned_by(pid) || !position.is_writable() || position.data_len() != POSITION_LEN {
        return Err(E::BadAccount.into());
    }
    if !owner.is_signer() || !owner.is_writable() {
        return Err(E::BadAccount.into());
    }
    let clock = Clock::get()?;
    let market_addr = *market.address();
    let payout;
    {
        let m = market.try_borrow()?;
        let mut p = position.try_borrow_mut()?;
        if p[0] == 0 {
            return Err(E::WrongMarket.into());
        }
        if p[16..48] != *market_addr.as_ref() {
            return Err(E::WrongMarket.into());
        }
        if p[48..80] != *owner.address().as_ref() {
            return Err(E::NotOwner.into());
        }
        if p[1] != 0 {
            return Err(E::AlreadyClaimed.into());
        }
        let side = p[0];
        let amount = rd_u64(&p, 8);
        let yes = rd_u64(&m, 40);
        let no = rd_u64(&m, 48);
        let close = rd_u64(&m, 8);
        let window = rd_u64(&m, 16);
        let outcome = if m[0] == ST_SETTLED {
            m[1]
        } else if m[0] == ST_OPEN && clock.slot > close.saturating_add(window) {
            OUT_REFUND // oracle never settled in the window: refund path
        } else {
            return Err(E::NotSettled.into());
        };
        payout = match outcome {
            OUT_REFUND => amount,
            OUT_YES | OUT_NO => {
                if (outcome == OUT_YES) != (side == 1) {
                    0
                } else {
                    let win_total = if outcome == OUT_YES { yes } else { no };
                    let pool = yes + no;
                    ((amount as u128) * (pool as u128) / (win_total as u128)) as u64
                }
            }
            _ => return Err(E::NotSettled.into()),
        };
        p[1] = 1; // claimed
    }
    if payout > 0 {
        let mut mk = *market;
        let mut ow = *owner;
        let ml = mk.lamports();
        mk.set_lamports(ml.checked_sub(payout).ok_or(E::BadData)?);
        ow.set_lamports(ow.lamports().checked_add(payout).ok_or(E::BadData)?);
    }
    Ok(())
}

fn sha256(parts: &[&[u8]], out: &mut [u8; 32]) {
    #[cfg(target_os = "solana")]
    {
        // sol_sha256 takes an array of (ptr, len) slices
        let mut vals = [(0u64, 0u64); 4];
        for (i, p) in parts.iter().enumerate() {
            vals[i] = (p.as_ptr() as u64, p.len() as u64);
        }
        unsafe {
            pinocchio::syscalls::sol_sha256(vals.as_ptr() as *const u8, parts.len() as u64, out.as_mut_ptr());
        }
    }
    #[cfg(not(target_os = "solana"))]
    {
        let _ = (parts, out);
        unimplemented!("sha256 only on SBF");
    }
}

/// accounts: [market (w, program-owned, zeroed, len 128)]
/// data: feed_id[32] strike i64 expo i32 close_slot u64 settle_window u64 stake u64 reveal_window u64
fn create_private_market(pid: &Address, accounts: &mut [AccountView], d: &[u8]) -> ProgramResult {
    if d.len() != 32 + 8 + 4 + 8 + 8 + 8 + 8 {
        return Err(E::BadData.into());
    }
    let stake = rd_u64(d, 60);
    let reveal_window = rd_u64(d, 68);
    if stake == 0 || reveal_window == 0 {
        return Err(E::BadData.into());
    }
    create_market(pid, accounts, &d[..60])?;
    let mut m = accounts[0].try_borrow_mut()?;
    m[2] = 1;
    m[104..112].copy_from_slice(&stake.to_le_bytes());
    m[112..120].copy_from_slice(&reveal_window.to_le_bytes());
    Ok(())
}

/// accounts: [market (w), commit (w, program-owned, zeroed, len 112), bettor (signer, w), system]
/// data: commitment[32] = sha256(side u8 || salt[32] || market || bettor). Pays the fixed stake.
fn commit(pid: &Address, accounts: &mut [AccountView], d: &[u8]) -> ProgramResult {
    let [market, cm, bettor, _system] = accounts else {
        return Err(E::BadAccount.into());
    };
    if d.len() != 32 {
        return Err(E::BadData.into());
    }
    if !market.owned_by(pid) || !market.is_writable() || market.data_len() != MARKET_LEN {
        return Err(E::BadAccount.into());
    }
    if !cm.owned_by(pid) || !cm.is_writable() || cm.data_len() != COMMIT_LEN {
        return Err(E::BadAccount.into());
    }
    if !bettor.is_signer() || !bettor.is_writable() {
        return Err(E::BadAccount.into());
    }
    let clock = Clock::get()?;
    let market_addr = *market.address();
    let stake;
    {
        let mut m = market.try_borrow_mut()?;
        if m[2] == 0 {
            return Err(E::WrongMode.into());
        }
        if m[0] != ST_OPEN {
            return Err(E::NotOpen.into());
        }
        if clock.slot >= rd_u64(&m, 8) {
            return Err(E::BettingClosed.into());
        }
        stake = rd_u64(&m, 104);
        let n = rd_u64(&m, 120).checked_add(1).ok_or(E::BadData)?;
        m[120..128].copy_from_slice(&n.to_le_bytes());
        let mut c = cm.try_borrow_mut()?;
        if c.iter().any(|b| *b != 0) {
            return Err(E::AlreadyInit.into());
        }
        // side stays 0 on chain until reveal
        c[8..16].copy_from_slice(&stake.to_le_bytes());
        c[16..48].copy_from_slice(market_addr.as_ref());
        c[48..80].copy_from_slice(bettor.address().as_ref());
        c[80..112].copy_from_slice(d);
    }
    Transfer { from: bettor, to: market, lamports: stake }.invoke()
}

/// accounts: [market (w), commit (w), bettor (signer)]
/// data: side u8 (1 yes, 2 no) salt[32]. Allowed in [close_slot, close_slot + reveal_window].
fn reveal(pid: &Address, accounts: &mut [AccountView], d: &[u8]) -> ProgramResult {
    let [market, cm, bettor] = accounts else {
        return Err(E::BadAccount.into());
    };
    if d.len() != 33 {
        return Err(E::BadData.into());
    }
    let side = d[0];
    if side != 1 && side != 2 {
        return Err(E::BadData.into());
    }
    if !market.owned_by(pid) || !market.is_writable() || market.data_len() != MARKET_LEN {
        return Err(E::BadAccount.into());
    }
    if !cm.owned_by(pid) || !cm.is_writable() || cm.data_len() != COMMIT_LEN {
        return Err(E::BadAccount.into());
    }
    if !bettor.is_signer() {
        return Err(E::BadAccount.into());
    }
    let clock = Clock::get()?;
    let market_addr = *market.address();
    let mut m = market.try_borrow_mut()?;
    if m[2] == 0 {
        return Err(E::WrongMode.into());
    }
    let close = rd_u64(&m, 8);
    if clock.slot < close {
        return Err(E::TooEarly.into());
    }
    if clock.slot > close.saturating_add(rd_u64(&m, 112)) {
        return Err(E::RevealClosed.into());
    }
    let mut c = cm.try_borrow_mut()?;
    if c[16..48] != *market_addr.as_ref() {
        return Err(E::WrongMarket.into());
    }
    if c[48..80] != *bettor.address().as_ref() {
        return Err(E::NotOwner.into());
    }
    if c[2] != 0 {
        return Err(E::AlreadyRevealed.into());
    }
    let mut h = [0u8; 32];
    sha256(&[&[side], &d[1..33], market_addr.as_ref(), bettor.address().as_ref()], &mut h);
    if h != c[80..112] {
        return Err(E::BadReveal.into());
    }
    c[0] = side;
    c[2] = 1;
    let off = if side == 1 { 40 } else { 48 };
    let t = rd_u64(&m, off).checked_add(rd_u64(&c, 8)).ok_or(E::BadData)?;
    m[off..off + 8].copy_from_slice(&t.to_le_bytes());
    Ok(())
}

/// accounts: [market (w), commit (w), owner (signer, w)]
/// Allowed once reveals are final (slot > close + reveal_window). Revealed winners split the whole
/// pool (including unrevealed stakes) pro rata. Unrevealed stakes are forfeited, unless the oracle
/// never settled or nobody revealed the winning side: then every commit is refunded.
fn claim_private(pid: &Address, market: &mut AccountView, cm: &mut AccountView, owner: &mut AccountView) -> ProgramResult {
    if !cm.owned_by(pid) || !cm.is_writable() || cm.data_len() != COMMIT_LEN {
        return Err(E::BadAccount.into());
    }
    if !owner.is_signer() || !owner.is_writable() {
        return Err(E::BadAccount.into());
    }
    let clock = Clock::get()?;
    let market_addr = *market.address();
    let payout;
    {
        let m = market.try_borrow()?;
        let mut c = cm.try_borrow_mut()?;
        if c[16..48] != *market_addr.as_ref() {
            return Err(E::WrongMarket.into());
        }
        if c[48..80] != *owner.address().as_ref() {
            return Err(E::NotOwner.into());
        }
        if c[1] != 0 {
            return Err(E::AlreadyClaimed.into());
        }
        let close = rd_u64(&m, 8);
        let window = rd_u64(&m, 16);
        let stake = rd_u64(&c, 8);
        let yes = rd_u64(&m, 40);
        let no = rd_u64(&m, 48);
        let pool = (rd_u64(&m, 120) as u128) * (stake as u128);
        // Claims open at the reveal deadline, or earlier once every bet is revealed:
        // no bet can be added after close, so the totals can no longer change.
        let all_revealed = (yes as u128) + (no as u128) == pool;
        if !all_revealed && clock.slot <= close.saturating_add(rd_u64(&m, 112)) {
            return Err(E::RevealOpen.into());
        }
        let outcome = if m[0] == ST_SETTLED {
            m[1]
        } else if m[0] == ST_OPEN && clock.slot > close.saturating_add(window) {
            OUT_REFUND
        } else {
            return Err(E::NotSettled.into());
        };
        let win_total = if outcome == OUT_YES { yes } else { no };
        payout = match outcome {
            OUT_REFUND => stake,
            OUT_YES | OUT_NO => {
                if win_total == 0 {
                    stake // nobody revealed the winning side: refund everyone
                } else if c[2] == 0 || (outcome == OUT_YES) != (c[0] == 1) {
                    0
                } else {
                    ((stake as u128) * pool / (win_total as u128)) as u64
                }
            }
            _ => return Err(E::NotSettled.into()),
        };
        c[1] = 1;
    }
    if payout > 0 {
        let ml = market.lamports();
        market.set_lamports(ml.checked_sub(payout).ok_or(E::BadData)?);
        owner.set_lamports(owner.lamports().checked_add(payout).ok_or(E::BadData)?);
    }
    Ok(())
}

#[allow(dead_code)]
const _: u8 = ST_UNINIT + OUT_NONE;
