# Independent Multi-Kernel Verification (`Ratum.Proofs`)

To eliminate single-kernel and compiler/runtime trust assumptions (C++ kernel bugs, `.olean` tampering, Lean runtime/bignum bugs, or metaprogramming exploits), Ratum's 7 public theorems in [`Ratum/Proofs.lean`](../Ratum/Proofs.lean) were independently verified across **five separate kernel implementations** plus full fresh environment replay (`leanprover/lean4:v4.36.0`).

> For static proof-slop / vacuity analysis (`for-all-dev/forensics`), see [`docs/FORENSICS_AUDIT.md`](FORENSICS_AUDIT.md).

> Last run: 2026-12-27, after the theorem statements were strengthened. `lean4lean` was built from source at its Lean `v4.36.0` commit (`23fd034`).
>
> These kernels confirm that each proof matches its statement. They cannot tell whether a statement is strong enough to be useful; [`tests/lean/SpecStrength.lean`](../tests/lean/SpecStrength.lean) checks that.

## Verification Matrix (5 Independent Kernels, Zero Duplicate Checks)

| Independent Verifier | What It Proves | Scope & Timing | Result |
|---|---|---|---|
| **[`leanchecker --fresh`](https://github.com/leanprover/lean4)** (Lean Core C++ Replay Kernel) | Replays every compiled `.olean` from scratch through a fresh kernel instance; rules out `.olean` / metaprogramming tampering | Full `255`-module transitive closure of `Ratum.Proofs` (`4m16s`) | **PASSED (exit `0`)** |
| **[`nanoda`](https://github.com/ammkrn/nanoda_lib)** + [`lean4export`](https://github.com/leanprover/lean4export) (Clean-Room **Rust** Kernel) | Exports all 7 public theorems (`18 MB` wire export) and re-type-checks every proof in an independent kernel written from scratch in **Rust** (`unpermitted_axiom_hard_error: true`, strictly `[propext, Classical.choice, Quot.sound]`) | All `7/7` public theorems in `Ratum.Proofs` (`3,697` declarations checked) | **PASSED (exit `0`)** |
| **[`lean4lean`](https://github.com/digama0/lean4lean)** (Self-Hosted **Lean-in-Lean** Kernel by Mario Carneiro) | Independently type-checks every declaration in a separate kernel written entirely in Lean 4 | All `104` declarations in `Ratum.Proofs` (`1.07s`) | **PASSED (exit `0`)** |
| **[`con-leche`](https://github.com/leanprover/con-leche)** (Lean FRO **Consistency-Proven** External Kernel) | Checks the exported proof graph in `--verified` mode covered by `con-leche`'s own formal consistency proof | All `3,360` exported declarations | **PASSED (exit `0`)** |
| **[`con-ron`](https://github.com/leanprover/con-ron)** (Lean FRO **Aeneas-Refined Rust** Port of `con-leche`) | Re-checks the same `--verified` soundness model on a **Rust** compiler/runtime/allocator, eliminating Lean compiler & bignum runtime bugs | All `3,360` exported declarations | **PASSED (exit `0`)** |

## Reproduce Locally

```bash
# 1. Fresh full-environment kernel replay (Lean core C++)
lake env leanchecker --fresh Ratum.Proofs

# 2. Export all 7 public theorems (18 MB wire format)
lake env lean4export Ratum.Proofs -- \
  Ratum.Proofs.entrypoint_only_init_or_withdraw \
  Ratum.Proofs.withdraw_end_to_end \
  Ratum.Proofs.honeypot_unwithdrawable \
  Ratum.Proofs.init_end_to_end \
  Ratum.Proofs.vault_write_exact_readback \
  Ratum.Proofs.token_transfer_wire_exact \
  Ratum.Proofs.pda_seeds_injective > ratum-proofs.export

# 3. Clean-room Rust kernel (ammkrn/nanoda_lib)
nanoda_bin nanoda-config.json

# 4. Independent Lean-in-Lean kernel (digama0/lean4lean)
lake env lean4lean Ratum.Proofs

# 5. Consistency-proven external kernel (leanprover/con-leche)
con-leche --verified ratum-proofs.export

# 6. Aeneas-refined Rust port of con-leche (leanprover/con-ron)
con-ron --verified ratum-proofs.export
```
