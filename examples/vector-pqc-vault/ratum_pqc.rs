//! End-to-end Post-Quantum Ratum Vault test with Blueshift Vector 2.0:
//! 1. Create a Vector 2.0 account controlled by Ed25519.
//! 2. Initialize a Ratum vault (certified `build/ratum.so`, 9,880 B) with
//!    `Vault.authority = vector_account.system_address()` via Vector Passthrough.
//! 3. Deposit SPL tokens into the vault.
//! 4. Verify timelock rejects early withdraw (`ERR_LOCKED = 6005`).
//! 5. Migrate the Vector account from Ed25519 -> ML-DSA-44 (FIPS 204 post-quantum)
//!    while keeping the exact same `address()` and `system_address()`.
//! 6. Verify the old Ed25519 key is rejected after migration.
//! 7. Withdraw all SPL tokens from the Ratum vault signed with ML-DSA-44.
//!
//! Runs against BOTH Ratum Mainnet (`raTm2F2agsf3k66D9daJbbF65LcdYvopt166dasnWGe`)
//! and Ratum Devnet (`A4Upp78sJ5fncc2iAst677aw1Ct7dvMxHq3hNTHczbGA`) program IDs.

use std::str::FromStr;

use ed25519_dalek::SigningKey;
use fips204::{
    ml_dsa_44,
    traits::{KeyGen, SerDes, Signer},
};
use mollusk_svm::{
    program::{create_program_account_loader_v3, keyed_account_for_system_program},
    result::types::TransactionProgramResult::{Failure, Success},
};
use solana_account::Account;
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};
use solana_program_error::ProgramError;
use vector_signer::{execute, signed, Options};
use vector_testing::AnyKey;

use crate::common::{at, build_vector_account, process_transaction, stored, with_state_len, NONCE};
use crate::keys::{
    ed25519, signature_len, Owner, ED25519, MLDSA44, MLDSA44_IDENTITY_LEN,
};

const RATUM_MAINNET_ID: &str = "raTm2F2agsf3k66D9daJbbF65LcdYvopt166dasnWGe";
const RATUM_DEVNET_ID: &str = "A4Upp78sJ5fncc2iAst677aw1Ct7dvMxHq3hNTHczbGA";
const SPL_TOKEN_ID_STR: &str = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";

const VAULT_LEN: usize = 81;
const VAULT_DISC: u64 = 0x3230_304d_5554_4152; // b"RATUM002"
const DISC_INIT: u64 = 0x3254_494e_4954_4c56; // b"VLTINIT2"
const DISC_WITHDRAW: u64 = 0x3257_5244_4854_4957; // b"WITHDRW2"
const ERR_LOCKED: u32 = 6005;

fn spl_token_id() -> Address {
    Address::from_str(SPL_TOKEN_ID_STR).unwrap()
}

fn system_program_id() -> Address {
    Address::default()
}

fn elf_stem(env_key: &str, default_stem: &str) -> String {
    let raw = std::env::var(env_key).unwrap_or_else(|_| default_stem.to_string());
    raw.strip_suffix(".so").unwrap_or(&raw).to_string()
}

fn mldsa44_owner(seed: u8) -> Owner<'static> {
    let (public_key, key) = ml_dsa_44::KG::keygen_from_seed(&[seed; 32]);
    let identity = public_key.into_bytes();
    let any_key = AnyKey {
        identity_len: MLDSA44_IDENTITY_LEN,
        ..AnyKey::new(MLDSA44, &identity, signature_len(&MLDSA44))
    };
    Owner::new(any_key, move |digest| {
        Ok(key
            .try_sign_with_seed(&[0; 32], &signed(digest), &[])?
            .to_vec())
    })
}

fn pack_spl_mint(mint_authority: &Address, decimals: u8) -> Vec<u8> {
    let mut data = vec![0u8; 82];
    data[0..4].copy_from_slice(&1u32.to_le_bytes()); // COption::Some
    data[4..36].copy_from_slice(mint_authority.as_ref());
    data[44] = decimals;
    data[45] = 1; // is_initialized = true
    data
}

fn pack_spl_token_account(mint: &Address, owner: &Address, amount: u64) -> Vec<u8> {
    let mut data = vec![0u8; 165];
    data[0..32].copy_from_slice(mint.as_ref());
    data[32..64].copy_from_slice(owner.as_ref());
    data[64..72].copy_from_slice(&amount.to_le_bytes());
    data[108] = 1; // AccountState::Initialized
    data
}

