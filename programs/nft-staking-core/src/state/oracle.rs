use anchor_lang::prelude::*;
use mpl_core::types::{OracleValidation, ValidationResultsOffset};

#[account]
pub struct TransferOracle {
    pub validation: OracleValidation,
    pub bump: u8,
    pub vault_bump: u8,
    pub last_updated_hour: u8,
}

impl TransferOracle {
    // Discriminator (8) + OracleValidation (5 bytes: 1 tag + 4 lifecycle results) + bump (1) + vault_bump (1) + last_updated_hour (1)
    pub const INIT_SPACE: usize = 8 + 16;
}

pub fn get_validation_offset() -> ValidationResultsOffset {
    // 8-byte Anchor discriminator precedes the validation field
    ValidationResultsOffset::Anchor
}



