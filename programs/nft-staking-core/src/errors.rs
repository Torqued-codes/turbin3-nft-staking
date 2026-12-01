use anchor_lang::error_code;

#[error_code]
pub enum StakingError {
    #[msg("NFT owner key mismatch")]
    InvalidOwner,
    #[msg("Invalid update authority")]
    InvalidAuthority,
    #[msg("NFT already staked")]
    AlreadyStaked,
    #[msg("NFT not staked")]
    NotStaked,
    #[msg("Invalid timestamp value")]
    InvalidTimestamp,
    #[msg("NFT freeze period not elapsed")]
    FreezePeriodNotElapsed,
    #[msg("Overflow")]
    Overflow,
    #[msg("Underflow")]
    Underflow,
    #[msg("No rewards accumulated to claim yet")]
    NoRewardsToClaim,
    #[msg("Invalid collection total_staked attribute")]
    InvalidCollectionStats,
    #[msg("Transfers are restricted outside allowed UTC hours (9AM - 5PM UTC)")]
    TransferOutsideAllowedHours,
    #[msg("Insufficient vault balance for crank reward")]
    InsufficientVaultBalance,
}