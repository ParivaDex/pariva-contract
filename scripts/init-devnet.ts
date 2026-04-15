/**
 * Initialize Privacy Vault + Mock USDC Faucet on devnet.
 * Run with: bun run scripts/init-devnet.ts
 */
import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import {
  Keypair,
  PublicKey,
  SystemProgram,
  SYSVAR_RENT_PUBKEY,
} from "@solana/web3.js";
import {
  TOKEN_PROGRAM_ID,
  ASSOCIATED_TOKEN_PROGRAM_ID,
  getOrCreateAssociatedTokenAccount,
} from "@solana/spl-token";
import fs from "fs";
import path from "path";

// Load IDLs
const vaultIdl = JSON.parse(
  fs.readFileSync(
    path.join(__dirname, "../target/idl/privacy_vault.json"),
    "utf-8"
  )
);
const faucetIdl = JSON.parse(
  fs.readFileSync(
    path.join(__dirname, "../target/idl/mock_usdc_faucet.json"),
    "utf-8"
  )
);

const VAULT_PROGRAM_ID = new PublicKey(
  "BMDLMHqyMUqWoGwS5oLHJQJC5XnrcmsiFPyaDejBgCuv"
);
const FAUCET_PROGRAM_ID = new PublicKey(
  "8LsmV4FM3ZqZA4rjk9PZGVa8MrtvVFfamC6y7yijQPbF"
);

async function main() {
  // Setup provider from default Solana config
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);

  const wallet = provider.wallet as anchor.Wallet;
  console.log("Wallet:", wallet.publicKey.toBase58());
  console.log(
    "Balance:",
    (await provider.connection.getBalance(wallet.publicKey)) / 1e9,
    "SOL"
  );

  // ============ 1. Initialize Mock USDC Faucet ============
  console.log("\n=== Initializing Mock USDC Faucet ===");

  const faucetProgram = new Program(faucetIdl, provider);

  // Derive PDAs
  const [faucetState] = PublicKey.findProgramAddressSync(
    [Buffer.from("faucet_state")],
    FAUCET_PROGRAM_ID
  );
  const [mintAuthority] = PublicKey.findProgramAddressSync(
    [Buffer.from("mint_authority")],
    FAUCET_PROGRAM_ID
  );

  // Check if already initialized
  let mockUsdcMint: PublicKey;
  try {
    const existingState = await faucetProgram.account.faucetState.fetch(
      faucetState
    );
    mockUsdcMint = existingState.mint as PublicKey;
    console.log("Faucet already initialized!");
    console.log("Mock USDC Mint:", mockUsdcMint.toBase58());
  } catch {
    // Not initialized yet — create it
    const mintKeypair = Keypair.generate();
    mockUsdcMint = mintKeypair.publicKey;

    const tx = await (faucetProgram.methods as any)
      .initializeMint()
      .accounts({
        faucetState,
        mockUsdcMint: mintKeypair.publicKey,
        mintAuthority,
        authority: wallet.publicKey,
        systemProgram: SystemProgram.programId,
        tokenProgram: TOKEN_PROGRAM_ID,
        rent: SYSVAR_RENT_PUBKEY,
      })
      .signers([mintKeypair])
      .rpc();

    console.log("Faucet initialized! Tx:", tx);
    console.log("Mock USDC Mint:", mockUsdcMint.toBase58());
  }

  // ============ 2. Initialize Privacy Vault ============
  console.log("\n=== Initializing Privacy Vault ===");

  const vaultProgram = new Program(vaultIdl, provider);

  const [vaultState] = PublicKey.findProgramAddressSync(
    [Buffer.from("vault_state")],
    VAULT_PROGRAM_ID
  );
  const [vaultAuthority, vaultBump] = PublicKey.findProgramAddressSync(
    [Buffer.from("vault")],
    VAULT_PROGRAM_ID
  );

  try {
    await vaultProgram.account.vaultState.fetch(vaultState);
    console.log("Vault already initialized!");
  } catch {
    const tx = await (vaultProgram.methods as any)
      .initialize(vaultBump)
      .accounts({
        vaultState,
        vaultAuthority,
        authority: wallet.publicKey,
        systemProgram: SystemProgram.programId,
      })
      .rpc();

    console.log("Vault initialized! Tx:", tx);
  }

  console.log("Vault State:", vaultState.toBase58());
  console.log("Vault Authority:", vaultAuthority.toBase58());

  // ============ 3. Create Vault Token Account for Mock USDC ============
  console.log("\n=== Creating Vault Token Account ===");

  const vaultTokenAccount = await getOrCreateAssociatedTokenAccount(
    provider.connection,
    wallet.payer,
    mockUsdcMint,
    vaultAuthority,
    true // allowOwnerOffCurve — needed because vaultAuthority is a PDA
  );

  console.log("Vault Token Account:", vaultTokenAccount.address.toBase58());

  // ============ Summary ============
  console.log("\n" + "=".repeat(60));
  console.log("DEPLOYMENT SUMMARY");
  console.log("=".repeat(60));
  console.log(`PRIVACY_VAULT_PROGRAM_ID = ${VAULT_PROGRAM_ID.toBase58()}`);
  console.log(`MOCK_USDC_FAUCET_PROGRAM_ID = ${FAUCET_PROGRAM_ID.toBase58()}`);
  console.log(`MOCK_USDC_MINT = ${mockUsdcMint.toBase58()}`);
  console.log(`VAULT_STATE = ${vaultState.toBase58()}`);
  console.log(`VAULT_AUTHORITY = ${vaultAuthority.toBase58()}`);
  console.log(
    `VAULT_TOKEN_ACCOUNT = ${vaultTokenAccount.address.toBase58()}`
  );
  console.log(`FAUCET_STATE = ${faucetState.toBase58()}`);
  console.log(`MINT_AUTHORITY = ${mintAuthority.toBase58()}`);
  console.log("=".repeat(60));
  console.log("\nAdd these to your .env files:");
  console.log(`MOCK_USDC_MINT=${mockUsdcMint.toBase58()}`);
  console.log(
    `VAULT_TOKEN_ACCOUNT=${vaultTokenAccount.address.toBase58()}`
  );
}

main().catch(console.error);
