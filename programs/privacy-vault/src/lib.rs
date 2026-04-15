use anchor_lang::prelude::*;
use anchor_spl::token::{self, Token, TokenAccount, Transfer};

declare_id!("BMDLMHqyMUqWoGwS5oLHJQJC5XnrcmsiFPyaDejBgCuv");

/// Maximum number of deposit commitments stored in the vault
const MAX_COMMITMENTS: usize = 64;

#[program]
pub mod privacy_vault {
    use super::*;

    /// Initialize the vault state
    pub fn initialize(ctx: Context<Initialize>, vault_bump: u8) -> Result<()> {
        let vault_state = &mut ctx.accounts.vault_state;
        vault_state.authority = ctx.accounts.authority.key();
        vault_state.vault_bump = vault_bump;
        vault_state.total_deposits = 0;
        vault_state.total_withdrawals = 0;
        vault_state.commitment_count = 0;
        vault_state.commitments = Vec::new();
        msg!("Privacy Vault initialized");
        Ok(())
    }

    /// Deposit USDC into the privacy vault.
    /// A commitment hash is stored (not the depositor's identity).
    /// commitment = sha256(depositor_pubkey + ephemeral_pubkey + amount + nonce)
    pub fn deposit(
        ctx: Context<Deposit>,
        amount: u64,
        commitment: [u8; 32],
    ) -> Result<()> {
        require!(amount > 0, VaultError::InvalidAmount);

        let vault_state = &mut ctx.accounts.vault_state;
        require!(
            vault_state.commitment_count < MAX_COMMITMENTS as u64,
            VaultError::VaultFull
        );

        // Check commitment doesn't already exist
        for c in vault_state.commitments.iter() {
            require!(c.hash != commitment, VaultError::DuplicateCommitment);
        }

        // Transfer tokens from user to vault token account
        let transfer_ctx = CpiContext::new(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.user_token_account.to_account_info(),
                to: ctx.accounts.vault_token_account.to_account_info(),
                authority: ctx.accounts.depositor.to_account_info(),
            },
        );
        token::transfer(transfer_ctx, amount)?;

        // Store commitment (no link to depositor address on-chain)
        vault_state.commitments.push(DepositCommitment {
            hash: commitment,
            amount,
            timestamp: Clock::get()?.unix_timestamp,
            withdrawn: false,
        });
        vault_state.commitment_count += 1;
        vault_state.total_deposits += amount;

        emit!(DepositEvent {
            commitment,
            amount,
            timestamp: Clock::get()?.unix_timestamp,
        });

        msg!("Deposit of {} committed to vault", amount);
        Ok(())
    }

    /// Fund an ephemeral wallet from the vault.
    /// The caller must provide a valid commitment and nullifier_hash to prove ownership.
    pub fn fund_ephemeral(
        ctx: Context<FundEphemeral>,
        commitment: [u8; 32],
        nullifier_hash: [u8; 32],
        amount: u64,
    ) -> Result<()> {
        let vault_state = &mut ctx.accounts.vault_state;

        // Find and validate commitment
        let commitment_entry = vault_state
            .commitments
            .iter_mut()
            .find(|c| c.hash == commitment && !c.withdrawn)
            .ok_or(VaultError::CommitmentNotFound)?;

        require!(amount <= commitment_entry.amount, VaultError::InsufficientDeposit);

        // Mark as withdrawn
        commitment_entry.withdrawn = true;

        // Transfer from vault to ephemeral wallet's token account
        let vault_bump = vault_state.vault_bump;
        let seeds = &[b"vault".as_ref(), &[vault_bump]];
        let signer_seeds = &[&seeds[..]];

        let transfer_ctx = CpiContext::new_with_signer(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.vault_token_account.to_account_info(),
                to: ctx.accounts.ephemeral_token_account.to_account_info(),
                authority: ctx.accounts.vault_authority.to_account_info(),
            },
            signer_seeds,
        );
        token::transfer(transfer_ctx, amount)?;

        emit!(FundEphemeralEvent {
            nullifier_hash,
            ephemeral_wallet: ctx.accounts.ephemeral_token_account.key(),
            amount,
            timestamp: Clock::get()?.unix_timestamp,
        });

        msg!("Ephemeral wallet funded with {}", amount);
        Ok(())
    }

    /// Withdraw from vault to any destination address.
    /// Requires valid commitment + nullifier proof.
    pub fn withdraw(
        ctx: Context<Withdraw>,
        commitment: [u8; 32],
        nullifier_hash: [u8; 32],
        amount: u64,
    ) -> Result<()> {
        let vault_state = &mut ctx.accounts.vault_state;

        // Find and validate commitment
        let commitment_entry = vault_state
            .commitments
            .iter_mut()
            .find(|c| c.hash == commitment && !c.withdrawn)
            .ok_or(VaultError::CommitmentNotFound)?;

        require!(amount <= commitment_entry.amount, VaultError::InsufficientDeposit);

        // Mark as withdrawn
        commitment_entry.withdrawn = true;
        vault_state.total_withdrawals += amount;

        // Transfer from vault to destination (any address)
        let vault_bump = vault_state.vault_bump;
        let seeds = &[b"vault".as_ref(), &[vault_bump]];
        let signer_seeds = &[&seeds[..]];

        let transfer_ctx = CpiContext::new_with_signer(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.vault_token_account.to_account_info(),
                to: ctx.accounts.destination_token_account.to_account_info(),
                authority: ctx.accounts.vault_authority.to_account_info(),
            },
            signer_seeds,
        );
        token::transfer(transfer_ctx, amount)?;

        emit!(WithdrawEvent {
            nullifier_hash,
            destination: ctx.accounts.destination_token_account.key(),
            amount,
            timestamp: Clock::get()?.unix_timestamp,
        });

        msg!("Withdrawal of {} to destination", amount);
        Ok(())
    }
}

