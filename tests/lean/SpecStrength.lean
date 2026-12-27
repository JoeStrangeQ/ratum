/-
  SpecStrength: are the public theorem *statements* strong enough to be useful?

  Every property below is derived ONLY from the public theorems in `Ratum/Proofs.lean`,
  never by unfolding the program. If someone weakens a theorem (for example by leaving
  its clock slot unconnected to the Clock syscall), the property stops following from it
  and this file fails to compile. A kernel re-check cannot catch that kind of mistake.

  Checked by `scripts/check-proofs.sh`.
-/
import Ratum.Proofs

namespace Ratum.SpecStrength

open LeanSVM LeanSVM.Verify
open Ratum.Core Ratum.Vault Ratum.Instructions Ratum.Proofs

/-- A withdrawal needs account 0 to sign and to be the vault's stored authority. -/
theorem withdraw_needs_authority (ctx : Ctx) (s s' : SvmState)
    (h : handleWithdraw ctx s = .ok () s') :
    ∃ authority vault : AccountView,
      Ctx.acc ctx 0 s = .ok authority s ∧ Ctx.acc ctx 1 s = .ok vault s ∧
      Account.isSigner authority s = .ok true s ∧
      pubkeyEq (Account.key authority) (Vault.authorityPtr vault) s = .ok true s := by
  obtain ⟨a, v, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _,
    _, _, hA0, hA1, _, _, _, _, _, _, _, _, hSig, hAuth, _⟩ := withdraw_end_to_end ctx s s' h
  exact ⟨a, v, hA0, hA1, hSig, hAuth⟩

/-- A withdrawal from a locked vault read the Clock, and the slot had been reached. -/
theorem withdraw_needs_real_clock (ctx : Ctx) (s s' : SvmState)
    (h : handleWithdraw ctx s = .ok () s') :
    ∃ (vault : AccountView) (unlock : UInt64),
      Ctx.acc ctx 1 s = .ok vault s ∧ Vault.unlockSlot vault s = .ok unlock s ∧
      (unlock = 0 ∨ ∃ now sClk, Clock.slot s = .ok now sClk ∧ now ≥ unlock) := by
  obtain ⟨_, v, _, _, _, _, u, c, _, _, _, _, _, sV, _, _, _, _,
    _, _, _, hA1, _, _, _, _, hClk, _, _, _, _, _, hU, hOpen, _⟩ := withdraw_end_to_end ctx s s' h
  refine ⟨v, u, hA1, hU, ?_⟩
  rcases hClk with h0 | hk
  · exact Or.inl h0
  · exact hOpen.elim Or.inl (fun hge => Or.inr ⟨c, sV, hk, hge⟩)

/-- A withdrawal sends exactly the requested amount, from account 2 to account 3. -/
theorem withdraw_sends_requested_amount (ctx : Ctx) (s s' : SvmState)
    (h : handleWithdraw ctx s = .ok () s') :
    ∃ (vault src dst prog : AccountView) (amount signer : UInt64) (sCpi : SvmState),
      Args.u64 ctx 0 s = .ok amount s ∧ 0 < amount.toNat ∧
      Ctx.acc ctx 1 s = .ok vault s ∧ Ctx.acc ctx 2 s = .ok src s ∧
      Ctx.acc ctx 3 s = .ok dst s ∧ Ctx.acc ctx 4 s = .ok prog s ∧
      Ids.isTOKEN (Account.key prog) s = .ok true s ∧
      Token.transfer prog src dst vault amount signer 1 sCpi = .ok () s' := by
  obtain ⟨_, v, t, d, p, amt, _, _, _, sp, _, _, _, _, _, _, _, sC,
    _, hAmt, _, hA1, hA2, hA3, hA4, _, _, _, hTok, _, _, _, _, _, _, _, _, _, _, _, hPos,
    _, _, _, _, _, _, _, _, hXfer⟩ := withdraw_end_to_end ctx s s' h
  exact ⟨v, t, d, p, amt, sp, sC, hAmt, hPos, hA1, hA2, hA3, hA4, hTok, hXfer⟩

/-- Tokens leave only the vault's own token account, never more than it holds, and
    never back to itself. -/
theorem withdraw_uses_vault_token_account (ctx : Ctx) (s s' : SvmState)
    (h : handleWithdraw ctx s = .ok () s') :
    ∃ (vault src dst : AccountView) (amount bal : UInt64) (sVal : SvmState),
      Args.u64 ctx 0 s = .ok amount s ∧
      Ctx.acc ctx 1 s = .ok vault s ∧ Ctx.acc ctx 2 s = .ok src s ∧ Ctx.acc ctx 3 s = .ok dst s ∧
      pubkeyEq (Account.key src) (Vault.tokenAccountPtr vault) sVal = .ok true sVal ∧
      Token.TokenAccount.amount src sVal = .ok bal sVal ∧ amount.toNat ≤ bal.toNat ∧
      Account.sameKey dst src sVal = .ok false sVal := by
  obtain ⟨_, v, t, d, _, amt, _, _, bal, _, _, _, _, sV, _, _, _, _,
    _, hAmt, _, hA1, hA2, hA3, _, _, _, _, _, _, _, _, _, _, _, _, hKey, _, _, hBal, _,
    hLe, _, hSame, _⟩ := withdraw_end_to_end ctx s s' h
  exact ⟨v, t, d, amt, bal, sV, hAmt, hA1, hA2, hA3, hKey, hBal, hLe, hSame⟩

/-- The vault account is owned by the running program and passes its header check. -/
theorem withdraw_checks_real_program (ctx : Ctx) (s s' : SvmState)
    (h : handleWithdraw ctx s = .ok () s') :
    ∃ (vault : AccountView) (programId : UInt64),
      Ctx.acc ctx 1 s = .ok vault s ∧ Ctx.programId ctx s = .ok programId s ∧
      Vault.requireValid vault programId s = .ok () s := by
  obtain ⟨_, v, _, _, _, _, _, _, _, _, pid, _, _, _, _, _, _, _,
    _, _, _, hA1, _, _, _, hPid, _, _, _, hValid, _⟩ := withdraw_end_to_end ctx s s' h
  exact ⟨v, pid, hA1, hPid, hValid⟩

/-- A permanent honeypot cannot be withdrawn from at any slot below `UInt64.max`. -/
theorem permanent_honeypot_stays_locked (ctx : Ctx) (s sClk s' : SvmState)
    (vault : AccountView) (now : UInt64)
    (hVault : Ctx.acc ctx 1 s = .ok vault s)
    (hMax : Vault.unlockSlot vault s = .ok 0xffffffffffffffff s)
    (hClock : Clock.slot s = .ok now sClk) (hNow : now < 0xffffffffffffffff) :
    handleWithdraw ctx s ≠ .ok () s' :=
  honeypot_unwithdrawable ctx s sClk vault _ now hVault hMax hClock hNow s'

/-- `Init` stores the caller's own accounts and the unlock slot they asked for. -/
theorem init_records_request (ctx : Ctx) (s s' : SvmState)
    (h : handleInit ctx s = .ok () s') :
    ∃ (authority vault ta : AccountView) (unlock : UInt64) (bump : UInt8) (s1 : SvmState),
      Args.u64 ctx 0 s = .ok unlock s ∧
      Ctx.acc ctx 0 s = .ok authority s ∧ Ctx.acc ctx 1 s = .ok vault s ∧
      Ctx.acc ctx 2 s = .ok ta s ∧ Account.isSigner authority s = .ok true s ∧
      Vault.write vault (Account.key authority) (Account.key ta) unlock bump s1 = .ok () s' := by
  obtain ⟨a, v, t, _, _, u, _, _, _, _, b, _, _, _, _, _, sC,
    _, hU, hA0, hA1, hA2, _, _, _, hSig, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _,
    hWrite⟩ := init_end_to_end ctx s s' h
  exact ⟨a, v, t, u, b, sC, hU, hA0, hA1, hA2, hSig, hWrite⟩

/-- `Init` accepts only an empty vault account, and a token account that the vault owns
    and that has no delegate and no close authority. -/
theorem init_rejects_reuse_and_backdoors (ctx : Ctx) (s s' : SvmState)
    (h : handleInit ctx s = .ok () s') :
    ∃ (vault ta : AccountView) (s1 : SvmState),
      Ctx.acc ctx 1 s = .ok vault s ∧ Ctx.acc ctx 2 s = .ok ta s ∧
      Account.dataLen vault s1 = .ok 0 s1 ∧ Account.lamports vault s1 = .ok 0 s1 ∧
      pubkeyEq (Token.TokenAccount.owner ta) (Account.key vault) s1 = .ok true s1 ∧
      Token.TokenAccount.delegateTag ta s1 = .ok 0 s1 ∧
      Token.TokenAccount.closeAuthorityTag ta s1 = .ok 0 s1 := by
  obtain ⟨_, v, t, _, _, _, _, _, _, _, _, _, _, sP, _, _, _,
    _, _, _, hA1, hA2, _, _, _, _, _, _, _, _, _, hLen, hLam, _, _, _, _, _, hOwn, hDel, _, hClose,
    _⟩ := init_end_to_end ctx s s' h
  exact ⟨v, t, sP, hA1, hA2, hLen, hLam, hOwn, hDel, hClose⟩

/-- The SPL transfer lists source first, destination second, and the signer third. -/
theorem transfer_direction (prog src dst auth : AccountView) (amount signers n : UInt64)
    (s s' : SvmState) (h : Token.transfer prog src dst auth amount signers n s = .ok () s') :
    ∃ (l : Ptr) (s1 s2 s3 s4 : SvmState),
      CpiList.set l 0 src true false s1 = .ok () s2 ∧
      CpiList.set l 1 dst true false s2 = .ok () s3 ∧
      CpiList.set l 2 auth false true s3 = .ok () s4 := by
  obtain ⟨l, _, s1, s2, s3, s4, _, _, _, h0, h1, h2, _⟩ :=
    token_transfer_wire_exact prog src dst auth amount signers n s s' h
  exact ⟨l, s1, s2, s3, s4, h0, h1, h2⟩

end Ratum.SpecStrength
