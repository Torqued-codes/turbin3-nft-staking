use anchor_lang::{
    prelude::*,
    system_program::{transfer, Transfer},
};
use mpl_core::{
    instructions::TransferV1CpiBuilder,
    types::{ExternalValidationResult, OracleValidation},
    ID as MPL_CORE_ID,
};
use crate::{errors::StakingError, state::TransferOracle};

const OPEN_HOUR_UTC: u8 = 9;   // 9:00 AM UTC
const CLOSE_HOUR_UTC: u8 = 17; // 5:00 PM UTC
const CRANK_REWARD_LAMPORTS: u64 = 10_000_000; // 0.01 SOL boundary crank reward

fn current_utc_hour_and_minute(unix_timestamp: i64) -> (u8, u8) {
    let seconds_in_day = ((unix_timestamp % 86400) + 86400) % 86400;
    let hour = (seconds_in_day / 3600) as u8;
    let minute = ((seconds_in_day % 3600) / 60) as u8;
    (hour, minute)
}

fn compute_validation(hour: u8) -> OracleValidation {
    let transfer_status = if (OPEN_HOUR_UTC..CLOSE_HOUR_UTC).contains(&hour) {
        ExternalValidationResult::Approved
    } else {
        ExternalValidationResult::Rejected
    };

    OracleValidation::V1 {
        create: ExternalValidationResult::Pass,
        transfer: transfer_status,
        burn: ExternalValidationResult::Pass,
        update: ExternalValidationResult::Pass,
    }
}

#[derive(Accounts)]
pub struct InitOracle<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,
    #[account(
        init,
        payer = payer,
        space = TransferOracle::INIT_SPACE,
        seeds = [b"oracle"],
        bump
    )]
    pub oracle: Account<'info, TransferOracle>,
    /// CHECK: Lamport vault PDA for crank rewards
    #[account(
        mut,
        seeds = [b"oracle_vault"],
        bump
    )]
    pub oracle_vault: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

impl<'info> InitOracle<'info> {
    pub fn init_oracle(&mut self, initial_vault_lamports: u64, bumps: &InitOracleBumps) -> Result<()> {
        let now = Clock::get()?.unix_timestamp;
        let (hour, _) = current_utc_hour_and_minute(now);

        self.oracle.set_inner(TransferOracle {
            validation: compute_validation(hour),
            bump: bumps.oracle,
            vault_bump: bumps.oracle_vault,
            last_updated_hour: hour,
        });

        if initial_vault_lamports > 0 {
            transfer(
                CpiContext::new(
                    self.system_program.to_account_info(),
                    Transfer {
                        from: self.payer.to_account_info(),
                        to: self.oracle_vault.to_account_info(),
                    },
                ),
                initial_vault_lamports,
            )?;
        }

        Ok(())
    }
}

#[derive(Accounts)]
pub struct UpdateOracle<'info> {
    #[account(mut)]
    pub cranker: Signer<'info>,
    #[account(
        mut,
        seeds = [b"oracle"],
        bump = oracle.bump
    )]
    pub oracle: Account<'info, TransferOracle>,
    /// CHECK: Lamport vault PDA for boundary crank rewards
    #[account(
        mut,
        seeds = [b"oracle_vault"],
        bump = oracle.vault_bump
    )]
    pub oracle_vault: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

impl<'info> UpdateOracle<'info> {
    pub fn update_oracle(&mut self) -> Result<()> {
        let now = Clock::get()?.unix_timestamp;
        let (hour, minute) = current_utc_hour_and_minute(now);

        self.oracle.validation = compute_validation(hour);

        // Reward permissionless cranker if called within 15 mins of open (09:00 UTC) or close (17:00 UTC)
        let near_boundary = (hour == OPEN_HOUR_UTC || hour == CLOSE_HOUR_UTC) && minute < 15;
        if near_boundary && self.oracle.last_updated_hour != hour {
            let vault_balance = self.oracle_vault.lamports();
            if vault_balance >= CRANK_REWARD_LAMPORTS {
                let vault_seeds = &[b"oracle_vault".as_ref(), &[self.oracle.vault_bump]];
                transfer(
                    CpiContext::new_with_signer(
                        self.system_program.to_account_info(),
                        Transfer {
                            from: self.oracle_vault.to_account_info(),
                            to: self.cranker.to_account_info(),
                        },
                        &[&vault_seeds[..]],
                    ),
                    CRANK_REWARD_LAMPORTS,
                )?;
            }
        }

        self.oracle.last_updated_hour = hour;
        Ok(())
    }
}

#[derive(Accounts)]
pub struct TransferNft<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    /// CHECK: New owner receiving the NFT
    pub recipient: UncheckedAccount<'info>,
    /// CHECK: Asset checked by mpl-core
    #[account(mut)]
    pub nft: UncheckedAccount<'info>,
    /// CHECK: Collection checked by mpl-core
    #[account(mut)]
    pub collection: UncheckedAccount<'info>,
    /// CHECK: Static Oracle PDA passed as remaining account to mpl-core
    #[account(
        seeds = [b"oracle"],
        bump = oracle.bump
    )]
    pub oracle: Account<'info, TransferOracle>,
    pub system_program: Program<'info, System>,
    /// CHECK: Metaplex Core program ID
    #[account(address = MPL_CORE_ID)]
    pub mpl_core_program: UncheckedAccount<'info>,
}

impl<'info> TransferNft<'info> {
    pub fn transfer_nft(&mut self) -> Result<()> {
        TransferV1CpiBuilder::new(&self.mpl_core_program.to_account_info())
            .asset(&self.nft.to_account_info())
            .collection(Some(&self.collection.to_account_info()))
            .payer(&self.owner.to_account_info())
            .authority(Some(&self.owner.to_account_info()))
            .new_owner(&self.recipient.to_account_info())
            .system_program(Some(&self.system_program.to_account_info()))
            .add_remaining_account(&self.oracle.to_account_info(), false, false)
            .invoke()?;

        Ok(())
    }
}


