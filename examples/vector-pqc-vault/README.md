# Post-Quantum Ratum Vaults via Blueshift Vector 2.0

Ratum's burned, immutable Lean 4 Mainnet program (`raTm2F2agsf3k66D9daJbbF65LcdYvopt166dasnWGe`, `9,880 B`, SHA-256 `52063ab9e9f1ffcdba172453d20193ca8aa9329f1ac941c3a1529a2f75f08b81`) checks Solana's native `Account.is_signer` and hardcodes zero Ed25519 assumptions.

That means **any** [Blueshift Vector 2.0](https://github.com/blueshift-gg/vector) smart account can control a Ratum vault with **zero L1 program changes**:

1. Use Vector's **`account.systemAddress`** (a zero-data System-owned PDA that Vector signs for via `Passthrough` CPI) as `Ratum::Vault.authority`.
2. Initialize a timelocked Ratum vault using an **Ed25519** key today.
3. Call `account.migrate(feePayer, mldsa44(pk))` to upgrade the Vector account to **ML-DSA-44 (FIPS 204 post-quantum)**.
4. Both `account.address` and `account.systemAddress` stay identical, so the locked Ratum vault automatically becomes post-quantum protected without moving tokens or upgrading `raTm2...snWGe`.

> [!NOTE]
> Vector 2.0 is currently in audit and not yet deployed on Solana Devnet or Mainnet (`vectorcLBXJ2TuoKuUygkEi6FWqvBnbHDEDWoYamfjV`). This test executes against the real compiled `build/ratum.so`, `vector_program.so`, `ed25519.so`, `mldsa44.so`, and SPL Token ELFs in Mollusk SVM.

## Measured Results (Mollusk SVM)

Tested against the certified `build/ratum.so` (`9,880 B`) at both Mainnet (`raTm2...snWGe`) and Devnet (`A4Upp...zbGA`) program IDs:

| Step | Action | Mainnet ID | Devnet ID |
|---|---|---|---|
| 1 | `Ratum::Init(unlock_slot=100)` via Vector `Passthrough` (`Ed25519`) | PASSED (`14,114 CUs`) | PASSED (`12,618 CUs`) |
| 2 | Permissionless SPL Token deposit (`1,000,000` units) | PASSED | PASSED |
| 3 | Early withdraw at `slot = 50` (`< 100`) | REJECTED (`ERR_LOCKED=6005`) | REJECTED (`ERR_LOCKED=6005`) |
| 4 | `Vector::Migrate(Ed25519 -> ML-DSA-44 FIPS 204)` | PASSED (`1,128,612 CUs`) | PASSED (`1,128,613 CUs`) |
| 5 | Old `Ed25519` key withdraw attempt at `slot = 100` | REJECTED | REJECTED |
| 6 | `Ratum::Withdraw(1,000,000)` signed by **ML-DSA-44 (2,420 B sig)** | PASSED (`267,979 CUs`) | PASSED (`267,993 CUs`) |

Breakdown of the `267,979 CU` ML-DSA-44 withdrawal on `raTm2...snWGe`:
- `259,151 CUs` — `MLDSA44` signature verification
- `1,518 CUs` — Vector `Advance`
- `7,310 CUs` — Vector `Passthrough` (includes `3,690 CUs` Ratum `Withdraw` + `76 CUs` SPL Token CPI)

## Reproduce Locally

```bash
# 1. Clone Blueshift Vector 2.0 and build the sBPF v3 program
git clone --depth 1 https://github.com/blueshift-gg/vector.git /tmp/vector
cd /tmp/vector
cargo build-sbf --arch v3 --manifest-path programs/vector/Cargo.toml

# 2. Dump the live Mainnet Ratum ELF + SPL Token ELF (no Lean toolchain required)
solana program dump --url https://api.mainnet-beta.solana.com \
  raTm2F2agsf3k66D9daJbbF65LcdYvopt166dasnWGe /tmp/ratum.so
solana program dump --url https://api.devnet.solana.com \
  TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA /tmp/spl_token.so

# 3. Copy this test into Vector's Mollusk test suite
cp /path/to/ratum/examples/vector-pqc-vault/ratum_pqc.rs tests/ratum_pqc.rs
printf '\n#[cfg(test)]\nmod ratum_pqc;\n' >> tests/lib.rs

# 4. Run against the live certified Mainnet ELF (SHA-256: 52063ab9...f08b81)
RATUM_SO=/tmp/ratum.so \
SPL_TOKEN_SO=/tmp/spl_token.so \
cargo +1.97.1 test -p vector-tests ratum_pqc -- --nocapture
```
