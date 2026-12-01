use anchor_lang::prelude::*;
use anchor_spl::{
    associated_token::AssociatedToken,
    token_interface::{mint_to_checked, Mint, MintToChecked, TokenAccount, TokenInterface},
};
use mpl_core::{
    accounts::{BaseAssetV1, BaseCollectionV1},
    fetch_plugin,
    instructions::{
        AddPluginV1CpiBuilder, BurnV1CpiBuilder, UpdateCollectionPluginV1CpiBuilder,
        UpdatePluginV1CpiBuilder,
    },
    types::{
        Attribute, Attributes, BurnDelegate, FreezeDelegate, Plugin, PluginAuthority, PluginType,
        UpdateAuthority,
    },
    ID as MPL_CORE_ID,
};
use crate::{errors::StakingError, state::Config};

const SECONDS_PER_DAY: i64 = 86400;
const BURN_BONUS_MULTIPLIER: u64 = 10;

#[derive(Accounts)]
pub struct BurnStakedNft<'info> {
    #[account(mut)]
    pub user: Signer<'info>,
    /// CHECK: PDA Update authority
    #[account(
        seeds = [b"update_authority", collection.key().as_ref()],
        bump
    )]
    pub update_authority: UncheckedAccount<'info>,
    #[account(
        seeds = [b"config", collection.key().as_ref()],
        bump = config.config_bump
    )]
    pub config: Account<'info, Config>,
    #[account(
        mut,
        seeds = [b"rewards", config.key().as_ref()],
        bump = config.rewards_bump
    )]
    pub rewards_mint: InterfaceAccount<'info, Mint>,
    #[account(
        init_if_needed,
        payer = user,
        associated_token::mint = rewards_mint,
        associated_token::authority = user,
    )]
    pub user_rewards_ata: InterfaceAccount<'info, TokenAccount>,
    /// CHECK: Checked by mpl-core
    #[account(mut)]
    pub nft: UncheckedAccount<'info>,
    /// CHECK: Checked by mpl-core
    #[account(mut)]
    pub collection: UncheckedAccount<'info>,
    /// CHECK: Metaplex Core program ID
    #[account(address = MPL_CORE_ID)]
    pub mpl_core_program: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
    pub token_program: Interface<'info, TokenInterface>,
    pub associated_token_program: Program<'info, AssociatedToken>,
}

