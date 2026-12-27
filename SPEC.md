# Ratum Minimal Specification (v0.2 — Percolator Style)

Radical minimalism: **2 instructions, 1 account (81 bytes), 8 error codes, 7 public theorems.**
Depositing requires **no** program instruction — anyone transfers SPL tokens directly to `token_account` via standard SPL Token `Transfer`.

## 1. Constants

- **SPL Token Program ID:** `TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA`
- **System Program ID:** `11111111111111111111111111111111`

## 2. Account Layout: `Vault` (81 bytes)

PDA seeds: `["vault", authority (32), token_account (32)]`

| Offset | Size | Field | Type | Notes |
|---:|---:|---|---|---|
| 0 | 8 | `disc` | `u64` LE | `0x3230304d55544152` (`b"RATUM002"`) |
| 8 | 32 | `authority` | `Pubkey` | Owner / sponsor |
| 40 | 32 | `token_account` | `Pubkey` | SPL Token account owned by `vault_pda` |
| 72 | 8 | `unlock_slot` | `u64` LE | `0` = Standard Vault, `> 0` = Timed Honeypot, `u64::MAX` = Permanent Honeypot |
| 80 | 1 | `bump` | `u8` | Canonical PDA bump |

Total size: **81 bytes**.

## 3. Instructions (2 Total)

### 3.1 `Init`
- **Discriminator:** `0x3254494e49544c56` (`b"VLTINIT2"`)
- **Data (16 bytes):** `disc (8)` | `unlock_slot (u64 LE, 8)`
- **Accounts (5):**
  0. `authority` (signer, writable, payer)
  1. `vault_pda` (writable, uninitialized)
  2. `token_account` (readonly, SPL Token account owned by `vault_pda`, len == 165, `state == 1`, `delegate_option == 0`, `close_authority_option == 0`)
  3. `token_program` (readonly, `SPL_TOKEN_PROGRAM_ID`)
  4. `system_program` (readonly, `SYSTEM_PROGRAM_ID`)
- **Behavior:**
  1. Require data len == 16, `authority` is signer, `token_program == SPL_TOKEN`, `system_program == SYSTEM`.
  2. Derive canonical PDA `["vault", authority, token_account]` and require `vault_pda.key == pda`.
  3. Require `vault_pda` is uninitialized (`data_len == 0`, `lamports == 0`, `owner == SYSTEM`).
  4. Validate `token_account` (SPL Token owned, len == 165, `owner == vault_pda`, `state == 1`, `delegate == None`, `close_authority == None`).
  5. CPI `SystemProgram::CreateAccount` (81 bytes, rent-exempt, signed by PDA seeds) and write `Vault`.

### 3.2 `Withdraw`
- **Discriminator:** `0x3257524448544957` (`b"WITHDRW2"`)
- **Data (16 bytes):** `disc (8)` | `amount (u64 LE, 8)`
- **Accounts (5):**
  0. `authority` (signer)
  1. `vault_pda` (readonly, owned by this program, len == 81, `disc == RATUM002`)
  2. `token_account` (writable, key == `vault.token_account`, SPL Token owned, len == 165)
  3. `dest_token_account` (writable, key != `token_account`)
  4. `token_program` (readonly, `SPL_TOKEN_PROGRAM_ID`)
- **Behavior:**
  1. Require data len == 16, `amount > 0`, `token_program == SPL_TOKEN`.
  2. Validate `vault_pda` (owner == `ctx.programId`, len == 81, `disc == RATUM002`).
  3. Require `authority` is signer AND `authority.key == vault.authority`.
  4. If `vault.unlock_slot > 0`, read `Clock` sysvar and require `clock.slot >= vault.unlock_slot`.
  5. Require `token_account.key == vault.token_account`, `token_account.owner == SPL_TOKEN`, `token_account.len == 165`, `token_account.amount >= amount`, and `dest_token_account.key != token_account.key`.
  6. Verify `vault_pda.key` matches `create_program_address(["vault", vault.authority, vault.token_account, vault.bump])`.
  7. CPI SPL Token `Transfer` (`token_account` -> `dest_token_account`, authority = `vault_pda`, `amount`) signed by PDA seeds.

## 4. Custom Error Codes (8 Total)

| Code | Name | Meaning |
|---:|---|---|
| 6000 | `BadData` | Wrong instruction data length, unknown discriminator, or `amount == 0` |
| 6001 | `BadPda` | PDA does not match canonical derivation |
| 6002 | `AlreadyInit` | `vault_pda` is already initialized |
| 6003 | `BadVault` | Wrong vault owner, length != 81, or bad discriminator |
| 6004 | `Unauthorized` | Missing signer or `authority != vault.authority` |
| 6005 | `Locked` | `clock.slot < vault.unlock_slot` |
| 6006 | `BadToken` | Token account mismatch, backdoor delegate/close_authority, `dest == src`, or insufficient balance |
| 6007 | `BadProgram` | Wrong SPL Token or System program ID |

## 5. Formal Verification Surface (1 File, 7 Public Theorems)

All proofs live in a single file `Ratum/Proofs.lean` (`0 sorry`, standard Lean axioms only):

1. `entrypoint_only_init_or_withdraw` — A successful entrypoint call ran `Init` or `Withdraw`.
2. `withdraw_end_to_end` — A successful `Withdraw` passed its length, signer, authority, lock, amount, destination, program ID and PDA checks and ended in the `Token.transfer` CPI. The accounts are transaction accounts 0-4, the amount is the instruction argument, and the slot is the value returned by the Clock syscall.
3. `honeypot_unwithdrawable` — `Withdraw` cannot succeed while the Clock slot is below the stored `unlock_slot`.
4. `init_end_to_end` — A successful `Init` passed its length, signer, program ID, uninitialized-vault, token account and PDA checks, then created the 81-byte `Vault` and wrote the caller's accounts and requested `unlock_slot`.
5. `vault_write_exact_readback` — All five `Vault` fields read back exactly as written, and memory outside the 81 bytes is unchanged.
6. `token_transfer_wire_exact` — The SPL Token `Transfer` data is exactly 9 bytes (tag `3`, then `amount` as little-endian `u64`), and its accounts are source, destination, signing vault, in that order.
7. `pda_seeds_injective` — Distinct (authority, token account) pairs give distinct seed bytes.

`tests/lean/SpecStrength.lean` derives 9 user-facing properties from these statements alone, so weakening a statement fails the build.
