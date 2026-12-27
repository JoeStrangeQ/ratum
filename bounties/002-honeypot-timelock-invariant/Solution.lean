import Challenge

namespace Ratum.Bounties.HoneypotTimelockInvariant

theorem honeypot_locked_before_unlock_slot : Statement := by
  constructor
  · intro u c hc
    simp only [timelockAllowsWithdraw, Bool.or_eq_false_iff, beq_eq_false_iff_ne,
      decide_eq_false_iff_not]
    constructor
    · intro h
      subst h
      rw [UInt64.lt_iff_toNat_lt] at hc
      exact Nat.not_lt_zero _ hc
    · exact UInt64.not_le.mpr hc
  · intro c hc
    have hm : (u64Max == 0) = false := by decide
    simp only [timelockAllowsWithdraw, Bool.or_eq_false_iff]
    exact ⟨hm, by rw [decide_eq_false_iff_not]; exact UInt64.not_le.mpr hc⟩

/-- Submitted claim structure required by `Challenge.lean`. -/
theorem claim : Claim := ⟨honeypot_locked_before_unlock_slot⟩

end Ratum.Bounties.HoneypotTimelockInvariant
