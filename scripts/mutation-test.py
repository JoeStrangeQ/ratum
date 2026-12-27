#!/usr/bin/env python3
"""Mutation testing for the Ratum program.

Removes or breaks one check at a time in a temporary copy of the Lean source,
compiles each broken program with lean-svm, and runs the LiteSVM suite against it.
At least one test must fail for every mutant. A mutant that passes every test is a
hole in the test suite.

Theorem strength is a separate check: see tests/lean/SpecStrength.lean.

Usage: python3 scripts/mutation-test.py [--jobs N] [--only NAME ...] [--list]
Needs `./scripts/build.sh` to have run first. Never writes to Ratum/ or build/.
"""
import argparse, json, os, re, shutil, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SVM = ROOT / ".lake/packages/lean-svm/.lake/build/bin/lean-svm"
W = "Ratum/Instructions/Withdraw.lean"
I = "Ratum/Instructions/InitVault.lean"
L = "Ratum/Layout.lean"
T = "Ratum/Core/Token.lean"

# name -> (file, exact text that must occur once, replacement)
MUTANTS = {
    # Withdraw
    "withdraw-no-timelock": (W, "  if unlockSlot > 0 then\n    let currentSlot ← Clock.slot\n    VaultErr.require (Vault.isUnlocked currentSlot unlockSlot) VaultErr.locked\n", ""),
    "withdraw-timelock-off-by-one": (L, "|| currentSlot >= unlockSlot", "|| currentSlot > unlockSlot"),
    "withdraw-timelock-inverted": (L, "|| currentSlot >= unlockSlot", "|| currentSlot <= unlockSlot"),
    "withdraw-no-signer-check": (W, "  Account.requireSigner authority\n", ""),
    "withdraw-no-authority-match": (W, "  VaultErr.require authOk VaultErr.unauthorized\n", ""),
    "withdraw-ignores-amount": (W, "let amount ← Args.u64 ctx 0", "let amount ← (pure 1 : SolanaM UInt64)"),
    "withdraw-allows-zero": (W, "  VaultErr.require (amount > 0) VaultErr.badData\n", ""),
    "withdraw-no-length-check": (W, "  Args.requireExactLen ctx Disc.WITHDRAW_DATA_LEN\n", ""),
    "withdraw-no-token-program-check": (W, "  Account.requireTokenProgram tokenProgram\n", ""),
    "withdraw-no-token-account-match": (W, "!(taKeyOk && taOwned", "!(taOwned"),
    "withdraw-no-balance-check": (W, "  VaultErr.require (bal >= amount) VaultErr.badToken\n", ""),
    "withdraw-allows-self-transfer": (W, "  VaultErr.require (!sameAcc) VaultErr.badToken\n", ""),
    "withdraw-no-pda-check": (W, "  Pda.check vaultPda seeds VaultSeeds.COUNT bump programId\n", ""),
    "vault-no-owner-check": (L, "    let ownerOk ← pubkeyEq (Account.owner acc) programId\n", "    let ownerOk ← (pure true : SolanaM Bool)\n"),
    "vault-no-discriminator-check": (L, "ownerMatches && dataLen == SIZE && disc == VAULT_DISC", "ownerMatches && dataLen == SIZE"),
    "transfer-swaps-accounts": (T, "  CpiList.set l 0 src true false\n  CpiList.set l 1 dst true false\n", "  CpiList.set l 0 dst true false\n  CpiList.set l 1 src true false\n"),
    # Init
    "init-ignores-unlock-slot": (I, "let unlockSlot ← Args.u64 ctx 0", "let unlockSlot ← (pure 0 : SolanaM UInt64)"),
    "init-no-length-check": (I, "  Args.requireExactLen ctx Disc.INIT_DATA_LEN\n", ""),
    "init-no-signer-check": (I, "  Account.requireSigner authority\n", ""),
    "init-no-token-program-check": (I, "  Account.requireTokenProgram tokenProgram\n", ""),
    "init-no-system-program-check": (I, "  Account.requireSystemProgram systemProgram\n", ""),
    "init-allows-reinit": (I, "    (Vault.isUninitialized pdaLen pdaLamports pdaSysOwned)\n", "    true\n"),
    "init-skips-token-account-checks": (I, "  requireValidTokenAccount tokenAccount vaultPda\n", ""),
    "init-no-token-owner-check": (L, "    ownerMatches &&\n    delegateTag == 0 &&\n", "    delegateTag == 0 &&\n"),
    "init-allows-delegate": (L, "    delegateTag == 0 &&\n", ""),
    "init-allows-close-authority": (L, "STATE_INITIALIZED &&\n    closeAuthTag == 0", "STATE_INITIALIZED"),
    "init-allows-frozen": (L, "    state == Token.TokenAccount.STATE_INITIALIZED &&\n", ""),
    "init-stores-wrong-bump": (I, "(Account.key tokenAccount) unlockSlot bump", "(Account.key tokenAccount) unlockSlot (bump - 1)"),
}