fn unpack_spl_token_amount(data: &[u8]) -> u64 {
    u64::from_le_bytes(data[64..72].try_into().unwrap())
}

fn ix_ratum_init(
    ratum_id: Address,
    authority: Address,
    vault_pda: Address,
    token_account: Address,
    unlock_slot: u64,
) -> Instruction {
    let mut data = Vec::with_capacity(16);
    data.extend_from_slice(&DISC_INIT.to_le_bytes());
    data.extend_from_slice(&unlock_slot.to_le_bytes());
    Instruction {
        program_id: ratum_id,
        accounts: vec![
            AccountMeta::new(authority, true),
            AccountMeta::new(vault_pda, false),
            AccountMeta::new_readonly(token_account, false),
            AccountMeta::new_readonly(spl_token_id(), false),
            AccountMeta::new_readonly(system_program_id(), false),
        ],
        data,
    }
}

fn ix_ratum_withdraw(
    ratum_id: Address,
    authority: Address,
    vault_pda: Address,
    token_account: Address,
    dest_token_account: Address,
    amount: u64,
) -> Instruction {
    let mut data = Vec::with_capacity(16);
    data.extend_from_slice(&DISC_WITHDRAW.to_le_bytes());
    data.extend_from_slice(&amount.to_le_bytes());
    Instruction {
        program_id: ratum_id,
        accounts: vec![
            AccountMeta::new_readonly(authority, true),
            AccountMeta::new_readonly(vault_pda, false),
            AccountMeta::new(token_account, false),
            AccountMeta::new(dest_token_account, false),
            AccountMeta::new_readonly(spl_token_id(), false),
        ],
        data,
    }
}

fn ix_spl_transfer(src: Address, dst: Address, owner: Address, amount: u64) -> Instruction {
    let mut data = Vec::with_capacity(9);
    data.push(3u8);
    data.extend_from_slice(&amount.to_le_bytes());
    Instruction {
        program_id: spl_token_id(),
        accounts: vec![
            AccountMeta::new(src, false),
            AccountMeta::new(dst, false),
            AccountMeta::new_readonly(owner, true),
        ],
        data,
    }
}

