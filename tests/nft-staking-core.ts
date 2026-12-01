import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import { NftStakingCore } from "../target/types/nft_staking_core";
import { SystemProgram, LAMPORTS_PER_SOL } from "@solana/web3.js";
import {
  MPL_CORE_PROGRAM_ID,
  fetchCollectionV1,
  fetchAssetV1,
} from "@metaplex-foundation/mpl-core";
import {
  ASSOCIATED_TOKEN_PROGRAM_ID,
  getAssociatedTokenAddressSync,
  TOKEN_PROGRAM_ID,
} from "@solana/spl-token";
import { expect } from "chai";

const MILLISECONDS_PER_DAY = 86400000;
const POINTS_PER_STAKED_NFT_PER_DAY = 10_000_000;
const FREEZE_PERIOD_IN_DAYS = 7;

describe("nft-staking-core", () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);

  const program = anchor.workspace.nftStakingCore as Program<NftStakingCore>;

  const collectionKeypair = anchor.web3.Keypair.generate();
  const nftKeypair = anchor.web3.Keypair.generate();
  const burnNftKeypair = anchor.web3.Keypair.generate();
  const recipientKeypair = anchor.web3.Keypair.generate();

  const updateAuthority = anchor.web3.PublicKey.findProgramAddressSync(
    [Buffer.from("update_authority"), collectionKeypair.publicKey.toBuffer()],
    program.programId
  )[0];

  const config = anchor.web3.PublicKey.findProgramAddressSync(
    [Buffer.from("config"), collectionKeypair.publicKey.toBuffer()],
    program.programId
  )[0];

  const rewardsMint = anchor.web3.PublicKey.findProgramAddressSync(
    [Buffer.from("rewards"), config.toBuffer()],
    program.programId
  )[0];

  const oracle = anchor.web3.PublicKey.findProgramAddressSync(
    [Buffer.from("oracle")],
    program.programId
  )[0];

  const oracleVault = anchor.web3.PublicKey.findProgramAddressSync(
    [Buffer.from("oracle_vault")],
    program.programId
  )[0];

  const userRewardsAta = getAssociatedTokenAddressSync(
    rewardsMint,
    provider.wallet.publicKey,
    false,
    TOKEN_PROGRAM_ID,
    ASSOCIATED_TOKEN_PROGRAM_ID
  );

  async function advanceTime(params: {
    absoluteEpoch?: number;
    absoluteSlot?: number;
    absoluteTimestamp?: number;
  }): Promise<void> {
    const rpcResponse = await fetch(provider.connection.rpcEndpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        jsonrpc: "2.0",
        id: 1,
        method: "surfnet_timeTravel",
        params: [params],
      }),
    });

    const result = (await rpcResponse.json()) as { error?: any; result?: any };
    if (result.error) {
      throw new Error(`Time travel failed: ${JSON.stringify(result.error)}`);
    }
    await new Promise((resolve) => setTimeout(resolve, 1000));
  }

  async function getCollectionTotalStaked(): Promise<string | undefined> {
    const col = await fetchCollectionV1(
      provider.connection as any,
      collectionKeypair.publicKey as any
    );
    const attr = col.attributes?.attributeList.find(
      (a) => a.key === "total_staked"
    );
    return attr?.value;
  }

  it("Initialize Oracle PDA & Vault", async () => {
    await program.methods
      .initOracle(new anchor.BN(0.1 * LAMPORTS_PER_SOL))
      .accountsPartial({
        payer: provider.wallet.publicKey,
        oracle,
        oracleVault,
        systemProgram: SystemProgram.programId,
      })
      .rpc();

    const oracleAccount = await program.account.transferOracle.fetch(oracle);
    console.log("Oracle initialized:", oracle.toBase58(), oracleAccount.validation);
  });

  it("Create a collection with Attributes & Oracle Plugin", async () => {
    await program.methods
      .createCollection("Test Collection", "https://example.com/collection")
      .accountsPartial({
        payer: provider.wallet.publicKey,
        collection: collectionKeypair.publicKey,
        updateAuthority,
        oracle,
        systemProgram: SystemProgram.programId,
        mplCoreProgram: MPL_CORE_PROGRAM_ID,
      })
      .signers([collectionKeypair])
      .rpc();

    const totalStaked = await getCollectionTotalStaked();
    expect(totalStaked).to.equal("0");
    console.log("Initial collection total_staked:", totalStaked);
  });

  it("Mint NFTs & Initialize Config", async () => {
    await program.methods
      .mintNft("Staking NFT #1", "https://example.com/nft1")
      .accountsPartial({
        user: provider.wallet.publicKey,
        nft: nftKeypair.publicKey,
        collection: collectionKeypair.publicKey,
        updateAuthority,
        systemProgram: SystemProgram.programId,
        mplCoreProgram: MPL_CORE_PROGRAM_ID,
      })
      .signers([nftKeypair])
      .rpc();

    await program.methods
      .mintNft("Burnable NFT #2", "https://example.com/nft2")
      .accountsPartial({
        user: provider.wallet.publicKey,
        nft: burnNftKeypair.publicKey,
        collection: collectionKeypair.publicKey,
        updateAuthority,
        systemProgram: SystemProgram.programId,
        mplCoreProgram: MPL_CORE_PROGRAM_ID,
      })
      .signers([burnNftKeypair])
      .rpc();

    await program.methods
      .initializeConfig(POINTS_PER_STAKED_NFT_PER_DAY, FREEZE_PERIOD_IN_DAYS)
      .accountsPartial({
        admin: provider.wallet.publicKey,
        collection: collectionKeypair.publicKey,
        updateAuthority,
        config,
        rewardsMint,
        systemProgram: SystemProgram.programId,
        tokenProgram: TOKEN_PROGRAM_ID,
      })
      .rpc();
  });

  it("Stake both NFTs and verify collection total_staked increments to 2", async () => {
    for (const nft of [nftKeypair, burnNftKeypair]) {
      await program.methods
        .stake()
        .accountsPartial({
          user: provider.wallet.publicKey,
          updateAuthority,
          config,
          nft: nft.publicKey,
          collection: collectionKeypair.publicKey,
          systemProgram: SystemProgram.programId,
          mplCoreProgram: MPL_CORE_PROGRAM_ID,
        })
        .rpc();
    }

    const totalStaked = await getCollectionTotalStaked();
    expect(totalStaked).to.equal("2");
    console.log("Collection total_staked after staking 2 NFTs:", totalStaked);
  });

  it("Task 1.1: Claim rewards after 3 days WITHOUT unstaking", async () => {
    const slot = await provider.connection.getSlot();
    const blockTime = (await provider.connection.getBlockTime(slot))!;
    await advanceTime({
      absoluteTimestamp: (blockTime + 3 * 86400) * 1000,
    });

    await program.methods
      .claimRewards()
      .accountsPartial({
        user: provider.wallet.publicKey,
        updateAuthority,
        config,
        rewardsMint,
        userRewardsAta,
        nft: nftKeypair.publicKey,
        collection: collectionKeypair.publicKey,
        mplCoreProgram: MPL_CORE_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
        tokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
      })
      .rpc();

    const bal = await provider.connection.getTokenAccountBalance(userRewardsAta);
    expect(Number(bal.value.amount)).to.equal(3 * POINTS_PER_STAKED_NFT_PER_DAY);

    // Confirm NFT is still staked & frozen
    const asset = await fetchAssetV1(
      provider.connection as any,
      nftKeypair.publicKey as any
    );
    expect(asset.freezeDelegate?.frozen).to.equal(true);
    expect(await getCollectionTotalStaked()).to.equal("2");
    console.log("Rewards claimed while still staked:", bal.value.uiAmount);
  });

  it("Task 1.2: Burn staked NFT #2 via BurnDelegate for massive 10x bonus", async () => {
    const beforeBal = Number(
      (await provider.connection.getTokenAccountBalance(userRewardsAta)).value.amount
    );

    await program.methods
      .burnStakedNft()
      .accountsPartial({
        user: provider.wallet.publicKey,
        updateAuthority,
        config,
        rewardsMint,
        userRewardsAta,
        nft: burnNftKeypair.publicKey,
        collection: collectionKeypair.publicKey,
        mplCoreProgram: MPL_CORE_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
        tokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
      })
      .rpc();

    const afterBal = Number(
      (await provider.connection.getTokenAccountBalance(userRewardsAta)).value.amount
    );
    expect(afterBal - beforeBal).to.be.at.least(10 * POINTS_PER_STAKED_NFT_PER_DAY);

    // Collection total_staked decrements from 2 -> 1
    expect(await getCollectionTotalStaked()).to.equal("1");
    console.log("Burn bonus minted! New total rewards:", afterBal / 1_000_000);
  });

  it("Task 1.3: Unstake NFT #1 after remaining freeze period and verify total_staked = 0", async () => {
    const slot = await provider.connection.getSlot();
    const blockTime = (await provider.connection.getBlockTime(slot))!;
    await advanceTime({
      absoluteTimestamp: (blockTime + 5 * 86400) * 1000,
    });

    await program.methods
      .unstake()
      .accountsPartial({
        user: provider.wallet.publicKey,
        updateAuthority,
        config,
        rewardsMint,
        userRewardsAta,
        nft: nftKeypair.publicKey,
        collection: collectionKeypair.publicKey,
        mplCoreProgram: MPL_CORE_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
        tokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
      })
      .rpc();

    expect(await getCollectionTotalStaked()).to.equal("0");
    console.log("Collection total_staked after unstaking:", await getCollectionTotalStaked());
  });

  it("Task 2: Oracle blocks transfer outside 9AM-5PM UTC & allows during 9AM-5PM UTC with crank reward", async () => {
    // 1. Set time to 03:00 UTC (outside 9AM-5PM UTC)
    const slot = await provider.connection.getSlot();
    const blockTime = (await provider.connection.getBlockTime(slot))!;
    const nextDayMidnight = blockTime - (blockTime % 86400) + 86400;
    const threeAmUtc = nextDayMidnight + 3 * 3600;

    await advanceTime({ absoluteTimestamp: threeAmUtc * 1000 });

    await program.methods
      .updateOracle()
      .accountsPartial({
        cranker: provider.wallet.publicKey,
        oracle,
        oracleVault,
        systemProgram: SystemProgram.programId,
      })
      .rpc();

    // Attempt transfer at 03:00 UTC -> must fail
    let blocked = false;
    try {
      await program.methods
        .transferNft()
        .accountsPartial({
          owner: provider.wallet.publicKey,
          recipient: recipientKeypair.publicKey,
          nft: nftKeypair.publicKey,
          collection: collectionKeypair.publicKey,
          oracle,
          systemProgram: SystemProgram.programId,
          mplCoreProgram: MPL_CORE_PROGRAM_ID,
        })
        .rpc();
    } catch {
      blocked = true;
    }
    expect(blocked).to.equal(true);
    console.log("Transfer at 03:00 UTC properly blocked by Oracle");

    // 2. Advance time to 09:05 UTC (within 15-min open boundary window -> earns crank reward)
    const nineOhFiveUtc = nextDayMidnight + 9 * 3600 + 5 * 60;
    await advanceTime({ absoluteTimestamp: nineOhFiveUtc * 1000 });

    const vaultBefore = await provider.connection.getBalance(oracleVault);
    await program.methods
      .updateOracle()
      .accountsPartial({
        cranker: provider.wallet.publicKey,
        oracle,
        oracleVault,
        systemProgram: SystemProgram.programId,
      })
      .rpc();
    const vaultAfter = await provider.connection.getBalance(oracleVault);
    expect(vaultBefore - vaultAfter).to.equal(10_000_000);
    console.log("Boundary crank paid 0.01 SOL reward from vault");

    // 3. Transfer at 09:05 UTC -> succeeds
    await program.methods
      .transferNft()
      .accountsPartial({
        owner: provider.wallet.publicKey,
        recipient: recipientKeypair.publicKey,
        nft: nftKeypair.publicKey,
        collection: collectionKeypair.publicKey,
        oracle,
        systemProgram: SystemProgram.programId,
        mplCoreProgram: MPL_CORE_PROGRAM_ID,
      })
      .rpc();

    const transferredAsset = await fetchAssetV1(
      provider.connection as any,
      nftKeypair.publicKey as any
    );
    expect(transferredAsset.owner.toBase58()).to.equal(
      recipientKeypair.publicKey.toBase58()
    );
    console.log("Transfer at 09:05 UTC succeeded! New owner:", transferredAsset.owner.toBase58());
  });
});






