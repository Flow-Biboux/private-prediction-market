//! Pyth-settled binary market (devnet demo). Pinocchio, no admin key.
//! Question: "will the Pyth price of FEED be >= STRIKE at close_slot?"
//! - Escrow is native SOL held in the market account itself.
//! - settle() is permissionless: it reads a Pyth PriceUpdateV2 account, checks owner,
//!   verification level, feed id, confidence, and that the price was posted inside
//!   [close_slot, close_slot + settle_window]. No signer decides the outcome.
//! - If nobody settles by close_slot + settle_window, or the winning side is empty,
//!   everyone gets a refund of their stake.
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
pub const MAX_CONF_BPS: u64 = 100; // confidence must be <= 1% of price

// Market layout
// 0 status(1) 1 outcome(1) 2..8 pad | 8 close_slot u64 | 16 settle_window u64
// 24 strike i64 | 32 expo i32 +4 pad | 40 yes_total u64 | 48 no_total u64 | 56 feed_id[32]
// 88 settled_price i64 | 96 settled_slot u64 | 104 creator[..] not stored (no authority)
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
    let outcome = match outcome {
        OUT_YES if yes == 0 => OUT_REFUND,
        OUT_NO if no == 0 => OUT_REFUND,
        o => o,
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

#[allow(dead_code)]
const _: u8 = ST_UNINIT + OUT_NONE;
