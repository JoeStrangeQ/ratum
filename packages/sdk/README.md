# `ratum-sdk`

Minimal, zero-bloat TypeScript SDK for **Ratum** (`raTm2F2agsf3k66D9daJbbF65LcdYvopt166dasnWGe`) — an immutable, zero-fee SPL Token vault compiled from Lean 4 to certified Solana sBPF v3 (`9,880 B`, 7/7 proofs, Apache-2.0).

- **Runtime dependencies:** `@solana/web3.js` only.
- **On-chain program (Mainnet, immutable):** `raTm2F2agsf3k66D9daJbbF65LcdYvopt166dasnWGe`
- **Source & proofs:** https://github.com/JoeStrangeQ/ratum

## Install

```bash
npm install ratum-sdk @solana/web3.js
```

## Quickstart

```ts
import { Connection, Keypair, PublicKey, Transaction } from "@solana/web3.js";
import {
  RATUM_PROGRAM_ID,
  buildCreateVaultInstructions,
  buildWithdrawInstruction,
  fetchVaultsByAuthority,
} from "ratum-sdk";

const connection = new Connection("https://api.mainnet-beta.solana.com", "confirmed");

// 1. Discover all Ratum vaults for an authority (with live SPL balances)
const vaults = await fetchVaultsByAuthority(connection, authorityPubkey);

// 2. Atomically create & initialize a new vault in 1 transaction
// unlockSlot = 0n (standard), >0n (timed), or U64_MAX (permanent honeypot)
const { instructions, vaultPda, tokenAccountKeypair } =
  await buildCreateVaultInstructions(connection, {
    authority: payer.publicKey,
    mint: new PublicKey("EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v"),
    unlockSlot: 0n,
  });

// 3. Withdraw SPL tokens (enforces signer == authority && clock.slot >= unlockSlot)
const withdrawIx = buildWithdrawInstruction({
  authority: payer.publicKey,
  vaultPda,
  vaultTokenAccount: tokenAccountKeypair.publicKey,
  destinationTokenAccount: destAta,
  amount: 1_000_000n,
});
```

## License

Apache-2.0
