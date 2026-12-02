# Metaplex Core NFT Staking & Time-Based Transfer Oracle

An Anchor and Metaplex Core (`mpl-core`) NFT staking program built for the Turbin3 Q4 2026 Builders Cohort (Week 5 Assignment). This project extends the base Core NFT staking program with non-custodial reward claiming, Burn-to-Earn mechanics, collection-level staking statistics, and an external time-based Oracle transfer gate.

---

## What Was Built & Changed

### Task 1: Core Plugins

1. **Claim Rewards Without Unstaking (`claim_rewards`)**
   - **What it does:** Allows users to claim accumulated daily staking rewards without unstaking or unfreezing their NFT.
   - **How it works:**
     - Calculates the full elapsed staking days since `staked_at`.
     - Mints `claimable_days * points_per_stake` reward tokens directly to the user's Associated Token Account (ATA).
     - Updates `staked_at` forward by the claimed days (preserving any leftover partial-day time and preventing double claims).
     - Keeps `"staked" = "true"` and `FreezeDelegate { frozen: true }` active on the NFT.

2. **Burn-to-Earn with `BurnDelegate` (`burn_staked_nft`)**
   - **What it does:** Allows users to permanently burn their staked NFT in exchange for a one-time **10x reward bonus** plus any pending daily rewards.
   - **How it works:**
     - Verifies the NFT is currently staked and owned by the caller.
     - Thaws `FreezeDelegate` and uses the `BurnDelegate` plugin (assigned to the collection's `update_authority` PDA during `stake`) to permanently burn the asset via `BurnV1CpiBuilder`.
     - Decrements the collection-level `"total_staked"` counter by `1`.
     - Mints `(10 * points_per_stake) + accrued_daily_rewards` to the user's rewards ATA.

3. **Collection-Level Staking Stats (`Attributes` on Collection)**
   - **What it does:** Tracks how many NFTs from the collection are currently staked directly on the Collection account itself.
   - **How it works:**
     - `create_collection` attaches an `Attributes` plugin to the Collection account initialized with `"total_staked" = "0"`.
     - `stake` increments `"total_staked"` by `1`.
     - `unstake` and `burn_staked_nft` decrement `"total_staked"` by `1`.

---

### Task 2: Oracle Plugin (Time-Based Transfer)

1. **Static Oracle PDA & Crank Reward Vault (`init_oracle`)**
   - Initializes a static PDA (`seeds = [b"oracle"]`) storing `OracleValidation::V1` with `ValidationResultsOffset::Anchor`.
   - Funds a reward vault PDA (`seeds = [b"oracle_vault"]`) with SOL lamports to incentivize permissionless crankers.

2. **Collection Oracle Adapter (`create_collection`)**
   - Attaches the `Oracle` external plugin adapter to the Collection during creation.
   - Configured to check `HookableLifecycleEvent::Transfer` only, with `REJECT` capability enabled (`flags = 4`).

3. **Permissionless Time-Based Crank (`update_oracle`)**
   - Reads the on-chain clock (`Clock::get()?.unix_timestamp`) and extracts the current UTC hour.
   - Sets transfer validation to **`Approved`** between **09:00 AM and 5:00 PM UTC** (`9 <= hour < 17`) and **`Rejected`** outside those hours.
   - Anyone can call `update_oracle` permissionlessly. If called within the first 15 minutes of the open (`09:00 UTC`) or close (`17:00 UTC`) boundary, the caller automatically receives **0.01 SOL** from `oracle_vault`.

4. **Oracle-Checked NFT Transfer (`transfer_nft`)**
   - Transfers an NFT via `TransferV1CpiBuilder` while passing the static `oracle` PDA as a remaining account so Metaplex Core enforces the active time-window check.

---

## Modified & Added Files

| File | Summary of Changes |
| :--- | :--- |
| `programs/nft-staking-core/src/lib.rs` | Exposed `claim_rewards`, `burn_staked_nft`, `init_oracle`, `update_oracle`, and `transfer_nft` instructions. |
| `programs/nft-staking-core/src/errors.rs` | Added custom error variants (`Underflow`, `NoRewardsToClaim`, `InvalidCollectionStats`, `TransferOutsideAllowedHours`, `InsufficientVaultBalance`). |
| `programs/nft-staking-core/src/state/oracle.rs` | Added `TransferOracle` account struct matching Metaplex Core's `OracleValidation` layout. |
| `programs/nft-staking-core/src/instructions/create_collection.rs` | Added `"total_staked" = "0"` `Attributes` plugin and `Oracle` external plugin adapter on collection creation. |
| `programs/nft-staking-core/src/instructions/stake.rs` | Attached `BurnDelegate` on stake and incremented collection `"total_staked"`. |
| `programs/nft-staking-core/src/instructions/unstake.rs` | Decremented collection `"total_staked"` on unstake. |
| `programs/nft-staking-core/src/instructions/claim_rewards.rs` | Implemented non-unstaking reward claiming while keeping the NFT staked and frozen. |
| `programs/nft-staking-core/src/instructions/burn_staked_nft.rs` | Implemented Burn-to-Earn using `BurnDelegate` with a 10x reward bonus. |
| `programs/nft-staking-core/src/instructions/oracle.rs` | Implemented `init_oracle`, permissionless `update_oracle` with boundary rewards, and `transfer_nft`. |
| `tests/nft-staking-core.ts` | End-to-end Anchor + Surfpool (`surfnet_timeTravel`) tests verifying all Task 1 and Task 2 flows. |

---

## How to Build & Run Tests

> **Note:** The test suite uses `surfnet_timeTravel` to test multi-day staking rewards and UTC hour windows, so it requires **Surfpool** (run in WSL2/Ubuntu on Windows, or natively on macOS/Linux).

```bash
# 1. Sync program IDs and build the program
anchor keys sync
anchor build

# 2. Start Surfpool in a separate terminal
surfpool start

# 3. Install dependencies and run the test suite
yarn install
anchor test --skip-local-validator


