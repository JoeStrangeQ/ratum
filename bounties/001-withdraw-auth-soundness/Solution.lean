import Challenge

namespace Ratum.Bounties.WithdrawAuthSoundness

theorem withdraw_requires_authority_signer : Statement := by
  intro inp h
  simp only [withdrawAuthChecks, Bool.and_eq_true] at h
  obtain ⟨⟨⟨⟨⟨h1, h2⟩, h3⟩, h4⟩, h5⟩, h6⟩ := h
  exact ⟨h5, ByteArray.ext (beq_iff_eq.mp h6), ByteArray.ext (beq_iff_eq.mp h2),
    beq_iff_eq.mp h3, beq_iff_eq.mp h4, by simpa using h1⟩

/-- Submitted claim structure required by `Challenge.lean`. -/
theorem claim : Claim := ⟨withdraw_requires_authority_signer⟩

end Ratum.Bounties.WithdrawAuthSoundness
