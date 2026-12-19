# OpenPLC Ladder pipeline lab example

Prepared with GUI v0.265.0. Runtime verification is still pending.

## Open and inspect

1. Use File > Open project and select `LadderPipeline.procerion` in this folder.
   Save your current project first, then use Save As for your own lab copy.
2. Open `OpenPLC_Ladder_Lab` and Task configuration. LabTask is cyclic at 100 ms
   with these ordered calls: StimulusInstance, LogicInstance, ObserveInstance.
3. Inspect Signals (GVL), Stimulus (ST), CompareChain (LD), and Observe (ST).
4. Build the configured task. When ready to replace the runtime application,
   use your normal connection, certificate, build and upload workflow. The file
   contains no credentials, and opening it does not connect, upload or start.

The separate `examples/ld/comparison-chain.ld.toml` contains a standalone,
locally declared version for diagram reuse. Its inputs do not change by
themselves. The full project here adds shared signals and the test stimulus.

## Signal sequence and Watch

Stimulus loops over 20 phases. It resets the pipeline, generates two threshold
crossings, then holds the lower input while the counter remains reached. Observe
copies values after CompareChain runs. Select these compiler-published paths in
Watch: `OBSERVEINSTANCE.WATCHPHASE`, `WATCHCOUNT`, `WATCHELAPSED`, `WATCHLAMP`,
`WATCHENABLE`, `WATCHRESET`, `WATCHMEASURED`, and `WATCHTHRESHOLD`, each with the
same `OBSERVEINSTANCE.` prefix.

- Displayed phase 1: reset, count 0, timer 0, Lamp FALSE.
- Phase 2: first threshold crossing, count 1.
- Phase 3: input below threshold, count remains 1.
- Phase 4: second crossing, count 2, TON starts.
- Phase 5 onward: under an exact 100 ms test clock, ET is 100 ms and Lamp TRUE.
- After phase 20, the reset phase repeats.

`expected-watch.csv` contains local expected values, not observations from a PLC.
Timer timing in a real runtime depends on the actual scan clock. Check Lamp after
at least 100 ms of continuous CTU.Q. Watch is periodic sampling and may skip
phases; it is not a deterministic trace or an atomic multi-value snapshot.

No physical I/O or located addresses are used. CTU.Q retains its state when the
comparison goes FALSE; ResetCount clears it. This is why Lamp stays TRUE after
both pulses until the reset phase.

## Verification and remaining work

The saved project has been reopened and its sources, task interval and call order
checked. Cached STruC++ 0.7.0 generated C++, then MSVC built and ran the actual
configured order for three complete cycles: 60 scans and 660 signal assertions.
The debug map includes the Observe variables. No runtime traffic was performed.

Reproduce using `lab_example::saved_pipeline_example_roundtrips_sources_and_ordered_calls_without_connection`
and the explicitly ignored `lab_example::export_and_compile_saved_pipeline_example`
with PROCERION_TEST_ROOT / PROCERION_LADDER_OUTPUT. The native fixture is
`crates/studio/tests/fixtures/ladder-project-cycle.cpp`; build it with generated
configuration, Stimulus, Observe, CompareChain, CTU, TON and R_TRIG sources and
the generated/runtime include paths. The fixture sets the clock explicitly.

Two backend limitations were observed: global `Limit` collides with the standard
`LIMIT` function during native compilation, and shared GVL values are absent
from this compiler's debug map. The example uses `Threshold` and an Observe POU.
These are documented workarounds; general compiler/preflight support remains open.

For M4 completion, record OpenPLC version, saved-project/build identity, task
settings and actual Watch results from the user's lab. Do not mark the runtime
scenario verified from the local compiler/native tests alone.