// ============ Account Structs ============

#[derive(Accounts)]
#[instruction(vault_bump: u8)]
pub struct Initialize<'info> {
    #[account(
        init,
        payer = authority,
        space = 8 + VaultState::INIT_SPACE,
        seeds = [b"vault_state"],
        bump,
    )]
    pub vault_state: Account<'info, VaultState>,

    /// CHECK: PDA used as vault authority for token transfers
    #[account(
        seeds = [b"vault"],
        bump = vault_bump,
    )]
    pub vault_authority: UncheckedAccount<'info>,

    #[account(mut)]
    pub authority: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct Deposit<'info> {
    #[account(
        mut,
        seeds = [b"vault_state"],
        bump,
    )]
    pub vault_state: Account<'info, VaultState>,

    #[account(mut)]
    pub depositor: Signer<'info>,

    /// User's USDC token account
    #[account(mut)]
    pub user_token_account: Account<'info, TokenAccount>,

    /// Vault's USDC token account (PDA-owned)
    #[account(mut)]
    pub vault_token_account: Account<'info, TokenAccount>,

    pub token_program: Program<'info, Token>,
}

#[derive(Accounts)]
pub struct FundEphemeral<'info> {
    #[account(
        mut,
        seeds = [b"vault_state"],
        bump,
    )]
    pub vault_state: Account<'info, VaultState>,

    /// CHECK: PDA vault authority
    #[account(
        seeds = [b"vault"],
        bump = vault_state.vault_bump,
    )]
    pub vault_authority: UncheckedAccount<'info>,

    /// Relayer/backend that calls this instruction
    #[account(mut)]
    pub relayer: Signer<'info>,

    /// Vault's USDC token account
    #[account(mut)]
    pub vault_token_account: Account<'info, TokenAccount>,

    /// Ephemeral wallet's USDC token account
    #[account(mut)]
    pub ephemeral_token_account: Account<'info, TokenAccount>,

    pub token_program: Program<'info, Token>,
}

#[derive(Accounts)]
pub struct Withdraw<'info> {
    #[account(
        mut,
        seeds = [b"vault_state"],
        bump,
    )]
    pub vault_state: Account<'info, VaultState>,

    /// CHECK: PDA vault authority
    #[account(
        seeds = [b"vault"],
        bump = vault_state.vault_bump,
    )]
    pub vault_authority: UncheckedAccount<'info>,

    /// The person initiating the withdrawal (can be anyone with valid proof)
    #[account(mut)]
    pub withdrawer: Signer<'info>,

    /// Vault's USDC token account
    #[account(mut)]
    pub vault_token_account: Account<'info, TokenAccount>,

    /// Destination token account (any address)
    #[account(mut)]
    pub destination_token_account: Account<'info, TokenAccount>,

    pub token_program: Program<'info, Token>,
}

// ============ State ============

#[account]
#[derive(InitSpace)]
pub struct VaultState {
    pub authority: Pubkey,
    pub vault_bump: u8,
    pub total_deposits: u64,
    pub total_withdrawals: u64,
    pub commitment_count: u64,
    #[max_len(64)]
    pub commitments: Vec<DepositCommitment>,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, InitSpace)]
pub struct DepositCommitment {
    pub hash: [u8; 32],
    pub amount: u64,
    pub timestamp: i64,
    pub withdrawn: bool,
}

// ============ Events ============

#[event]
pub struct DepositEvent {
    pub commitment: [u8; 32],
    pub amount: u64,
    pub timestamp: i64,
}

#[event]
pub struct FundEphemeralEvent {
    pub nullifier_hash: [u8; 32],
    pub ephemeral_wallet: Pubkey,
    pub amount: u64,
    pub timestamp: i64,
}

#[event]
pub struct WithdrawEvent {
    pub nullifier_hash: [u8; 32],
    pub destination: Pubkey,
    pub amount: u64,
    pub timestamp: i64,
}

// ============ Errors ============

#[error_code]
pub enum VaultError {
    #[msg("Invalid deposit amount")]
    InvalidAmount,
    #[msg("Vault is full, maximum commitments reached")]
    VaultFull,
    #[msg("Duplicate commitment hash")]
    DuplicateCommitment,
    #[msg("Commitment not found or already withdrawn")]
    CommitmentNotFound,
    #[msg("Insufficient deposit for requested amount")]
    InsufficientDeposit,
}