fn run_pqc_vault_lifecycle(label: &str, ratum_id_str: &str) {
    let ratum_id = Address::from_str(ratum_id_str).unwrap();
    let spl_token = spl_token_id();
    let sys_prog = system_program_id();

    let ratum_elf = elf_stem("RATUM_SO", "verifiers/ratum");
    let spl_token_elf = elf_stem("SPL_TOKEN_SO", "verifiers/spl_token");

    // Load Mollusk with Vector + Verifiers + SPL Token ELF + certified build/ratum.so
    let mut mollusk = at(50);
    mollusk.compute_budget.compute_unit_limit = 1_400_000;
    mollusk.add_program(&spl_token, &spl_token_elf);
    mollusk.add_program(&ratum_id, &ratum_elf);

    // 1. Start with a Vector 2.0 account controlled by Ed25519
    let ed_sk = SigningKey::from_bytes(&[7u8; 32]);
    let mut ed_owner = ed25519(&ed_sk);
    let vector_addr = ed_owner.account.address();
    let system_addr = ed_owner.account.system_address();
    let payer = Address::new_unique();
    let depositor = Address::new_unique();

    // Derive Ratum Vault PDA using `system_addr` as `Vault.authority`
    let mint = Address::new_unique();
    let vault_token = Address::new_unique();
    let depositor_token = Address::new_unique();
    let dest_token = Address::new_unique();
    let (vault_pda, expected_bump) = Address::find_program_address(
        &[b"vault", system_addr.as_ref(), vault_token.as_ref()],
        &ratum_id,
    );

    let key = ed_owner.account.key();
    let vector_acc = with_state_len(
        build_vector_account(
            NONCE,
            &key.verifier,
            &key.identity,
            50_000_000,
            &stored(at(50), &ed_owner.account),
        ),
        key.state_len,
    );

    let mut accounts: Vec<(Address, Account)> = vec![
        (vector_addr, vector_acc),
        (system_addr, Account::new(10_000_000, 0, &sys_prog)),
        (payer, Account::new(10_000_000_000, 0, &sys_prog)),
        (depositor, Account::new(10_000_000, 0, &sys_prog)),
        (vault_pda, Account::default()),
        (
            mint,
            Account {
                lamports: 10_000_000,
                data: pack_spl_mint(&depositor, 6),
                owner: spl_token,
                executable: false,
                rent_epoch: 0,
            },
        ),
        (
            vault_token,
            Account {
                lamports: 10_000_000,
                data: pack_spl_token_account(&mint, &vault_pda, 0),
                owner: spl_token,
                executable: false,
                rent_epoch: 0,
            },
        ),
        (
            depositor_token,
            Account {
                lamports: 10_000_000,
                data: pack_spl_token_account(&mint, &depositor, 1_000_000),
                owner: spl_token,
                executable: false,
                rent_epoch: 0,
            },
        ),
        (
            dest_token,
            Account {
                lamports: 10_000_000,
                data: pack_spl_token_account(&mint, &payer, 0),
                owner: spl_token,
                executable: false,
                rent_epoch: 0,
            },
        ),
        keyed_account_for_system_program(),
        (spl_token, create_program_account_loader_v3(&spl_token)),
        (ratum_id, create_program_account_loader_v3(&ratum_id)),
        (ED25519, create_program_account_loader_v3(&ED25519)),
        (MLDSA44, create_program_account_loader_v3(&MLDSA44)),
    ];

    let get_nonce = |accs: &[(Address, Account)]| -> [u8; 32] {
        accs.iter()
            .find(|(k, _)| *k == vector_addr)
            .unwrap()
            .1
            .data[..32]
            .try_into()
            .unwrap()
    };

    // 2. Ratum::Init(unlock_slot = 100) via Vector Passthrough signed by Ed25519
    let init_ix = ix_ratum_init(ratum_id, system_addr, vault_pda, vault_token, 100);
    let init_exec = execute(
        &mut [ed_owner.at(get_nonce(&accounts))],
        &payer,
        &[init_ix],
        &Options::default(),
    )
    .unwrap();
    let res = process_transaction(&mollusk, &init_exec.instructions, &accounts, &[]);
    assert_eq!(
        res.program_result, Success,
        "[{label}] Ratum::Init via Vector (Ed25519) failed: {:?}",
        res.program_result
    );
    println!(
        "[{label}] 1. Ratum::Init via Vector (Ed25519) PASSED ({} CUs)",
        res.compute_units_consumed
    );
    accounts = res.resulting_accounts;

    // Verify exact 81-byte Vault layout on-chain
    let vault_acc = &accounts.iter().find(|(k, _)| *k == vault_pda).unwrap().1;
    assert_eq!(vault_acc.data.len(), VAULT_LEN);
    assert_eq!(
        u64::from_le_bytes(vault_acc.data[0..8].try_into().unwrap()),
        VAULT_DISC
    );
    assert_eq!(&vault_acc.data[8..40], system_addr.as_ref());
    assert_eq!(&vault_acc.data[40..72], vault_token.as_ref());
    assert_eq!(
        u64::from_le_bytes(vault_acc.data[72..80].try_into().unwrap()),
        100
    );
    assert_eq!(vault_acc.data[80], expected_bump);

    // 3. Permissionless SPL Token Deposit (1,000,000 units)
    let dep_ix = ix_spl_transfer(depositor_token, vault_token, depositor, 1_000_000);
    let res = process_transaction(&mollusk, &[dep_ix], &accounts, &[]);
    assert_eq!(res.program_result, Success, "[{label}] Deposit failed");
    accounts = res.resulting_accounts;
    assert_eq!(
        unpack_spl_token_amount(&accounts.iter().find(|(k, _)| *k == vault_token).unwrap().1.data),
        1_000_000
    );
    println!("[{label}] 2. SPL Token Deposit (1,000,000 units) PASSED");

    // 4. Negative test: Timelock rejects withdraw at slot 50 (< 100) with ERR_LOCKED (6005)
    let early_wd = ix_ratum_withdraw(
        ratum_id,
        system_addr,
        vault_pda,
        vault_token,
        dest_token,
        1_000_000,
    );
    let early_exec = execute(
        &mut [ed_owner.at(get_nonce(&accounts))],
        &payer,
        &[early_wd],
        &Options::default(),
    )
    .unwrap();
    let res = process_transaction(&mollusk, &early_exec.instructions, &accounts, &[]);
    assert!(
        matches!(res.program_result, Failure(_, ProgramError::Custom(ERR_LOCKED))),
        "[{label}] Expected ERR_LOCKED (6005), got {:?}",
        res.program_result
    );
    println!("[{label}] 3. Timelock enforcement at slot 50 PASSED (rejected with ERR_LOCKED=6005)");

    // 5. Migrate Vector account: Ed25519 -> ML-DSA-44 (FIPS 204 post-quantum)
    let mut pq_owner = mldsa44_owner(42);
    pq_owner.account = vector_signer::Account::from_address(vector_addr, pq_owner.account.key().clone());
    assert_eq!(pq_owner.account.address(), vector_addr);
    assert_eq!(pq_owner.account.system_address(), system_addr);

    let migrate_ixs = pq_owner.account.migrate(&payer, pq_owner.account.key());
    let migrate_exec = execute(
        &mut [ed_owner.at(get_nonce(&accounts))],
        &payer,
        &migrate_ixs[..1],
        &Options {
            after: &migrate_ixs[1..],
            ..Options::default()
        },
    )
    .unwrap();
    let res = process_transaction(&mollusk, &migrate_exec.instructions, &accounts, &[]);
    assert_eq!(
        res.program_result, Success,
        "[{label}] Migrate Ed25519 -> ML-DSA-44 failed: {:?}",
        res.program_result
    );
    println!(
        "[{label}] 4. Vector Migrate (Ed25519 -> ML-DSA-44 FIPS 204) PASSED ({} CUs) -- Vault.authority unchanged!",
        res.compute_units_consumed
    );
    accounts = res.resulting_accounts;

    // 6. Warp to slot 100 (unlocked) and prove the OLD Ed25519 key is now rejected
    mollusk.warp_to_slot(100);
    let old_key_wd = ix_ratum_withdraw(
        ratum_id,
        system_addr,
        vault_pda,
        vault_token,
        dest_token,
        1_000_000,
    );
    let old_key_exec = execute(
        &mut [ed_owner.at(get_nonce(&accounts))],
        &payer,
        &[old_key_wd],
        &Options::default(),
    )
    .unwrap();
    let res = process_transaction(&mollusk, &old_key_exec.instructions, &accounts, &[]);
    assert!(
        matches!(res.program_result, Failure(_, _)),
        "[{label}] Old Ed25519 key MUST fail after ML-DSA-44 migration!"
    );
    println!("[{label}] 5. Old Ed25519 key rejected post-migration PASSED");

    // 7. Withdraw all 1,000,000 tokens from Ratum vault signed with ML-DSA-44 (FIPS 204)
    let pq_wd = ix_ratum_withdraw(
        ratum_id,
        system_addr,
        vault_pda,
        vault_token,
        dest_token,
        1_000_000,
    );
    let pq_exec = execute(
        &mut [pq_owner.at(get_nonce(&accounts))],
        &payer,
        &[pq_wd],
        &Options::default(),
    )
    .unwrap();
    let res = process_transaction(&mollusk, &pq_exec.instructions, &accounts, &[]);
    assert_eq!(
        res.program_result, Success,
        "[{label}] Post-Quantum ML-DSA-44 Ratum::Withdraw failed: {:?}",
        res.program_result
    );
    accounts = res.resulting_accounts;
    assert_eq!(
        unpack_spl_token_amount(&accounts.iter().find(|(k, _)| *k == vault_token).unwrap().1.data),
        0
    );
    assert_eq!(
        unpack_spl_token_amount(&accounts.iter().find(|(k, _)| *k == dest_token).unwrap().1.data),
        1_000_000
    );
    println!(
        "[{label}] 6. Ratum::Withdraw signed by ML-DSA-44 (FIPS 204, 2,420 B sig) PASSED ({} CUs)!",
        res.compute_units_consumed
    );
}

#[test]
fn ratum_mainnet_pqc_vector_ed25519_to_mldsa44() {
    run_pqc_vault_lifecycle("MAINNET raTm2...snWGe", RATUM_MAINNET_ID);
}

#[test]
fn ratum_devnet_pqc_vector_ed25519_to_mldsa44() {
    run_pqc_vault_lifecycle("DEVNET A4Upp...zbGA", RATUM_DEVNET_ID);
}