def run(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def test_binaries():
    r = run(["cargo", "test", "--release", "--locked", "-p", "ratum-svm-tests", "--no-run", "--message-format=json"], cwd=ROOT)
    if r.returncode:
        sys.exit("cargo could not build the tests:\n" + r.stderr[-3000:])
    out = []
    for line in r.stdout.splitlines():
        m = json.loads(line) if line.startswith("{") else {}
        if m.get("executable") and "test" in m.get("target", {}).get("kind", []):
            out.append((m["target"]["name"], m["executable"]))
    if not out:
        sys.exit("no test binaries found")
    return sorted(out)


def run_tests(so, bins):
    """Return (tests passed, failed test names). Anything unclear is an error, not a kill."""
    passed, failed = 0, []
    for name, exe in bins:
        r = run([exe], cwd=ROOT / "tests/svm", env={**os.environ, "RATUM_SO": str(so)}, timeout=300)
        m = re.search(r"(\d+) passed; (\d+) failed", r.stdout)
        if not m or (r.returncode != 0) != (int(m[2]) > 0):
            raise RuntimeError(f"{name} did not finish normally: {(r.stdout + r.stderr)[-400:]}")
        passed += int(m[1])
        failed += [f"{name}::{t}" for t in re.findall(r"^test (\S+) \.\.\. FAILED", r.stdout, re.M)]
    return passed, failed


def build_mutant(name, tmp):
    file, old, new = MUTANTS[name]
    d = tmp / name
    d.mkdir()
    shutil.copytree(ROOT / "Ratum", d / "Ratum")
    for f in ("Ratum.lean", "lakefile.toml", "lake-manifest.json", "lean-toolchain"):
        shutil.copy2(ROOT / f, d / f)
    (d / ".lake").mkdir()
    (d / ".lake/packages").symlink_to(ROOT / ".lake/packages")
    src = (d / file).read_text()
    if src.count(old) != 1:
        raise RuntimeError(f"target text occurs {src.count(old)} times in {file}; update this mutant")
    (d / file).write_text(src.replace(old, new))
    so = d / "mutant.so"
    for cmd in (["lake", "build", "Ratum.Entry"],
                ["lake", "env", str(SVM), "build", "Ratum.Entry", "Ratum.entrypoint", "-o", str(so), "--certify"]):
        r = run(cmd, cwd=d)
        if r.returncode:
            raise RuntimeError("did not compile: " + (r.stdout + r.stderr)[-600:])
    if so.read_bytes() == (ROOT / "build/ratum.so").read_bytes():
        raise RuntimeError("compiled to the same bytes as the real program")
    return so


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--jobs", type=int, default=min(4, os.cpu_count() or 1))
    ap.add_argument("--only", nargs="+", choices=list(MUTANTS), metavar="NAME")
    ap.add_argument("--list", action="store_true")
    a = ap.parse_args()
    if a.list:
        print("\n".join(MUTANTS))
        return
    if not (ROOT / "build/ratum.so").exists() or not SVM.exists():
        sys.exit("No build found. Run ./scripts/build.sh first.")
    names = a.only or list(MUTANTS)
    bins = test_binaries()
    passed, failed = run_tests(ROOT / "build/ratum.so", bins)
    if failed or not passed:
        sys.exit(f"the real program must pass first; failing: {failed}")
    print(f"real program: {passed} tests pass")

    def check(name, tmp):
        try:
            return name, run_tests(build_mutant(name, tmp), bins)[1], None
        except Exception as e:  # reported as an error below, never counted as caught
            return name, [], str(e)

    with tempfile.TemporaryDirectory(prefix="ratum-mutants-") as t, ThreadPoolExecutor(a.jobs) as ex:
        results = list(ex.map(lambda n: check(n, Path(t)), names))
    survived = [n for n, f, e in results if not f and not e]
    errors = [n for n, _, e in results if e]
    for n, f, e in results:
        if e:
            print(f"ERROR     {n}: {e}")
        elif f:
            print(f"caught    {n}  ({len(f)} failing, e.g. {f[0]})")
        else:
            print(f"SURVIVED  {n}")
    print(f"\n{len(names) - len(survived) - len(errors)}/{len(names)} broken programs caught")
    if survived or errors:
        sys.exit(1)


if __name__ == "__main__":
    main()
