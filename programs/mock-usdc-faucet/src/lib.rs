use anchor_lang::prelude::*;
use anchor_spl::{
    associated_token::AssociatedToken,
    token::{self, Mint, MintTo, Token, TokenAccount},
};

declare_id!("8LsmV4FM3ZqZA4rjk9PZGVa8MrtvVFfamC6y7yijQPbF");

/// Maximum amount per faucet request (10,000 USDC)
const MAX_MINT_AMOUNT: u64 = 10_000_000_000; // 10,000 * 10^6

#[program]
pub mod mock_usdc_faucet {
    use super::*;

    /// Initialize the mock USDC mint.
    /// Creates an SPL token mint with 6 decimals (same as real USDC).
    /// The mint authority is a PDA owned by this program.
    pub fn initialize_mint(ctx: Context<InitializeMint>) -> Result<()> {
        let faucet_state = &mut ctx.accounts.faucet_state;
        faucet_state.mint = ctx.accounts.mock_usdc_mint.key();
        faucet_state.authority = ctx.accounts.authority.key();
        faucet_state.total_minted = 0;
        faucet_state.bump = ctx.bumps.mint_authority;

        msg!(
            "Mock USDC mint initialized: {}",
            ctx.accounts.mock_usdc_mint.key()
        );
        Ok(())
    }

    /// Mint mock USDC to any user's associated token account.
    /// This is a devnet faucet — anyone can call it, no authentication needed.
    pub fn mint_to_user(ctx: Context<MintToUser>, amount: u64) -> Result<()> {
        require!(amount > 0, FaucetError::InvalidAmount);
        require!(amount <= MAX_MINT_AMOUNT, FaucetError::ExceedsMaxMint);

        let faucet_state = &mut ctx.accounts.faucet_state;

        // PDA signer seeds for mint authority
        let bump = faucet_state.bump;
        let seeds = &[b"mint_authority".as_ref(), &[bump]];
        let signer_seeds = &[&seeds[..]];

        // Mint tokens to user's ATA
        let mint_ctx = CpiContext::new_with_signer(
            ctx.accounts.token_program.to_account_info(),
            MintTo {
                mint: ctx.accounts.mock_usdc_mint.to_account_info(),
                to: ctx.accounts.user_token_account.to_account_info(),
                authority: ctx.accounts.mint_authority.to_account_info(),
            },
            signer_seeds,
        );
        token::mint_to(mint_ctx, amount)?;

        faucet_state.total_minted += amount;

        emit!(FaucetMintEvent {
            recipient: ctx.accounts.user.key(),
            amount,
            total_minted: faucet_state.total_minted,
            timestamp: Clock::get()?.unix_timestamp,
        });

        msg!("Minted {} mock USDC to {}", amount, ctx.accounts.user.key());
        Ok(())
    }
}

// ============ Account Structs ============

#[derive(Accounts)]
pub struct InitializeMint<'info> {
    #[account(
        init,
        payer = authority,
        space = 8 + FaucetState::INIT_SPACE,
        seeds = [b"faucet_state"],
        bump,
    )]
    pub faucet_state: Account<'info, FaucetState>,

    /// The mock USDC mint — created by this instruction
    #[account(
        init,
        payer = authority,
        mint::decimals = 6,
        mint::authority = mint_authority,
    )]
    pub mock_usdc_mint: Account<'info, Mint>,

    /// CHECK: PDA used as mint authority
    #[account(
        seeds = [b"mint_authority"],
        bump,
    )]
    pub mint_authority: UncheckedAccount<'info>,

    #[account(mut)]
    pub authority: Signer<'info>,

    pub system_program: Program<'info, System>,
    pub token_program: Program<'info, Token>,
    pub rent: Sysvar<'info, Rent>,
}

#[derive(Accounts)]
pub struct MintToUser<'info> {
    #[account(
        mut,
        seeds = [b"faucet_state"],
        bump,
    )]
    pub faucet_state: Account<'info, FaucetState>,

    #[account(
        mut,
        address = faucet_state.mint,
    )]
    pub mock_usdc_mint: Account<'info, Mint>,

    /// CHECK: PDA mint authority
    #[account(
        seeds = [b"mint_authority"],
        bump = faucet_state.bump,
    )]
    pub mint_authority: UncheckedAccount<'info>,

    /// User receiving the tokens (anyone can call)
    #[account(mut)]
    pub user: Signer<'info>,

    /// User's associated token account for mock USDC
    #[account(
        init_if_needed,
        payer = user,
        associated_token::mint = mock_usdc_mint,
        associated_token::authority = user,
    )]
    pub user_token_account: Account<'info, TokenAccount>,

    pub system_program: Program<'info, System>,
    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
}

// ============ State ============

#[account]
#[derive(InitSpace)]
pub struct FaucetState {
    pub mint: Pubkey,
    pub authority: Pubkey,
    pub total_minted: u64,
    pub bump: u8,
}

// ============ Events ============

#[event]
pub struct FaucetMintEvent {
    pub recipient: Pubkey,
    pub amount: u64,
    pub total_minted: u64,
    pub timestamp: i64,
}

// ============ Errors ============

#[error_code]
pub enum FaucetError {
    #[msg("Invalid mint amount")]
    InvalidAmount,
    #[msg("Amount exceeds maximum faucet limit (10,000 USDC)")]
    ExceedsMaxMint,
}