impl<'info> BurnStakedNft<'info> {
    pub fn burn_staked_nft(&mut self, bumps: &BurnStakedNftBumps) -> Result<()> {
        let base_asset = BaseAssetV1::try_from(&self.nft.to_account_info())?;
        require!(base_asset.owner == self.user.key(), StakingError::InvalidOwner);
        require!(
            base_asset.update_authority == UpdateAuthority::Collection(self.collection.key()),
            StakingError::InvalidAuthority
        );
        let base_collection = BaseCollectionV1::try_from(&self.collection.to_account_info())?;
        require!(
            base_collection.update_authority == self.update_authority.key(),
            StakingError::InvalidAuthority
        );

        let collection_key = self.collection.key();
        let signer_seeds = &[
            b"update_authority",
            collection_key.as_ref(),
            &[bumps.update_authority],
        ];

        // Verify NFT is currently staked
        let current_timestamp = Clock::get()?.unix_timestamp;
        let (_, fetched_attrs, _) = fetch_plugin::<BaseAssetV1, Attributes>(
            &self.nft.to_account_info(),
            PluginType::Attributes,
        )
        .map_err(|_| StakingError::NotStaked)?;

        let mut staked_value: Option<&str> = None;
        let mut staked_at_value: Option<&str> = None;
        for attr in &fetched_attrs.attribute_list {
            match attr.key.as_str() {
                "staked" => staked_value = Some(&attr.value),
                "staked_at" => staked_at_value = Some(&attr.value),
                _ => {}
            }
        }
        require!(staked_value == Some("true"), StakingError::NotStaked);
        let staked_at_timestamp = staked_at_value
            .ok_or(StakingError::InvalidTimestamp)?
            .parse::<i64>()
            .map_err(|_| StakingError::InvalidTimestamp)?;

        let elapsed_days = current_timestamp
            .saturating_sub(staked_at_timestamp)
            .checked_div(SECONDS_PER_DAY)
            .unwrap_or(0) as u64;

        // Thaw the NFT before burning
        UpdatePluginV1CpiBuilder::new(&self.mpl_core_program.to_account_info())
            .asset(&self.nft.to_account_info())
            .collection(Some(&self.collection.to_account_info()))
            .payer(&self.user.to_account_info())
            .authority(Some(&self.update_authority.to_account_info()))
            .system_program(&self.system_program.to_account_info())
            .plugin(Plugin::FreezeDelegate(FreezeDelegate { frozen: false }))
            .invoke_signed(&[signer_seeds])?;

        // Ensure BurnDelegate plugin is present with UpdateAuthority as delegate
        if fetch_plugin::<BaseAssetV1, BurnDelegate>(
            &self.nft.to_account_info(),
            PluginType::BurnDelegate,
        )
        .is_err()
        {
            AddPluginV1CpiBuilder::new(&self.mpl_core_program.to_account_info())
                .asset(&self.nft.to_account_info())
                .collection(Some(&self.collection.to_account_info()))
                .payer(&self.user.to_account_info())
                .authority(Some(&self.user.to_account_info()))
                .system_program(&self.system_program.to_account_info())
                .plugin(Plugin::BurnDelegate(BurnDelegate {}))
                .init_authority(PluginAuthority::UpdateAuthority)
                .invoke()?;
        }

        // Burn the NFT via BurnDelegate authority
        BurnV1CpiBuilder::new(&self.mpl_core_program.to_account_info())
            .asset(&self.nft.to_account_info())
            .collection(Some(&self.collection.to_account_info()))
            .payer(&self.user.to_account_info())
            .authority(Some(&self.update_authority.to_account_info()))
            .system_program(Some(&self.system_program.to_account_info()))
            .invoke_signed(&[signer_seeds])?;

        // Decrement collection-level "total_staked" attribute
        let (_, col_attrs, _) = fetch_plugin::<BaseCollectionV1, Attributes>(
            &self.collection.to_account_info(),
            PluginType::Attributes,
        )?;
        let mut new_col_attrs = Vec::with_capacity(col_attrs.attribute_list.len());
        for attr in col_attrs.attribute_list {
            if attr.key == "total_staked" {
                let count = attr
                    .value
                    .parse::<u64>()
                    .map_err(|_| StakingError::InvalidCollectionStats)?;
                let updated = count.checked_sub(1).ok_or(StakingError::Underflow)?;
                new_col_attrs.push(Attribute {
                    key: "total_staked".to_string(),
                    value: updated.to_string(),
                });
            } else {
                new_col_attrs.push(attr);
            }
        }
        UpdateCollectionPluginV1CpiBuilder::new(&self.mpl_core_program.to_account_info())
            .collection(&self.collection.to_account_info())
            .payer(&self.user.to_account_info())
            .authority(Some(&self.update_authority.to_account_info()))
            .system_program(&self.system_program.to_account_info())
            .plugin(Plugin::Attributes(Attributes {
                attribute_list: new_col_attrs,
            }))
            .invoke_signed(&[signer_seeds])?;

        // Mint massive one-time burn reward bonus + any elapsed day rewards
        let bonus = (self.config.points_per_stake as u64)
            .checked_mul(BURN_BONUS_MULTIPLIER)
            .ok_or(StakingError::Overflow)?;
        let accrued = elapsed_days
            .checked_mul(self.config.points_per_stake as u64)
            .ok_or(StakingError::Overflow)?;
        let total_reward = bonus.checked_add(accrued).ok_or(StakingError::Overflow)?;

        let config_seeds = &[
            b"config",
            collection_key.as_ref(),
            &[self.config.config_bump],
        ];
        mint_to_checked(
            CpiContext::new_with_signer(
                self.token_program.to_account_info(),
                MintToChecked {
                    mint: self.rewards_mint.to_account_info(),
                    to: self.user_rewards_ata.to_account_info(),
                    authority: self.config.to_account_info(),
                },
                &[&config_seeds[..]],
            ),
            total_reward,
            self.rewards_mint.decimals,
        )?;

        Ok(())
    }
}










