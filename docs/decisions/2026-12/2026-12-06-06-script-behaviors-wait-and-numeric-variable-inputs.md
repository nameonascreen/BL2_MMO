## 2026-12-06: Script behaviors wait, and numeric variable inputs

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** Frost's Happy Pig steam vents exploded on almost every tick: 597 `Behavior_Explode` runs in 20 seconds. Their
`Behavior_Delay` gets its `Delay` from a `BVAR_BinaryMath` variable, a random value between two floats (5 and 10).
Two gaps made that delay zero:
- the script-behavior fallback (decision 2026-12-05-61) passed a zeroed `KernelInfo` and dropped the wait the script
  asked for in it;
- the kernel bound only object variables into behavior inputs.

Every `Behavior_Delay` in every map had the same problem.

**What.** `ow-behavior` (`kernel.rs`, `provider.rs`), `ParityMode::Off`, only with the host's `ScriptBehaviors` switch
installed. Every rule here is UNVERIFIED in the running game.

1. **Waits through `KernelInfo`.**
   - The fallback sets the `KernelInfo` argument's `ExecutionTime`: 0 on the behavior's first run, and on a resumed run
     the wait it asked for.
   - After the call it reads `NextExecutionDelayTime` back from the out argument. `Behavior_Delay`'s script sets it to
     `Delay - ExecutionTime`.
   - A positive value makes the run latent, as a native handler's `wait` does.
2. **Links after the wait.** Such a latent script run starts its links when a later run finishes it, not when it
   starts (`RunInfo::links_after_wait`). This is what a delay means; starting them at once multiplied the threads.
   Native handlers keep the kernel's rule: their links start, then they wait.
3. **Numeric inputs.** Before the first run (not a resumed one), each Input link into a float, int or bool property of
   the behavior takes the value of its first linked variable. NATIVE_SKILL_BEHAVIOURS.md section 0.3: a linked variable
   wins over the behavior's own property. The value is:
   - `BVAR_Float`, `BVAR_Int`, `BVAR_Bool`: the decoded word;
   - `BVAR_BinaryMath`: three words, each variable's words now kept in `Variable::words`:
     - Words 0 and 1 name the operands by a packed range. They are read as count in the low 16 bits and first index
       in the high 16 bits. The one use read, the vent's `[1, 65537, 2000007]`, names variables 0 and 1, both floats.
       This is fitted.
     - Word 2 minus 2000002 is the operation, in the order section 0.3 matched: Add, Sub, Mul, Div (0 for a divisor
       below 1e-8), Pow, Rand. Rand draws uniformly between the two operands, from the engine-seeded generator.
   - A variable with no value leaves the property as it is.

**Checks.**
- `cargo test --workspace`: 4518 passed, plus the 4 known numeric-oracle failures. No test covers the fork path.
- Frost_P, headless, 20 seconds:
  - `Behavior_Explode`: 597 runs before, 6 after (three vents on a 5 to 10 second cycle);
  - `Behavior_ChangeInstanceDataSwitch`: 1201 before, 43 after.
- Sanctuary_P (with the save) and Glacial_P bring-up stay at 0 failures.
- Glacial's exit still asks for the travel.

**Not yet.**
- `BVAR_UnaryMath` and the other value types: Attribute, Vector, InstanceData.
- A resumed run's exact `ExecutionTime`: it is the wait asked for, not the runner's clock.
- The vent's explosion itself, which still stops before its damage step.
