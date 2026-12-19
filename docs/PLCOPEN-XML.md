# PLCopen XML interchange

Current support: v0.749.0, TC6 XML 2.01, namespace `http://www.plcopen.org/xml/tc6_0201`.

## Export and import

Select a program and choose **File → Export PLCopen XML (ST)…** to export its current contents, including unsaved edits, with device-scoped ST dependencies, DUTs and named GVLs. Existing FBD/LD compilers translate graphical bodies to ST in this action. Function/function-block dependencies become separate POUs. Each named datatype becomes a standard XML dataType.

**File → Export PLCopen XML (native FBD)…** preserves the supported BOOL/INT/DINT/REAL graph as an FBD body, with the same source dependencies.

**File → Import PLCopen XML…** shows a preview of supported ST, BOOL/INT/DINT/REAL FBD, BOOL LD, DUT and GVL objects before adding anything. The destination is captured and displayed; changing project or target invalidates the preview. Name conflicts block the entire batch. Import appends all objects together and never replaces existing source. Save normally afterwards.

Export/import are offline source interchange. They do not build, upload, install libraries, change tasks/I/O or contact a controller. Runtime object/language capabilities, plus each native FBD block capability, are checked again before adding objects. Import does not prove that source compiles or runs on the selected target: check dependencies and build afterwards. Engineering-only EAGLE still cannot receive program objects. CARE/EAGLE program generation is not provided by XML support.

## Declarations and datatypes

Supported declarations:

- PROGRAM, FUNCTION_BLOCK and FUNCTION, with ST bodies or supported native FBD/LD PROGRAM bodies.
- VAR, VAR_INPUT, VAR_OUTPUT, VAR_IN_OUT, VAR_TEMP and VAR_EXTERNAL; one RETAIN/NON_RETAIN/CONSTANT qualifier per section.
- Scalar types, derived FB/type references, physical AT addresses, comma-separated names and literal/named/compound initializers.
- TYPE aliases, STRUCT members, arrays and bounded STRING/WSTRING. Arrays support signed decimal literal bounds, up to four dimensions per array node and 1,000,000 elements per array node. Datatype traversal is limited to depth eight. String lengths are 1–65535; export accepts both bracket and parenthesis syntax and import normalizes to brackets.
- Named VAR_GLOBAL lists, including multiple qualifier sections for the same GVL object. Export obtains their object names from the existing source-bundle markers; it rejects unnamed standalone sections instead of inventing a name.

GVLs use standard globalVars inside a single configuration container. The exporter calls that source-only container ProcerionSourceGlobals. Import accepts only one container containing named global lists; it does not map its name to a device/runtime configuration. Repeated sections with the same GVL name are combined into one GVL object, retaining qualifiers and checking duplicate variables. Resources, tasks, program instances and multiple configuration scopes are rejected.

Unsupported features include UNION, explicit enum base types, enum value expressions, pointers/references, subranges, qualified type references and vendor extensions. Declaration comments are not mapped; ST body text/comments are retained. Named XML datatypes become individual DUT objects, even if several originally shared one TYPE block. Package locks, project header metadata and deployment settings are not imported. Definitions for derived types/FBs must be present in the file or available in the receiving tool; semantic resolution remains a build check.

## Native BOOL/INT/DINT/REAL FBD

Supported blocks: BOOL/INT/DINT/REAL inputs/constants and bound outputs, BOOL NOT/AND/OR/XOR/NAND/NOR, and exactly two-input INT/DINT/REAL EQ/NE/LT/LE/GT/GE comparisons. Comparison outputs are BOOL. SEL chooses between two values of the same BOOL/INT/DINT/REAL type using a BOOL G input. MUX selects among 2-16 same-type values using an INT K input, returning FALSE/zero when K is outside the input range. MIN/MAX select the smallest/largest of 2-16 matching INT/DINT/REAL values. Explicit BOOL_TO_INT, INT_TO_DINT, INT_TO_REAL and DINT_TO_REAL blocks use one IN and one OUT. REAL ADD/MUL accept 2-16 operands and SUB exactly two. Numeric pins cannot be inverted; binding and wire types must match exactly. INT constants are plain signed decimal values in -32768�32767; typed/radix literals and expressions are not imported. Integer arithmetic, narrowing conversions and stateful blocks remain unsupported in native interchange. NAND/NOR export as AND/OR with a negated output. Inverted wires use consumer-pin negation. Import reconstructs these as editable FBD objects, preserving producer references, bindings and logical polarity.

Every executable XML node must have a unique positive executionOrderId, and connections must agree with it. Import remaps execution IDs to dense block IDs so the existing ST compiler retains the order, including variable writes/reads across original networks. Cycles/previous-scan feedback and state/edge/storage modifiers are rejected.

Export stacks networks vertically, retaining relative block placement and network labels/comments as graphical comments. Import currently produces one flat network and retains graphical comments, including original network labels, as network notes. Coordinates must fit the 4000 × 3000 canvas. Box sizes, pin geometry and wire routes are normalized. Export aligns each network to its header, so repeated cycles do not accumulate another vertical offset. This is a supported logic round trip, not exact presentation/network-group preservation. The preview discloses normalization and shows block/wire counts and generated ST.

Disabled networks, unsupported numeric/stateful/library/Execute blocks and unbound outputs require the separate ST export action. Native FBD FUNCTION/FUNCTION_BLOCK POUs remain unsupported. Non-unit FBD scaling, missing/ambiguous connections and invalid/excessive coordinates stop import.

## Validation and limits

The namespace-aware subset reader accepts plain ST in one XHTML paragraph, resolving prefixes, standard entities and CDATA. This is not full XSD validation or a general CODESYS project importer. Unknown semantic content/attributes, DTDs, custom entities, processing instructions and non-UTF-8 declarations are rejected.

Input limits: 1 MiB, 10,000 XML elements, depth 32, and 128 resulting source objects. Graph limits and target capabilities are checked before atomic project mutation.

Run `cargo test --manifest-path crates/studio/Cargo.toml plcopen`. Fixtures are generated under `crates/studio/target/plcopen-tests`. Tests cover source/structured/native graph round trips, bounds, qualifiers, names/scopes, malformed content, collisions, stale destination, all-or-nothing import and target gates. Native logic checks cover 48 BOOL input/inversion combinations.

Independent fixture validation: `python crates/studio/tests/validate_plcopen.py /path/to/tc6_xml_v201.xsd` (requires lxml). This validates all fixtures against the schema, checks unique graph references and independently evaluates BOOL XML truth tables. The checked schema was retrieved from https://raw.githubusercontent.com/mattsse/plcopen-xml-xcore/master/schema/tc6_xml_v201.xsd (SHA-256 ab1f43cdb29f134fff6037045d98e8d071e077bbb18f64a8d2e8b128bdc871d1). It is a mirrored TC6 2.01 schema; validation is not independent-tool acceptance.

Headless Beremiz model round trips and ST generation are verified below. GUI rendering, compiled/runtime acceptance, exact graphical layout/network round trips and broader block/type support remain open.

Specification reference: https://www.plcopen.org/standards/xml-echange/


## Enums and initial values (v0.735.0)

Enums use the standard enum/values representation, preserving implicit values and explicit signed decimal integers. Duplicate names and more than 1024 members are rejected. Explicit underlying enum types and numeric expressions/hex assignments are not yet mapped.

Initial values on variables, struct members and named datatypes support scalar literals, named/qualified enum or constant references, arrays (`[1, 2, 3]`), array repetition (`[3(0)]`), named struct members (`(Enabled := TRUE, Values := [2(1)])`) and nested aggregates. Export uses simpleValue, arrayValue/repetitionValue and structValue/member; import reconstructs the corresponding ST. Type-level defaults are preserved as dataType/initialValue. No value repetition is expanded into memory.

Initializer traversal is bounded to depth eight, 10,000 parsed source value nodes and 1,000,000 effective scalar values. The existing XML document limits also apply on import. Empty aggregates, duplicate struct members, nonpositive/excessive repetition, calls, arithmetic initializer expressions and defaults on VAR_EXTERNAL are rejected. Matching values to declared fields, array cardinality, symbols and target type ranges remains a semantic/build check.

TC6 2.01's checked schema has no native UNION element. UNION export remains explicitly blocked; it is never substituted with STRUCT. A future vendor extension would require an agreed encoding and target support. This restriction concerns XML interchange and does not implement UNION compiler/runtime support.


## Native BOOL LD (v0.736.0)

Select an LD program and choose **File → Export PLCopen XML (native BOOL LD)…**. The existing import preview also recognizes native LD PROGRAM bodies and creates editable ladder objects. Source dependencies, type/global declarations, atomic addition, collision checks and the existing LD/ST target-profile gates are retained. EAGLE engineering-only targets cannot receive LD programs.

Supported: enabled rungs with independent series branches merging at a single coil; normally open/closed BOOL contacts; normal, negated, set and reset coils; empty bypass branches; rung order, names and comments. Export uses independent left/right rails; import also accepts shared power rails (v0.738.0). Explicit unique execution IDs preserve scan order, including a later rung reading an earlier coil output and reset winning over a preceding set. Presentation coordinates, sizes and routes are normalized on import.

Import requires one source left rail per coil and exactly one terminating right rail per coil; either rail may be shared across rungs. From v0.740.0, shared contacts and joins within one coil are expanded into independent series branches. Contacts must execute after the preceding coil and before their own coil. Shared right rails must be fed only by distinct coils, and execute after all their producers. All nodes must belong to the reconstructed rungs. Unknown/unused elements, contacts shared across coils, falling-edge/negated-edge/storage contacts, complex expressions, comparisons, timers, counters, disabled networks and vendor annotations without a model mapping are rejected. The separate ST export remains available for richer LD programs. Native LD FUNCTION/FUNCTION_BLOCK bodies remain unsupported; this is a conservative interchange subset, not acceptance of arbitrary vendor LD files.

Tests compare exported/imported ladder models across normal/negated/set/reset rungs and repeated round trips, malformed graph rejection and project/runtime gates. The independent XML evaluator checks 1792 input/previous-state cases across initial and round-trip files, including parallel branches, inversion, retained set/reset state and sequential variable visibility. Schema validation is still distinct from acceptance in an independent PLC editor/runtime.

## Schema location metadata (v0.737.0)

Import accepts a namespace-resolved XML Schema Instance `schemaLocation` hint on the PLCopen project root. Namespace/location pairs must be well formed, unique and refer to the supported PLCopen/XHTML namespaces. Locations are metadata only: the importer never opens or downloads them. Unknown namespace attributes, `xsi:type`, hints on child elements and malformed hints remain rejected. Validation and target capability gates are unchanged.

## Shared LD rails (v0.738.0)

Multiple rungs may reference the same declared left rail and terminate at one common right rail. Import reconstructs ordered editable rungs; subsequent export normalizes shared rails to independent rails without changing the contact/coil logic. Model round trips and the independent XML evaluator cover sequential output reads, parallel branches and set/reset retention on shared-rail input and normalized output. Contacts shared across coils, interleaved contact evaluation, duplicate connections and ambiguous/missing terminations remain rejected. This does not add timers, counters or edge contacts.

## Optional rail execution IDs (v0.739.0)

LD import accepts left/right power rails without executionOrderId. Rails carry power and do not evaluate variables; contacts and coils still require unique positive explicit execution IDs. If a rail provides an execution ID, it must also be unique, positive and consistent with its connections. Missing/invalid contact or coil order, interleaving and feedback remain errors. Export normalizes rails with explicit IDs. Tests cover shared unnumbered rails, normalized round trips and rejection of missing executable order or contradictory rail IDs.

## Shared contacts and intermediate joins (v0.740.0)

LD import enumerates power paths through shared level contacts and joins before a coil. For example, `(A OR C) AND NOT B` becomes two series branches, `A AND NOT B` and `C AND NOT B`. This is valid for the supported stateless BOOL contacts: no coil writes occur during a rung, and all its contacts execute after the preceding coil and before its own coil. Shared contacts across different coils remain rejected. Import normalizes the drawing, so original shared geometry is not retained.

Expansion stops at 16 paths or 32 contacts per path; it never creates an unbounded expanded graph. Duplicate edges, feedback and invalid execution order remain errors. Tests cover both splits and joins, exact model round trips, cross-coil rejection, the expansion boundary and oversized/deep graphs. The independent XML evaluator compares the joined input and normalized output across input and retained-state combinations.

## Rising-edge contacts (v0.741.0)

Native LD import/export supports unnegated rising-edge contacts using the standard contact edge attribute. The previous input starts FALSE; the pulse is TRUE for one call when the input becomes TRUE. Every edge contact samples its variable each call, including while an earlier contact blocks power. Imported contacts remain editable and compile through the existing ladder edge implementation. Coil edge modifiers remain unsupported.

Falling-edge interchange remains blocked: Procerion initializes previous input FALSE and waits for a real falling transition, while the examined matiec F_TRIG implementation can pulse on its first FALSE input. This must be resolved explicitly before claiming equivalent native interchange. References inspected: https://raw.githubusercontent.com/beremiz/beremiz/master/PLCGenerator.py and https://raw.githubusercontent.com/beremiz/matiec/master/lib/edge_detection.txt . No source from those projects was copied. Negation combined with an edge is rejected rather than guessed. ST export remains available for the existing Procerion behavior.

Validation covers model round trips and independent three-scan XML sequences, including first-call TRUE, held inputs, rearming, power-blocked transitions and set/reset retention. Native graphical import does not restore a running controller�s edge memory.

When a shared rising contact is expanded into several branches, each copy starts with the same previous value and samples on every call, so the pulse histories stay identical. Tests compare shared-edge XML and its expanded re-export over multiple scans.

## INT comparisons (v0.742.0)

The native FBD action now accepts INT values and comparisons as well as BOOL logic. Import determines input/output types from their declarations and recognizes plain signed decimal INT constants; comparisons require INT inputs and produce BOOL. No implicit conversion is inserted. The existing compiler validates declarations, connections, single writers and types before export and again before imported objects are added. Per-block target capability checks still apply.

Tests cover all six comparisons, BOOL output inversion, numeric limits, constant inputs, comparison-to-BOOL-gate connections and round trips. Mixed operand types, numeric inversion, invalid parameter counts/pins and out-of-range constants are rejected. Independent XML evaluation checks 650 numeric comparison cases, alongside the BOOL and LD fixtures. Acceptance in an independent PLC editor/runtime remains pending.

## DINT comparisons and values (v0.743.0)

Native FBD supports declared DINT inputs/outputs and EQ/NE/LT/LE/GT/GE comparisons with two matching DINT inputs. Comparison overload is inferred from IN1 and checked against IN2; mismatched INT/DINT/BOOL values are rejected, never promoted. Comparison results remain BOOL.

DINT constants use explicit signed decimal `DINT#value` expressions to preserve their 32-bit type even when the number fits INT. Import accepts the prefix case-insensitively and rejects overflow, fractions, radix forms and expressions. Plain integer literals remain INT and are not guessed from downstream consumers. Export always preserves DINT constant type. Supported DINT range is -2147483648 to 2147483647.

Round-trip tests cover all comparison operators, wide variable passthrough, typed minimum/small-value constants, mismatched inputs and invalid literals. Independent XML evaluation adds 350 DINT cases, including both signed 32-bit limits. Arithmetic, conversions and stateful FBs still require dedicated mappings. Runtime block capability checks remain in force.

## REAL values and comparisons (v0.744.0)

Native FBD supports declared REAL inputs/outputs and all six two-input comparisons with matching REAL operands. Results remain BOOL. Connections require exact types: no implicit INT/DINT/REAL conversion or numeric inversion.

Constants use explicit `REAL#value` expressions and the existing finite 32-bit REAL validation. Decimal/exponent forms are accepted; overflow, NaN/infinity, nonzero values that round to zero and expressions/radix forms are rejected. Export emits the canonical rounded float32 value with its REAL prefix, preserving type even for whole-number values. Untyped numeric literals retain the existing INT rules; REAL literals require the explicit prefix. Declared REAL variables are resolved from their declarations.

Tests cover numeric endpoints, positive/negative values, zero, subnormal constants, signed zero, rounding stability and mixed-type rejection. Independent XML evaluation adds 504 REAL cases using float32 inputs and literal rounding. Arithmetic, conversion and stateful mappings remain pending, and acceptance in an independent PLC editor/runtime is still required.

## SEL value selection (v0.745.0)

Native FBD supports SEL for BOOL, INT, DINT and REAL. The standard G/IN0/IN1 pins are mapped explicitly: FALSE selects IN0, TRUE selects IN1. G must be BOOL, and IN0/IN1/output types must match exactly. BOOL control-pin inversion is retained; numeric inversion remains invalid. No implicit conversion is inserted.

Import resolves overloaded types in explicit execution order, so selectors may feed selectors or numeric comparisons. Duplicate/missing/unknown pins, non-BOOL G and mixed data types are rejected. Tests cover all four value types, both control polarities, chained overload inference and selector-to-comparison connections. Independent XML evaluation adds 720 selection cases, including signed limits and float32 values. Arithmetic and stateful native mappings remain pending.

## MUX indexed selection (v0.746.0)

Native FBD supports MUX with an INT K index and 2-16 same-type BOOL/INT/DINT/REAL data inputs. Named pins map to K and IN0 through INn; the selected value and output retain the data type. Negative or out-of-range K returns FALSE/zero, preserving the existing Procerion compiler behavior. EN/ENO pins are not mapped and are rejected.

The inspected matiec MUX implementation also returns the initial value when no index matches or K exceeds the input count: https://raw.githubusercontent.com/beremiz/matiec/master/lib/C/iec_std_functions.h . This is an observed reference behavior, not an acceptance claim for every vendor runtime. No reference source was copied.

Tests cover all four value types, variable-input bounds (2 and 16), incorrect/missing/duplicate pin labels, non-INT K, numeric index inversion and mixed data types. Independent XML evaluation adds 6636 cases across valid and invalid indices, including INT bounds, selected REAL bit patterns and normalized round trips. Runtime block capability checks remain unchanged.

## MIN/MAX extrema (v0.747.0)

Native FBD supports MIN and MAX with 2-16 exact-type INT/DINT/REAL inputs. Output retains the input type; no conversion or numeric inversion is accepted. IN1-INn numbering determines evaluation order regardless of XML child order. At equal values the earlier operand is retained, preserving signed-zero selection. Overload inference continues through downstream comparisons/selectors.

Tests cover all supported types, 2/16 input bounds, mixed/BOOL operand rejection, duplicate/noncanonical pins, numeric inversion, downstream comparisons and shuffled XML input order. Independent XML evaluation adds 7500 cases across native, round-trip and shuffled files, including signed limits, REAL signed zero, and runtime-variable NaN/infinity values. Nonfinite REAL constants remain rejected. The ordered comparison behavior matches the examined matiec reference, including when an unordered REAL operand is encountered: https://raw.githubusercontent.com/beremiz/matiec/master/lib/C/iec_std_functions.h . No reference source was copied. Acceptance in an independent PLC editor/runtime remains pending.

## Explicit widening conversions (v0.748.0)

Native FBD supports BOOL_TO_INT, INT_TO_DINT, INT_TO_REAL and DINT_TO_REAL with exactly one IN and one OUT. The block specifies its source/destination types; input and output connections must match those types. Converted values participate in subsequent selector/comparison overload resolution. BOOL_TO_INT maps FALSE/TRUE to 0/1; INT widening retains its value, and integer-to-REAL conversion follows float32 rounding. Large DINT values may lose integer precision when represented as REAL.

INT_TO_BOOL, DINT_TO_INT, REAL_TO_INT and REAL_TO_DINT remain explicitly unsupported in native interchange. In particular, the existing narrowing compiler paths use range checks and zero fallback that must not be discarded by emitting a bare conversion function. ST export preserves those existing paths. No implicit conversion is added.

Tests cover source/destination typing, input pins and polarity, typed constants, widening chains, downstream overloads and rejection of unsupported conversions. Independent XML evaluation adds 52 cases, including signed limits and DINT values around float32 integer-precision boundaries. Independent PLC editor/runtime acceptance remains pending.

## REAL ADD/SUB/MUL arithmetic (v0.749.0)

Native FBD supports REAL ADD and MUL with 2-16 inputs, and REAL SUB with exactly two. IN1-INn pins determine the left-to-right operand order regardless of XML child order. Input/output types must be REAL; no integer arithmetic or implicit conversion is accepted. Numeric inversion, noncanonical/duplicate pins and mismatched arity/types are rejected.

The existing REAL compiler paths use direct arithmetic without zero fallback for floating overflow; native exchange retains that behavior rather than adding a new policy. Constants remain finite-checked, while runtime calculations may produce infinity, signed zero, underflow to zero or NaN according to float32 arithmetic. DINT ADD/SUB/MUL retain ST export because their compiler paths include explicit wide intermediate/range checks and zero fallback.

Tests cover arity boundaries, shuffled XML operands, exact type checks and guarded integer rejection. Independent XML evaluation adds 3264 REAL arithmetic cases over native, normalized and shuffled fixtures, including operation ordering, float32 rounding, signed zero, subnormals, overflow and NaN results. Acceptance in an independent PLC editor/runtime remains pending.

## External Beremiz model interoperability (2026-11-09)

Verified with the unmodified Beremiz checkout at commit `09bc6831d0d42fafc4c10c04c3678d57f12cb95b` (https://github.com/beremiz/beremiz/tree/09bc6831d0d42fafc4c10c04c3678d57f12cb95b).

All 147 generated fixtures loaded into its generated PLCopen model, saved through its SaveProject API and reloaded successfully. This exercised 7 ST, 128 FBD and 12 LD POU bodies. Procerion then reimported the saved files and compared all 157 resulting objects: names, object/language kinds, reconstructed source/declarations and complete normalized FBD/LD models were identical.

The optional checker uses a separate consumer checkout, verifies its exact commit and clean tracked files, and supplies only an identity translation callback for headless operation. It does not patch the reader or bundle consumer code into Procerion. Python with lxml and Git are required. No network access, controller connection, installation or download is performed by the checker.

Reproduce from the repository root, using a separately obtained Beremiz checkout at that commit:

```text
cargo test --manifest-path crates/studio/Cargo.toml plcopen
python crates/studio/tests/validate_plcopen_beremiz.py /path/to/beremiz
cargo test --manifest-path crates/studio/Cargo.toml beremiz_round_trip_preserves_imported_objects -- --ignored --nocapture
```

The consumer-resaved fixtures and report are generated under `crates/studio/target/plcopen-beremiz`. The report records commit, filenames and SHA-256 hashes before/after. The optional Rust test checks the complete current fixture list and both hashes before comparing imported objects, so stale or changed fixture outputs fail instead of producing a misleading pass. Rerun the consumer checker after regenerating fixtures. The test is ignored in ordinary runs because it requires this explicit external setup.

### Independent ST generation

The same unmodified consumer's real PLCControler generated ST from all 128 FBD and 12 LD bodies, plus 6 ST bodies. This exposed missing wire coordinates in the FBD exporter: schema-valid connections without position children caused Beremiz's generator to fail. Export now includes the producer's absolute output-port position, including each network's translation.

One source-only fixture (`structured-roundtrip.xml`) deliberately has an empty Main placeholder alongside DUT/GVL definitions. Beremiz rejects it with `No variable defined in "Main" POU`; the checker verifies that exact fixture shape and diagnostic rather than modifying it or counting it as generated code.

With genuine wxPython available (tested with Python 3.12.14, wxPython 4.3.2 and numpy 2.5.4 in an isolated directory), run:

```text
python crates/studio/tests/validate_plcopen_beremiz.py /path/to/beremiz --codegen --python-deps /path/to/isolated/dependencies
```

`--python-deps` is optional when dependencies are already on Python's import path. No dependencies are installed by the checker. Generated `.st` files and their SHA-256 hashes are saved beside the consumer-resaved XML. The code-generation report records body counts, warnings and the expected empty-placeholder rejection. Generation uses `noconfig=True` because these exports exchange source/diagrams without task configuration.

Scope: headless consumer model fidelity and ST generation. This does not confirm GUI presentation, compiled execution, task/I/O mapping or EAGLE/CARE compatibility. Those acceptance steps remain open.


### ST compilation probe (2026-11-09)

The unmodified Beremiz-generated ST was passed to the separately installed STruC++ 0.7.0 compiler without rewriting literals, declarations or generated expressions. 142 of 146 files produced C++ (126 FBD, 12 LD and 4 ST bodies). This is ST-to-C++ acceptance, not native C++ compilation or executed behavior. No target configuration, I/O or deployment is included.

Four files remain failed and the checker deliberately exits with failure:

- `dint-gt-false-constant.xml` and its roundtrip: STruC++ rejects the `#` in Beremiz's `DINT#-2147483648` expression. Removing the type prefix would hide a consumer/compiler limitation and is not performed.
- `aggregates.xml` and its roundtrip: STruC++ rejects typed enum expressions such as `OperatingMode#Idle`. Independently, Beremiz emits the nested array declaration as `ARRAY [0..1] OF array`, losing the inner dimension/type. These source-interchange fixtures therefore do not have verified compiler acceptance even though their XML model roundtrips preserve the original objects.

The empty Main placeholder described above remains a separate code-generation rejection; it is not silently counted as compiled.

Reproduce after the Beremiz code-generation check, from the repository root:

```text
node crates/studio/tests/validate_plcopen_compile.mjs /path/to/strucpp-package
```

The optional offline checker pins compiler version, verifies the complete XML fixture list and input/resaved XML/generated ST hashes, then writes C++ for successful cases and diagnostics for all cases under `crates/studio/target/plcopen-compile`. It performs no downloads or controller communication. The JSON report is authoritative for which files succeeded; generated files left by an older run are not evidence of current success. Current expected command exit status is 1 because the four unsupported cases are retained as failures. GUI, native linking/execution, runtime equivalence and CARE/EAGLE program compatibility remain unverified.


### Generated declaration fidelity audit (2026-11-09)

A successful code-generation/compilation result is not a proof of preserved behavior. In the two aggregate fixtures the pinned Beremiz generator also drops explicit enum values: the XML defines Idle=0, Running=5, Failed=-2, while generated ST contains `(Idle, Running, Failed)` and therefore implies 0,1,2. The XML model roundtrip remains lossless; the defect occurs during consumer ST generation.

`validate_plcopen_beremiz.py --codegen` now records a limited declaration audit per generated file: enum member names/numeric values are compared with XML, and the invalid `OF array` base emitted for nested arrays is flagged. Missing, ambiguous or unrecognized enum declarations are reported as unverified rather than accepted. This audit is specific to the pinned consumer's generated declaration syntax; it is not a general ST parser or full semantic-equivalence checker.

Add `--require-declaration-fidelity` to make detected declaration defects fail the check. For the current fixtures it exits 1 and reports both aggregate files; model load/save/reload and ST generation still complete for inspection. The compiler checker requires these audit records and separates `compiler_success` from overall `success`, so a detected declaration defect cannot become an accepted result merely because C++ was produced. The four previously reported failures remain failures. No enum values, literal types or array structures are rewritten to force a pass.

Pure audit regressions (no Beremiz/wx dependency):

```text
python crates/studio/tests/test_plcopen_consumer_audit.py
```

Five tests cover sparse/negative/implicit enum values, case, order, missing/ambiguous/unrecognized declarations, valid nested array syntax and the invalid consumer array base.


### Native C++ object compilation (2026-11-09)

All 142 accepted compiler outputs (126 FBD, 12 LD and 4 ST bodies) were compiled to native x64 object files using installed MSVC 14.51.36231 with `/std:c++17 /EHsc /c` and the separately installed STruC++ 0.7.0 runtime headers. No generated C++ or runtime headers were patched. This verifies C++ translation-unit acceptance, not linking, execution, PLC scheduling, physical I/O or semantic equivalence.

Reproduce after the Beremiz declaration audit and ST-to-C++ checker, from the repository root:

```text
python crates/studio/tests/validate_plcopen_native.py --cl "C:/path/to/Hostx64/x64/cl.exe" --vcvars "C:/path/to/vcvars64.bat" --runtime-include "C:/path/to/strucpp/src/runtime/include"
```

The offline checker validates current XML/ST/C++ input hashes before launching any compiler. The ST-to-C++ report now records each generated C++/header filename and hash. Native compilation uses only those listed translation units and records the compiler executable hash, environment-script hash, runtime-header hashes, diagnostics and object-file hashes under `crates/studio/target/plcopen-native`. A separate directory is used per fixture. No dependencies are installed and no controller is contacted.

The four upstream compiler/audit failures remain explicitly excluded, not counted as native passes; the empty Main placeholder remains excluded at the earlier generation stage. Exit 0 means every accepted input compiled to object files, not that the full interchange suite passed. Linking and executed behavior remain open acceptance steps.


### Linked host execution of two fixtures (2026-11-09)

Two accepted programs were linked with their previously compiled native objects and executed locally using MSVC 14.51.36231 and unmodified STruC++ runtime headers:

- `arithmetic-add-native`: five fixed REAL cases, including cancellation at 2^24 to check observable left-to-right float32 addition order. All passed.
- `ld-rising`: 65,536 four-scan sequences covering every combination of A/B/C/Ack per scan (262,144 scans). A fresh program instance starts each sequence. Checks cover rising-contact sampling even when upstream A is false, OR bypass C, latch persistence, reset precedence when set/reset both apply, and the negated output. All passed against a separate Boolean/state oracle in the harness.

Reproduce after all three preceding checkers:

```text
python crates/studio/tests/validate_plcopen_execute.py --cl "C:/path/to/Hostx64/x64/cl.exe" --vcvars "C:/path/to/vcvars64.bat" --runtime-include "C:/path/to/strucpp/src/runtime/include"
```

The checker verifies the selected XML/ST/C++/object evidence chain, compiler/environment script hashes and complete runtime-header hashes before linking. It links only object files listed in the native report, executes two fixed local harnesses with a 30-second timeout each, and records harness/executable hashes, linker diagnostics and results under `crates/studio/target/plcopen-execute`. It installs nothing and contacts no device.

This is direct host-program execution of two representative fixtures. It does not verify all 142 programs' behavior, OpenPLC task scheduling/watch integration, hardware I/O, target ABI, EAGLE/CARE program compatibility or resolution of the four earlier external consumer/compiler failures. Those acceptance steps remain open.

### Zero-based graphical identifiers (2026-11-09)

Native FBD and LD import now accepts `localId="0"` and `refLocalId="0"`, as allowed by TC6 2.01 unsignedLong identifiers. XML identity is distinct from execution order: explicit executionOrderId must still be positive, and duplicate IDs or dangling references remain errors. Two regressions compare complete imported diagrams with equivalent positive-ID diagrams and check those rejection paths. Export continues to use positive local IDs.

### Typed BOOL and INT FBD constants (2026-11-09)

Native FBD input expressions accept case-insensitive `BOOL#TRUE`, `BOOL#FALSE`, `BOOL#0`, `BOOL#1` and decimal `INT#-32768` through `INT#32767`. The resulting editable block retains the BOOL or INT signal type and value; re-export normalizes these to the existing unprefixed BOOL/INT literal syntax. Invalid values, arithmetic expressions, unsupported radix syntax and incompatible pin types are rejected. Graph round-trip tests cover boundary values, signs and case. This does not add new runtime capabilities.

### Unnamed LD rail outputs (v0.751.0)

Native LD import accepts omitted formalParameter metadata on a single left-power-rail output and connections to it. This is unambiguous because multiple outputs on one rail remain unsupported. Explicit names other than OUT are rejected. Re-export uses the existing explicit OUT naming; complete ladder-model regressions cover omitted names, duplicate outputs and invalid references.

### Standard FBD pin spelling (v0.752.0)

Standard FBD input/output pin names are matched without ASCII case sensitivity, consistently with standard block type names. This includes IN, IN0-INn, G, K and OUT on supported blocks. Import still rejects duplicate pins after normalization, unknown outputs and invalid numeric pin spelling. Variable bindings retain their source spelling. Export uses canonical uppercase standard pin names.

### LD rail pin spelling (v0.753.0)

LD left rail OUT names and references accept ASCII case variants such as out and Out. Unnamed single outputs remain supported. Unknown names and explicitly named contact outputs are rejected. Export retains canonical OUT spelling. The FBD block inOutVariables container remains required by TC6 2.01, even when empty.

### Negated BOOL input expressions (v0.754.0)

Native FBD inVariable negated=true is represented by inversion on every outgoing wire. Producer and consumer polarity compose by XOR, so a doubly inverted connection is not negated. The editable graph and re-export retain logic, though the inversion marker moves from the input expression to its consumers. Numeric input negation remains unsupported. Truth-table regressions cover fan-out and consumer inversion, with full graph comparison after re-export.

### Next stateful mappings

Procerion already has SR/RS FBD blocks and TON/TOF/TP plus CTU/CTD/CTUD in LD. Native PLCopen interchange for these remains pending. It requires declared per-instance storage, exact pin/type mappings, initialization, call order and multi-scan checks. XML representation support and target runtime support are separate requirements; neither is inferred from the other. Missing constructs should be evaluated as product extensions before becoming permanent interchange limitations.

### First standard SR/RS import (v0.755.0)

Native FBD import accepts standard SR and RS blocks with instanceName and a separate local declaration of the matching type, without explicit initialization or retained storage. S1/R and S/R1 map to the existing editable set-dominant and reset-dominant latches; Q1 is the only supported output. Each instance can appear once. Existing target block-capability checks still apply.

The imported latch uses Procerion graph state; its original instance declaration is retained in source declarations but is not the graph storage variable. Instance-qualified expressions are unsupported, as are shared calls, external instances and nondefault startup state. Native graphical re-export of these blocks remains explicitly blocked; ST export remains available. Local model tests cover 256 four-scan input sequences for each latch (2,048 scans), initialization rejection, pin/declaration errors and simultaneous set/reset dominance. This is not independent compiled/runtime acceptance.

### Standard SR/RS graphical export (v0.756.0)

Native FBD export now emits SR/RS instanceName, S1/R or S/R1 inputs and Q1 outputs, with distinct deterministic PLCopenLatch_N instances across networks. Graphical export adds matching local instance declarations to the target program interface and reuses compatible declarations on later exports. Conflicting names/types/storage, custom SR/RS source definitions and TRUE startup state are rejected. Original imported declarations remain present, so the first re-export may add a generated instance alongside an unused original declaration; later repeated exports do not keep adding declarations.

Both SR and RS export fixtures pass TC6 2.01 schema validation. Tests compare the complete graph through import/export/reimport and retain the earlier multi-scan dominance checks. This supersedes the v0.755 graphical export restriction. Independent consumer compilation/execution and hardware runtime acceptance remain unverified.

### Independent SR/RS host execution (v0.757.0)

The separately pinned, unmodified Beremiz consumer loaded/resaved both native SR/RS fixtures and generated ST. This revealed missing Procerion standard-library selection: SR/RS types were undefined because bistable.st was not loaded. The shared analysis/build selector now detects SR/RS identifiers outside comments and strings and loads that installed compiler source. Actual build-bridge tests include calls to both latches, alongside existing counters and edge detectors.

Both unchanged consumer ST files compile through STruC++ 0.7.0, then MSVC 14.51.36231 compiles and links the generated C++. Each resulting program executes all 65,536 eight-scan combinations of set/reset (524,288 scans per kind), with fresh instances per sequence and an independent expected-state formula. Both pass: 1,048,576 total host scans. This verifies these two direct-call host programs, not PLC scheduling, physical I/O, retained startup or shared instance calls.

The four existing optional checkers accept --stateful to use separate plcopen-stateful-* evidence directories. Run them in order: validate_plcopen_beremiz.py with --codegen and the pinned checkout, validate_plcopen_compile.mjs with the installed compiler package, validate_plcopen_native.py, then validate_plcopen_execute.py. Keep the existing compiler/environment/runtime include arguments. The compile checker places --stateful after the compiler package. Rust PLCopen tests generate the two inputs under target/plcopen-stateful-tests. Reports preserve XML/ST/C++/object hashes and toolchain evidence without rewriting generated programs or installing dependencies.

### Native FBD R_TRIG (v0.758.0)

Standard rising-edge FBD blocks now import/export as R_TRIG with CLK and Q, unique local instanceName and default startup history. Export generates deterministic PLCopenEdge_N declarations; compatible existing declarations are reused. Shared/external/initialized instances and conflicting custom R_TRIG definitions remain unsupported. F_TRIG remains rejected because its cross-consumer initialization semantics require separate resolution.

The third --stateful fixture is rising.xml. The unmodified pinned Beremiz reader generates ST that compiles through STruC++ 0.7.0 and MSVC. Its native executable passes every 16-scan Boolean clock sequence (65,536 sequences, 1,048,576 direct host scans), checking Q = current AND NOT previous from initial FALSE history. SR/RS also rerun successfully. The result covers these direct host programs; it does not establish PLC task scheduling, physical I/O or retained-state restart behavior.

### Native timer export (v0.759.0)

Native FBD export supports TON, TOF and TP with unique default local instances, Boolean IN, constant PT as T#Nms, and Q. The existing configured delay range of 0 through 86,400,000 ms is preserved. The TIME constant is emitted as its own inVariable before its timer in execution order, with unique local ID and wire positions. ET is not exposed by the current FBD model.

Boundary/unit tests cover 0, 1, 1500 and 86,400,000 ms. Three 1500 ms fixtures validate against TC6 2.01 and pass pinned unmodified Beremiz load/save/reload, ST generation and STruC++ 0.7.0 compilation. The consumer/compiler/native-object checkers accept --timers for separate plcopen-timer-* evidence directories. Timer XML import remains an explicit error until constant TIME input folding is mapped; model roundtrip and deterministic timed execution are not claimed.

### Native timer import (v0.760.0)

TON/TOF/TP now import with separate default local instances. PT must reference a preceding inVariable containing T#Nms or TIME#Nms (case-insensitive), with whole nonnegative milliseconds up to 24 hours. The TIME node is folded into the editable timer delay_ms setting; its separate layout is normalized. A constant may feed multiple PT inputs but cannot feed any other pins. TIME-node annotations are rejected until an explicit preservation mapping exists. Dynamic expressions, negative/fractional/overflow values, negated PT, missing references, wrong ordering and conflicting custom timer types are errors. Q remains the supported output; ET needs a separate model extension.

Tests preserve full timer graphs through export/import/re-export, covering 0/1/1500/86400000 ms. After Beremiz load/save/reload, an optional hash-checked Rust test compares each original and resaved timer graph and declarations. All three pass. Reproduce with cargo test --manifest-path crates/studio/Cargo.toml timer_consumer_resave_preserves_imported_graphs -- --ignored after the Beremiz --timers checker. This supersedes the v0.759 timer import restriction. Deterministic timed execution and physical runtime acceptance remain unverified.

### Controlled-clock timer execution (v0.761.0)

validate_plcopen_execute.py now accepts --timers. It verifies the existing timer XML/ST/C++/object hashes and toolchain/runtime-header evidence, links each unchanged generated program and drives the installed runtime scan-clock slot explicitly. No compiler output or runtime source is patched. Each run is bounded by the existing 30-second timeout.

TON, TOF and TP each pass every 16-scan Boolean input sequence (65,536), on the same irregular monotonic millisecond schedule: 0,0,1,1499,1500,1501,2999,3000,3001,4500,4501,6000,7500,9000,10500,12000. The schedule is repeated at clock origins 0 and 86,400,000 ms. Programs start fresh per sequence; PT is fixed at 1500 ms. Separate expected-output oracles cover elapsed-time thresholds, interrupted TON, TOF cancellation and ignored retriggers during active TP. Both timer state and time remain independent between sequences.

All three executables pass: 2,097,152 scans per kind, 6,291,456 total. The execution report records timer preset, sequence/scan counts, clock offsets and per-program diagnostics/executable hashes. This verifies Q behavior for these fixed-preset direct-call host programs. ET, other preset values (including zero), real task dispatch, physical I/O, clock wraparound and warm restart remain unverified.

### Compound TIME durations (v0.762.0)

Timer PT import now accepts case-insensitive T#/TIME# duration components in descending d,h,m,s,ms order, such as T#1h30m, T#1h_2m_3s_4ms and TIME#1.5s. Only the final component may be fractional, with at most nine decimal digits. Components convert through checked integer arithmetic; no floating-point conversion or rounding occurs. T#0.001s becomes exactly 1 ms, while T#1.5ms and T#0.0001s are rejected. Duplicate/reversed units, invalid separators, internal numeric underscores and totals above 24 hours remain unsupported. Export normalizes accepted durations to T#Nms. Unit and integration tests verify values and re-export for all three timers.

### Native CTU/CTD export (v0.763.0)

Native FBD export supports CTU (CU/R) and CTD (CD/LD), with distinct PLCopenCounter_N default local instances, a fixed PV input expression INT#N and Q. Presets match the current model's supported range 0..32767. Constants have separate IDs, execution order and standard connection positions. CV is internal to the standard block but is not yet an exposed Procerion FBD port.

Unit fixtures cover 0/1/10/32767. Both PV=10 examples validate against TC6 2.01, load/save/reload and generate ST through pinned unmodified Beremiz, compile through STruC++ 0.7.0 and compile to MSVC native objects. The consumer/compiler/native-object tools accept --counters for separate plcopen-counter-* evidence directories. This is not executed counter behavior. Counter XML import, CV model support, dynamic presets and CTUD FBD remain pending and explicit errors where unsupported.

### Native CTU/CTD import (v0.764.0)

CTU/CTD now import as editable counters when PV references a preceding constant INT#N or untyped signed-decimal INT value in 0..32767. The constant node is folded into the preset field and its separate layout is normalized. Only default, separate local instances are accepted. Clock and reset/load polarity and Q connections remain explicit. Connected or declared CV ports still require a separate output model and are rejected; no counter value connection is silently dropped.

Boundary presets 0/1/10/32767 pass graph import/export/reimport checks. Invalid type/range/expression, negated PV, wrong pins, custom type collisions and unsupported CV cases are tested. The optional counter_consumer_resave_preserves_imported_graphs Rust test verifies input/resaved hashes and compares both graphs and declarations after pinned Beremiz --counters load/save/reload; both pass. This supersedes the v0.763 import restriction. Native counter execution, CV, dynamic PV and CTUD remain separate work.

### Independent CTU/CTD execution (v0.765.0)

The native execution checker accepts --counters. It links unchanged Beremiz/STruC++ generated counter programs after validating XML/ST/C++/object hashes and toolchain/runtime-header evidence. Each program is seeded to every count 0..10 through actual reset/load and clock pulses, never by writing CV. From each seed it executes all 65,536 eight-scan combinations of clock and reset/load. A separate integer/edge oracle checks Q and the generated standard instance internal CV after every verification scan.

Both pass at PV=10: 5,767,168 verification scans per kind, 11,534,336 total; setup calls are additional and excluded from those counts. This covers held clocks, control dominance, edge history while reset/load is active, threshold transitions and saturation. The report records preset, seed values, sequence and scan counts plus executable hashes and diagnostics. CV is observed directly in the host test; it is not yet an editable Procerion FBD output. Other presets, CTUD, warm restart, task scheduling and physical I/O remain unverified.


### Counter CV editor support (0.766.0)

CTU and CTD now expose a second, typed INT output named CV in the FBD editor. Connections survive project serialization, reject BOOL targets and numeric negation, and compile to a separate INT signal assigned from the standard counter instance after each call. Fresh online values can be displayed at this port using the existing monitoring gates. The real build bridge verifies both the connected destination and generated signal as INT debug/Watch symbols.

Native execution of the directly generated FBD ST passed 5,767,168 verification scans per counter (11,534,336 total), covering all eight-scan clock/control combinations from initial counts 0..10 with PV=10. This tests the wired destination value and Q; it is a host execution check, not PLC scheduling or physical I/O acceptance.

Native graphical PLCopen XML mapping for secondary outputs remains pending. Export explicitly rejects CV-connected diagrams rather than mapping CV to Q. ST export remains available. Q-only counter XML interchange is unchanged. Timer ET, dynamic counter presets and CTUD remain separate work.


### Native counter CV interchange (0.767.0)

The CV restriction described above is superseded for CTU and CTD. Native FBD XML now declares Q and CV separately and maps CV connections using formalParameter="CV", including the secondary port coordinates. Import preserves the output pin index and INT type through downstream overloaded operators. Legacy Q-only counter XML remains accepted. Missing referenced CV declarations, duplicate CV declarations, CV negation and other unsupported output names are rejected.

The generated CTU/CTD CV fixtures and their Beremiz resaves pass the TC6 schema. The pinned Beremiz consumer loads, saves, reloads and generates ST for both. Reimport of its resaves preserves complete diagrams and declarations. These are interoperability checks, not physical runtime acceptance. Reproduce with the counter_cv_is test, validate_plcopen_beremiz.py --counter-cv --codegen (with the pinned checkout/dependencies), then the ignored counter_cv_consumer_resave test. ET, dynamic PV and CTUD remain pending.


### Timer ET and TIME (0.768.0)

TON, TOF and TP now expose ET as output pin 1 with explicit TIME type; Q remains BOOL on pin 0. FBD TIME input/output blocks connect without implicit INT conversion. Constants are entered as whole milliseconds (0..86400000) and compile as T#Nms; imported TIME literals use the existing exact, bounded duration parser. TIME initializers use T#0ms, including generated secondary and feedback signals. Arithmetic, conversions and selectors with TIME remain outside this increment.

Native graphical XML exports ET declarations, references and secondary-port coordinates, and imports them with exact TIME typing. Missing referenced ET declarations, duplicates, numeric negation and mismatched bindings are rejected. Q-only timer XML remains compatible. The earlier ET export limitation is superseded.

All three connected ET fixtures and their consumer resaves pass TC6 XSD validation. The pinned Beremiz consumer loads/saves/reloads and generates ST for them; reimport preserves full diagrams and declarations. The real compiler bridge confirms TIME debug symbols for both ET and its connected destination. Reproduce with timer_et_is, validate_plcopen_beremiz.py --timer-et --codegen, the ignored timer_et_consumer_resave test, and real_compiler_exposes_timer_et with PROCERION_TEST_ROOT. This does not yet assert ET timing through controlled-clock host execution or physical I/O.


### Connected ET execution evidence (0.769.0)

The native execution checker now accepts --timer-et, as do the ST-to-C++ and native-object checkers. It consumes the connected ET fixtures from 0.768.0 through the pinned Beremiz resave/code generation and STruC++ 0.7.0 without rewriting generated ST or runtime headers. Existing XML/ST/C++/object/toolchain/header hashes are checked before linking and execution.

With PT fixed at 1500ms, each of TON, TOF and TP passed 2097152 scans (all 65536 sixteen-scan input sequences at origins 0 and 86400000ms), totaling 6291456 scans. A separate behavioral oracle checks Q and the wired Elapsed TIME variable in exact nanoseconds, not the internal timer ET member. The schedule includes repeated timestamps and 1ms samples before, at and after preset boundaries; it also exercises input reset/retrigger behavior and held inputs. Default Q/Elapsed are checked before the first scan. Reports identify the fixed preset, clock offsets, verified outputs and local host scope.

Reproduce by generating timer_et_is fixtures, running validate_plcopen_beremiz.py --timer-et --codegen, validate_plcopen_compile.mjs <compiler-package> --timer-et, and validate_plcopen_native.py / validate_plcopen_execute.py with --timer-et and explicit MSVC/runtime paths. This completes the controlled-clock ET acceptance described above for PT=1500ms; it does not prove other presets, clock wrap/backward jumps, PLC scheduling or physical device behavior.


### Boundary-preset ET evidence and open zero-delay contract

The --timer-et corpus now has 12 fixtures: TON/TOF/TP at PT=0, 1, 1500 and 86400000ms. All pass Beremiz load/save/ST generation, STruC++ compilation and native object compilation; reimport of all 12 resaves preserves complete diagrams and declarations. The monotonic sixteen-scan schedule is generated relative to each preset and includes repeated timestamps; clock origins remain 0 and 86400000ms.

The nine positive-preset fixtures pass 2097152 Q/ET checks each (18874368 verified scans total). The three zero-preset fixtures fail the explicit immediate-timeout expectation (TON/TOF Q=IN, TP Q=false, ET=0): TON initially returns Q=false on rising input, TP initially Q=true, and TOF retains Q=true on falling input. The selected STruC++ 0.7.0 timer implementation reaches timeout on a subsequent scan. This is an unresolved first-scan contract/portability difference, not a universal claim that every runtime must implement the test expectation. The expectation is stored in the report, failures are retained, and the execution checker exits nonzero. No compiler source, standard timer library, generated ST or runtime header was patched to hide these differences.

Application behavior is unchanged by this test-only follow-up; the build remains 0.769.0. Physical runtime acceptance and clock discontinuities remain pending.


### Explicit fixed-zero timer contract (0.770.0)

Procerion now lowers fixed PT=0 in FBD directly: TON and TOF Q equals the current IN signal, TP Q is FALSE, and ET is T#0ms. No runtime timer call is emitted in that case. Positive PT values keep the existing timer call and ET mapping. This is an explicit Procerion source-generation contract; it does not change the installed standard timer implementation or arbitrary user-written ST timer calls.

Native graphical XML export of a zero-preset timer is rejected with a clear ST-export alternative, rather than claiming all consumers preserve this first-scan behavior. Import may retain the zero preset and build it using the explicit Procerion contract. Test-only raw standard-zero XML fixtures remain available to expose the previously observed consumer difference; those fixtures are not evidence that native zero-preset export is supported. Separate fbd-timer-zero ST-export fixtures and the --timer-zero checker mode verify the explicit lowering without rewriting consumer-generated ST.

The explicit zero-time ST-export path passed 2097152 Q/ET scans for each timer (6291456 total) after Beremiz load/save/ST generation, STruC++ and native compilation. All six input/resaved ST XML files pass TC6 XSD. The earlier raw-standard-zero failures remain a separate compatibility finding.


### TIME SEL/MUX (0.771.0)

SEL and MUX now accept TIME data ports, including timer ET wires. G remains BOOL and K remains INT; the result remains TIME. Invalid MUX indices produce T#0ms in generated ST. Mixed TIME/INT data inputs and TIME inversion are rejected. TIME arithmetic and comparisons remain outside this increment.

Native graphical TIME SEL export/import is supported. Native TIME MUX export is rejected with a clear ST-export alternative: the independent Beremiz/STruC++ path selects the last input for an invalid index, whereas Procerion promises zero. The raw native MUX interoperability fixture remains failing; generated consumer ST and runtime libraries are unmodified. This finding also motivates a separate audit of existing native MUX exports for other types.

Both selectors pass the separate ST-export -> Beremiz -> STruC++ -> native pipeline. SEL passes 72 exact-nanosecond checks, and MUX passes 2359296 checks: all 65536 signed INT indices with 36 input pairs from [0,1,999999,1000000,1500000000,86400000000000] ns. Reproduce with time_selectors_preserve, checkers --time-selectors for raw native comparison (MUX intentionally fails), and --time-selector-st for supported ST export. No physical runtime claim is made.


### Portable native TIME MUX mapping (0.772.0)

Native TIME MUX export is now supported through an explicit standard graph: each data index is compared against K using INT EQ, and TIME SEL nodes choose the matching input or T#0ms. There is no native MUX block in the exported graph, so an invalid index cannot silently select the last input. This supersedes the TIME MUX export rejection in 0.771.0; non-TIME MUX compatibility remains a separate audit.

The original project document is unchanged. Imported XML contains the expanded EQ/SEL chain with an explanatory comment, and subsequent exports keep the same chain size. The final SEL retains the original producer identity within the export transformation, preserving downstream connections. Expansion is bounded by the existing block/wire limits; excess size or exhausted IDs produces an error with an ST-export alternative. Generated positions stay within the supported canvas.

Independent checks cover native XML and ST export for SEL plus MUX with 2 and 16 data inputs, using all signed INT indices and six exact nanosecond values (36 input pairs). Each path performs 72 SEL and 2359296 checks per MUX variant, totaling 4718664 checks per path. The earlier raw native-MUX mismatch evidence is retained separately in the local raw-baseline test artifacts; runtime sources and generated consumer ST remain unmodified. No physical-device acceptance is claimed.


### Scalar MUX default preservation (0.773.0)

Native MUX export now uses bounded INT EQ / typed SEL chains for BOOL, INT, DINT and REAL as well as TIME. Invalid indices produce FALSE for BOOL and typed zero for numeric/TIME results. Input polarity and downstream connections are retained; original project diagrams are unchanged and imported XML exposes the expanded standard graph. The raw-MUX helper used by importer tests is test-only and cannot bypass lowering in production export. This supersedes the pending non-TIME MUX export audit from 0.772.0.

The independent --scalar-mux pipeline loads/resaves eight XML fixtures in the pinned Beremiz consumer, generates unmodified ST, compiles with STruC++ and MSVC, and executes every signed INT index with 2 and 16 data inputs. Both sizes pass 262144 BOOL, 1638400 INT, 1638400 DINT and 5308416 REAL checks each, totaling 17694720. Integer pairs include signed bounds. REAL results are compared bit-for-bit using finite extremes, signed zero, subnormals, infinities and quiet NaN. Test values enter via runtime variables; this does not expand the allowed literal syntax for nonfinite constants.

Use scalar_mux_export_has_portable_defaults to generate fixtures, then the existing four independent checkers with --scalar-mux and the ignored scalar_mux_consumer_resaves test. Repeated-export, size-limit and ID-exhaustion protections remain shared with TIME MUX. These are host execution checks, not physical runtime acceptance.


### Native fixed-zero timer mapping (0.774.0)

Fixed PT=0 TON/TOF/TP can now be exported as native FBD XML without relying on a standard timer implementation. The exported graph uses BOOL SEL: TON/TOF select FALSE/TRUE from IN, while TP selects FALSE for both branches. ET connections are redirected to a TIME input constant T#0ms. The former zero-preset native-export rejection is superseded. Positive presets retain their standard timer nodes and arguments; arbitrary user-written ST timer calls are unchanged.

The project document is not mutated. Q keeps its producer identity within the transformation, ET fanout shares a typed zero source, and input/output inversion is preserved. Reimport displays the expanded SEL/constant graph; subsequent export is stable. Generated constants have separate positions within the supported canvas, and oversized graphs or exhausted IDs fail with an ST-export alternative.

The --timer-zero-native pipeline independently validates three graphical XML files through Beremiz load/save/ST generation, STruC++ 0.7.0 and native host execution. Each timer passes 2097152 checks of Q and connected ET over all sixteen-scan input sequences at clock origins 0 and 86400000ms, totaling 6291456. The old raw standard-zero timer failures remain a separate consumer/runtime-contract observation; no standard library or generated consumer ST was patched. This is fixed-zero host acceptance, not physical PLC scheduling/I/O acceptance.


### Optional dynamic counter PV (0.775.0)

CTU and CTD now have a third INT input named PV. If no wire is connected, the stored fixed preset is used exactly as before; no new persisted field or schema version is required. Connecting PV overrides that fixed value, and disconnecting restores it. The inspector disables the fixed-value control while PV is wired. Missing-input diagnostics still require clock and reset/load, but not optional PV.

Dynamic PV retains the full signed INT range without an implicit clamp. CTU compares CV against the current PV each scan; CTD loads current PV when LD is active. Negative PV is therefore meaningful under the selected standard counter implementation, while the legacy fixed-preset editor remains bounded to 0..32767. Type mismatches and numeric inversion are rejected.

Native XML exports either an injected fixed PV constant or the actual typed wire. Import folds dedicated nonnegative INT constants where safe, but preserves variable/block-derived PV, negative INT constants, annotations and shared constant sources as wires. Existing project JSON remains readable and writable without additional fields.

The --dynamic-counters independent pipeline verifies CTU and CTD via Beremiz-generated ST, STruC++ and native execution. PV cycles through [-32768,-1,0,1,10,32767] with six phases; all 65536 eight-scan clock/control sequences run from seed counts 0 and 10. Each kind passes 6291456 checks of Q and wired CV (12582912 total); initialization scans are excluded. PV changes while clocks are held and while reset/load is active are included. These are host execution checks, not physical I/O acceptance.

### TIME comparison verification (0.777.0)
Native EQ, NE, LT, LE, GT and GE TIME fixtures pass unchanged Beremiz load/save/code generation, STruC++ compilation and MSVC execution. Each operator checks all 144 pairs of 12 signed nanosecond values, including INT64 limits and adjacent zero values (864 checks total). Original and consumer-resaved XML pass TC6 XSD validation. A separate Rust regression checks timer ET secondary-output wiring into a TIME comparison. These are offline software checks, not physical controller tests.

### Connected timer ET comparison checks (0.778.0)
Six additional native FBD fixtures connect TON.ET directly to EQ/NE/LT/LE/GT/GE. Each executes 176 checks with PT=1500ms, eight comparison limits and two clock bases. The schedule includes sub-millisecond values, the exact timeout, saturation, reset and restart. All 1,056 ET scans and the existing 864 scalar TIME comparisons pass unchanged Beremiz-generated ST through STruC++ and MSVC. Original/resaved XML (24 files) passes TC6 XSD; Procerion reimports all 12 consumer-resaved graphs and declarations without changes. Offline software evidence only.

### TIME MIN/MAX (0.779.0)
MIN and MAX support matching TIME inputs (2-16) and a TIME output. Native XML retains input order and exact types; mixed types and inverted TIME wires are rejected. Four independent native fixtures (MIN/MAX with 2/16 inputs) execute 5,184 checks using signed nanosecond values including INT64 limits and every input position. The complete TIME corpus now has 16 fixtures; all pass Beremiz load/save/reimport, unchanged ST generation, STruC++ compilation and MSVC execution. Original and resaved XML (32 files) pass TC6 schema validation. This does not enable TIME arithmetic or establish physical-runtime compatibility.

### TIME LIMIT (0.780.0)
LIMIT accepts matching TIME bounds/value and produces TIME. Equal bounds return that bound; reversed bounds return T#0ms. ST uses explicit comparisons with a typed zero. Native FBD export expands TIME LIMIT into MIN/MAX/LE/SEL plus a TIME zero constant, preserving downstream connections and the original editable document. Imported native XML therefore shows the expanded nodes, rather than a LIMIT block. Arbitrary external native LIMIT nodes remain outside this mapping. Expansion rejects diagram-limit and ID exhaustion; no source document is modified. The unchanged Beremiz/STruC++/MSVC chain verifies both native and ST exports against 1,728 signed-nanosecond triples each (3,456 total), including INT64 limits. All 18 TIME corpus fixtures execute successfully; 36 original/resaved XML files pass TC6 schema checks. Offline software validation only.

### Portable falling edges and output inversion (0.781.0)
FBD falling edges export as NOT -> R_TRIG, gated by an SR latch that records whether the effective input has ever been TRUE. This suppresses the initial FALSE pulse while preserving later falling transitions. Original projects are unchanged; reimport shows the standard expanded graph. Each detector owns distinct edge/latch instances. Raw F_TRIG import remains rejected because its initial-state semantics may differ; this does not add native LD falling-edge interchange.
The pinned Beremiz consumer drops outVariable.negated during ST generation. BOOL output-wire inversion now exports as an explicit NOT node instead. The failing baseline is retained separately from corrected evidence. Five fixtures cover every 16-scan input sequence with all input/output polarity combinations plus 65,536 eight-scan dual-input sequences: 4,718,592 host scans total. All pass unchanged Beremiz ST, STruC++ and MSVC execution. Ten original/resaved XML files pass TC6 XSD and graph/declaration reimport checks. Physical runtime acceptance remains separate.

### F_TRIG startup profiles (0.782.0)
F_TRIG alone does not establish a portable first-scan contract across the examined runtime libraries. The installed STruC++ 0.7.0 edge_detection.st initializes its retained M to TRUE and computes Q := NOT CLK AND NOT M, suppressing the initial FALSE pulse. The previously examined matiec form can pulse. An attempted unconditional NOT/R_TRIG import mapping was rejected after the unchanged-library execution check exposed this difference; its failed evidence is retained separately. No such automatic mapping is enabled.
Raw F_TRIG XML import now gives an explicit startup-profile diagnostic. Use reviewed ST or an explicit graph with the intended startup behavior until runtime/plugin-backed profile selection exists. Procerion Falling still waits for a real TRUE-to-FALSE transition.
The verification corpus compares the actual installed F_TRIG library, explicitly selected Procerion no-initial-pulse native export and ST export for both input polarities: six fixtures, 6,291,456 scans. Together with existing falling-edge cases, all 11 fixtures pass 11,010,048 host scans. Twenty-two XML files pass TC6 schema validation; seven importable native graphs retain their diagrams/declarations across consumer resaves. These checks establish the stated installed-library behavior, not a universal F_TRIG or physical runtime guarantee.

## Kontrakt for flanker i fremtidig Procerion Runtime

Avklart 2026-11-10. Dette er implementerings- og akseptansekrav, ikke en erklæring om at runtime-en eller profilvalget allerede er implementert. Det erstatter ikke de historiske verifikasjonsresultatene ovenfor.

### Referansegrunnlag og valgt standardprofil

For standardbibliotekets `F_TRIG` skal den fremtidige Procerion Runtime bruke en eksplisitt profil med oppstartspuls: etter kald initialisering gir første kall med `CLK=FALSE` `Q=TRUE`; neste kall med fortsatt FALSE gir `Q=FALSE`. Første kall med TRUE gir FALSE; en påfølgende TRUE-til-FALSE-overgang gir TRUE. Utgangen er en puls over ett **kall av instansen**, ikke en veggklokketid eller nødvendigvis ett task-skann.

Dette valget følger oppstartsoppførselen CODESYS knytter til IEC 61131-3 fra utgave 2, og som Siemens beskriver for IEC F_TRIG. Det er et kildebelagt designvalg basert på leverandørdokumentasjon; den lisensierte normative IEC-teksten er ikke gjennomgått her. Eksakt standardutgave og normative krav skal avklares før en påstand om full IEC-konformitet.

En separat navngitt kompatibilitetsprofil skal kunne undertrykke oppstartspulsen. Neuron/logi.CAD dokumenterer denne varianten med henvisning til IEC TR 61131-8. Retningslinjen og standardprofilen må ikke fremstilles som samme oppstartskontrakt. Installerte STruC++ 0.7.0 og dagens Procerion FBD Falling har ingen puls ved første FALSE; dette gjør dem ikke universelt representative for alle F_TRIG-implementasjoner.

### Entydig tilstandsmodell

Referansealgoritmen bruker minne om **forrige CLK-verdi**, slik at navn og initialisering ikke forveksles med biblioteker som lagrer invertert CLK:

```text
F_TRIG, profil med oppstartspuls:
    PreviousCLK := TRUE ved kald initialisering
    Q := FALSE før første kall

F_TRIG, profil uten oppstartspuls:
    PreviousCLK := FALSE ved kald initialisering
    Q := FALSE før første kall

Ved hvert faktisk kall, begge profiler:
    Q := PreviousCLK AND NOT CLK
    PreviousCLK := CLK
```

De to profilene skiller seg bare i kald initialtilstand. `R_TRIG` i standardprofilen bruker `PreviousCLK=FALSE` og `Q := CLK AND NOT PreviousCLK`, og kan derfor gi puls ved første TRUE. Symmetrisk undertrykking av alle førstegangspulser er en eventuell separat funksjon, ikke en skjult endring av R_TRIG.

Hver instans eier sitt minne. Oppdater Q før PreviousCLK. Et kall uten flanke skal sette Q til FALSE; Q må ikke bli hengende TRUE etter at instansen kalles igjen. En instans som ikke kalles, verken sampler CLK eller oppdaterer Q/minnet. To kall av samme instans i samme task-skann er to sekvensielle kall: andre kall ser tilstanden fra første kall. Pulsbredde må derfor ikke implementeres som «hold TRUE til neste task-skann». Deling av samme instans mellom samtidige tasks skal avvises inntil en eksplisitt serialiserings-/eierskapsmodell finnes.

### Nettverksrekkefølge i LD og tilhørende funksjonsblokker

LD-nettverk skal kjøres i kildeorden. Hver flankekontakt sampler sin inngang og oppdaterer egen historikk ved nettverkets kall, også når en forankoblet kontakt sperrer strømveien. Nettverkets sammenligning må bruke den aktuelle flankepulsen; spolen behandles deretter. En skriving fra en tidligere spole er synlig for senere nettverk i samme programkall, og en senere reset-spole kan derfor overstyre en tidligere set-spole.

Kompilatoren må ikke flytte en sammenligning eller AND-beregning foran et nettverk som skriver en av de leste variablene. At en funksjon er tilstandsløs gjør ikke slik flytting gyldig når operandene endres under programkallet. Dette er en eksplisitt Procerion-kontrakt som skal testes i fremtidig runtime. Kombinerte LD-kjøretester i 0.792.0 avdekket og retter en slik kodegenereringsforskjell i eksporten til den undersøkte Beremiz-versjonen. Fysisk runtime-akseptanse gjenstår.

### Oppstart, reset og beholdt tilstand

- Kald oppstart, reset som initialiserer instansen, og ny instans bruker den valgte profilens initialverdier. Det er første **kall**, også om det skjer sent i kjøringen, som avgjør første utgang.
- Ved varmstart initialiseres ikke-retinert flankeminne etter profilens regel. Bare uttrykkelig retinert, gyldig og kompatibelt flankeminne kan gjenopprettes. Ingen global antakelse om at all FB-tilstand er retinert.
- Gjenopprettet PreviousCLK sammenlignes med faktisk CLK ved neste kall. En endring mens programmet var stoppet kan derfor gi puls. Undertrykking eller resampling etter omstart må være en separat dokumentert policy; det skal ikke skje stille.
- Q skal være en transient utgang i den nye runtime-kontrakten: initialiser FALSE ved gjenoppretting og beregn den på første kall; ikke spill av en tidligere lagret puls. Dette er et Procerion-designkrav, ikke en udokumentert påstand om alle leverandørers retensjon.
- Vanlig STOP/RUN som ikke initialiserer programmet, og online change, må ha dokumenterte regler for tilstandsbevaring. Online change kan bevare tilstand bare når instansidentitet, datatype og semantikkprofil er kompatible; ellers kreves eksplisitt gjennomgang før kjøring.

### IDE, plugins og eksisterende prosjekter

Standardutgave, bibliotekversjon, kald oppstart, retensjon og restart-policy skal inngå i en versjonert semantikkprofil fra runtime-pluginen. Profilen må lagres/låses med prosjektets mål og byggartefakt, og kontrolleres ved bygg og utrulling. Et generelt «støtter F_TRIG» er utilstrekkelig.

Dagens FBD Falling skal fortsatt bety «vent på en reell TRUE-til-FALSE-overgang». En ny runtime-standardprofil må ikke endre eksisterende prosjekter eller gjøre samme kilde forskjellig mellom ST, FBD og LD. Adapteren må bevare kildens valgte kontrakt gjennom eksplisitt kodegenerering, eller gi en blokkerende feil. Ved konvertering til en annen kontrakt skal en migreringsgjennomgang vise første-skann-forskjellen.

Rå PLCopen XML med F_TRIG angir ikke alene hvilken av de undersøkte bibliotekprofilene som er ment. Import må kreve kjent, verifisert kildeprofil eller et eksplisitt, lagret brukervalg. Ukjent profil forblir en blokkerende feil. Fra 0.783.0 finnes eksplisitt kildeprofilvalg i importgjennomgangen, med lagret nettverksnotat og eksplisitt graf. Automatisk verifisering og låsing mot en runtime-plugin gjenstår.

### Påkrevde akseptansetester før runtime-implementeringen godkjennes

- Kald første FALSE: standardprofilen gir TRUE, FALSE ved to kall; profilen uten oppstartspuls gir FALSE, FALSE.
- Kald første TRUE, deretter FALSE, FALSE: begge gir FALSE, TRUE, FALSE.
- Holdt TRUE, holdt FALSE og gjentatte TRUE/FALSE-overganger; inngangs-/utgangsinvertering; instans opprettet etter at tasken har startet.
- To uavhengige instanser, betingede/utelatte kall og to kall av samme instans i ett task-skann.
- Kald reset, varmstart med og uten beholdt PreviousCLK, inngang endret mens programmet var stoppet, STOP/RUN og kompatibel/inkompatibel online change.
- Samme kildekontrakt i ST/FBD/LD, XML-rundtur, runtime-bytte, manglende/ukjent profil og migreringskontroll.
- Uavhengig test på den faktiske nye runtime-en, inkludert restart/retensjon. De eksisterende host-testene mot STruC++ bekrefter bare den undersøkte bibliotekversjonen og erstatter ikke disse testene.

### Kilder

- [CODESYS: SF_F_TRIG og forskjellen mellom IEC-utgaver](https://content.helpme-codesys.com/en/CODESYS%20Safety%20Extension/sf_f_trig.html). Kilden brukes for oppstartsbeskrivelsen; dette dokumentet gjør ingen påstand om funksjonell sikkerhetssertifisering.
- [Siemens STEP 7 V21: F_TRIG og oppstart](https://docs.tia.siemens.cloud/r/en-us/v21/scl-s7-1200-s7-1500-s7-1200-g2/bit-logic-operations-s7-1200-s7-1500-s7-1200-g2/f_trig-detect-negative-signal-edge-s7-1200-s7-1500-s7-1200-g2).
- [Neuron/logi.CAD: F_TRIG etter IEC TR 61131-8](https://help.neuron-automation.eu/Documents/NPE/V3.23.1/EN/F_TRIG_block.html).
- [Undersøkt matiec-kilde](https://raw.githubusercontent.com/beremiz/matiec/master/lib/edge_detection.txt). Flytende master-referanse, kildeundersøkelse, ikke et versjonslåst eller fysisk runtime-akseptansebevis.
- Lokalt undersøkt og host-kjørt STruC++ 0.7.0: `libs/sources/iec-standard-fb/edge_detection.st`, med `VAR RETAIN M : BOOL := TRUE`. Merk at dette M lagrer invertert CLK; det er ikke samme tilstandsrepresentasjon som PreviousCLK ovenfor.

### Eksplisitt F_TRIG-kildeprofil ved import (0.783.0)

PLCopen-import av native FBD F_TRIG åpner nå en forhåndsvisning med et påkrevd valg av kildens oppstartsoppførsel. Ingen profil er forhåndsvalgt. «First FALSE produces one pulse» konverteres til NOT + R_TRIG; «Wait for a TRUE-to-FALSE transition» konverteres til Procerion Falling. Valget gjelder alle native FBD F_TRIG-instanser i denne filen. ST-kall endres ikke. Filer med blandede kildeprofiler må avklares/separeres før import; velg ikke profil ut fra mottakerens standard alene.

Profilbytte reparses fra det uendrede XML-snapshotet og erstatter hele forhåndsvisningen; det kjedes ikke nye konverteringer på en tidligere konvertering. Uavklart valg eller andre parserfeil tømmer forhåndsvisningen og blokkerer Import all. Prosjekt-/målbytte, navnekollisjoner og manglende blokkstøtte kontrolleres fortsatt før atomisk innsetting. Ingen import erstatter eksisterende objekter eller endrer en kontroller.

Valgt kildekontrakt blir bevart i de faktiske blokkene og et nettverksnotat, som følger prosjektlagring og eksport. Dette er et eksplisitt kildekonverteringsvalg; det implementerer ikke den fremtidige plugin-/artefakt-låste runtime-profilen eller den nye runtime-en. Det endrer ikke eksisterende prosjekter eller dagens Falling-standard. Standard parse-API uten profil avviser fortsatt rå F_TRIG.

Testsuiten har 1,246 beståtte automatiske tester. Profilvalg, tilbakestilling til uavklart valg, bevart notat/graf, atomisk import, ugyldige felter og foreldet mål er kontrollert. Begge kildeprofiler og begge inngangspolariteter kjøres etter native XML- og ST-eksport: 8,388,608 verifikasjonsskann. Hele flankekorpuset har 15 filer og 15,204,352 beståtte host-skann, inkludert rå STruC++ F_TRIG og tidligere flankeeksport. Alle 30 original-/resave-filer består TC6 XSD. Importerbare native grafer og begge eksplisitte tolkninger av rå F_TRIG bevarer grafer/deklarasjoner etter Beremiz-lagring. Fysisk runtime-akseptanse og native LD F_TRIG er fortsatt separate punkter.

### LD-flanker med eksplisitt oppstart (0.784.0)

Importdialogens kildeprofil gjelder nå både native FBD F_TRIG og native LD-kontakter med edge="falling". Ingen profil er forhåndsvalgt. Begge språk bevarer den valgte kontrakten og noterer kildevalget i nettverks-/rungkommentaren. Standard parse uten profil avviser fortsatt tvetydige fallende flanker. ST-kall omskrives ikke, og automatisk plugin-/artefakt-låsing er fortsatt fremtidig arbeid.

LD skiller mellom vanlig N (Falling, PreviousCLK initialiseres FALSE) og N* (FallingInitialPulse, PreviousCLK initialiseres TRUE). N* gir derfor puls på første kall med FALSE. Begge bruker Q := PreviousCLK AND NOT CLK før PreviousCLK oppdateres. Samples tas fra kontaktens BOOL-variabel ved hvert rung-kall, også når en annen kontakt sperrer grenen. Hver kontaktinstans har sitt eget minne. Begge variantene er synlige i egenskaper/kontekstmeny; N* vises også i grafikken, Git-diagramdiff og SVG-rapport.

N* krever Ladder-skjema 9. Validering avviser N* under eldre skjema; lagring, kopiering/innliming og egenskapsendring bevarer/oppgraderer skjema eksplisitt. Eksisterende dokumenter og vanlige N-kontakter beholder tidligere initialisering. Eldre Studio-versjoner som ikke kjenner skjema 9 kan ikke lese N*-dokumenter; det er ingen stille nedgradering av semantikken. Prosjektets ytre skjema endres ikke av dette nested Ladder-skjemaet.

Begge variantene kan eksporteres som ST. Native LD-eksport av fallende kontakt er fortsatt blokkert med ST-alternativ, fordi direkte edge="falling" ville overlate oppstartsvalget til mottakerens bibliotek. En portabel native LD-eksport krever en egen eksplisitt mapping. Negert flanke-kontakt, flanke-coil og øvrige ustøttede LD-konstruksjoner blir fortsatt avvist selv etter profilvalg.

Uavhengig kjøring dekker rå LD i installert bibliotek og ST-eksport av begge valgte profiler. Alle 65,536 åtte-skannsforløp for inngang og sperrekontakt kjøres per fil (524,288 skann): 1,572,864 LD-skann totalt. En separat kontaktinstans uten sperre bekrefter at sampling ikke skyves til grenen åpner. Hele flankekorpuset har nå 18 filer og 16,777,216 beståtte host-skann; alle 36 original-/resave-XML-filer består TC6 XSD. Begge profilene gir samme LD-modell/deklarasjoner etter Beremiz-lagring. 1,249 automatiske tester består, inkludert profilvalg/import, schema-gating, serialisering og clipboard. Fysisk runtime-/restartakseptanse gjenstår.

### Portabel native LD-eksport av N/N* (0.785.0)

GUI-eksporten støtter nå begge fallende kontaktvarianter i native LD XML. Hver fallende kontakt erstattes bare i eksportkopien av tre forberedende runger: Sample := kildevariabel, Pulse := Previous AND NOT Sample, og Previous := Sample. Deretter evalueres den opprinnelige rungen med en nivåkontakt som leser Pulse. Sampling skjer én gang per kontaktinstans/rung-kall, uavhengig av innkommende strømflyt. Forberedelsene ligger rett før sin opprinnelige rung, slik at coil-skriving og senere lesing beholder rekkefølgen.

Eksportkopien får egne lokale BOOL-variabler for Sample, Previous og Pulse. Previous initialiseres FALSE for N og TRUE for N*; de andre initialiseres FALSE. Filen bruker ikke edge="falling" eller F_TRIG, og mottakerens flanke-bibliotek bestemmer derfor ikke denne oppstartsoppførselen. Navn velges uten case-insensitive kollisjoner med deklarasjonenes symboler. Opprinnelige kommentarer, coil-moduser og kildeprosjektet beholdes. Det opprettes ingen retinert tilstand eller hardware-konfigurasjon.

`plcopen_ld::portable_body` returnerer både XML og utvidede eksportdeklarasjoner. Begge må brukes når kildebunten bygges; initverdiene må ikke droppes. Den enkle interne `body`-koderen avviser fortsatt rå fallende kontakt og brukes først etter utvidelsen. Originale prosjekter/deklarasjoner muteres ikke.

Gjenimport viser vanlige nivåkontakter og hjelpespole-runger med eksplisitt tilstand. Det gjenopprettes ikke automatisk en kompakt N/N*-kontakt. Filen kan importeres uten å gjette flankeprofil, fordi tilstand og logikk er eksplisitte. Ny eksport legger ikke til flere tilstandsrunger. Utvidelsen begrenses til 128 runger totalt, med ST-eksport som alternativ ved overskridelse; 32 enkle kilderunger med én flanke hver gir 128 eksportrunger, mens 33 avvises. Timere, tellere, sammenligninger, deaktiverte runger og andre fortsatt ustøttede native LD-konstruksjoner blir ikke omgått av denne mappingen.

Fire nye native LD-fixturer består 4,194,304 host-skann gjennom uendret Beremiz/STruC++/MSVC. Begge profiler dekker sperrekontakt, separate instanser, set/reset med samtidig signal og lesing av tidligere coil-skriving i samme kall. Hele flankekorpuset har 22 filer og 20,971,520 beståtte host-skann. Alle 44 original-/resave-XML-filer består TC6 XSD; komplette diagrammer og deklarasjoner bevares etter consumer-lagring. 1,250 automatiske tester består, inkludert navnekollisjon, uendret original, én sampling, grenseverdier og stabil ny eksport. Fysisk runtime-/restart-/retensjonsakseptanse er fortsatt ikke gjennomført.


## 0.786.0: portable native LD rising edges

Native LD export now expands rising contacts (P), as well as falling contacts (N/N*), into explicit BOOL sample, pulse and history rungs. Rising history starts FALSE; its pulse is Sample AND NOT PreviousCLK. Each contact instance samples once before evaluating the original rung, independently of incoming rung power. Falling history retains its selected startup behavior. Mixed rising/falling branches preserve source order and per-instance state. Export only augments the exchanged declarations and graph; the source project remains unchanged.

The 128-rung limit applies after expansion, including rising edges. Larger graphs are rejected with an ST-export alternative. Direct low-level XML encoding still supports raw rising contacts for reference fixtures; the normal GUI export uses the portable expansion.

Validation: mixed P/N and P/N* structural round trips, explicit initialization/polarity, history ordering, per-instance source reads, export idempotence and the rising-edge expansion boundary pass. Full Rust suite: 1251 passed, 98 optional tests ignored. This increment does not add an independent consumer execution proof for the new rising/mixed fixtures or physical runtime acceptance.


## 0.787.0: independent execution of portable LD rising/mixed edges

The pending 0.786 consumer check now passes: native rising-only LD plus mixed P/N and P/N* graphs are loaded/saved/reloaded by pinned Beremiz 09bc6831d0d42fafc4c10c04c3678d57f12cb95b, converted to ST, compiled by unchanged STruC++ 0.7.0 standard sources, then compiled and executed locally with MSVC. The harness uses an independent previous-input oracle and enumerates every 8-scan pair-input sequence for rising-only LD (524,288 scans), and every 6-scan three-input sequence for each mixed profile (1,572,864 scans each). It checks both the gated output and a separate ungated contact instance, including startup, blocked rung power, repeated values and simultaneous transitions.

All 25 edge fixtures pass, totaling 24,641,536 checked host program scans. All 50 original/resaved XML files pass TC6 XSD validation; the optional consumer-resave test confirms the seven portable LD fixtures retain their graph and declarations. Full Rust suite: 1251 passed, 98 optional tests ignored; the specific resave test was run separately and passed. This proves the tested host toolchain behavior, not physical PLC I/O, scheduling or warm-restart retention.


## 0.788.0: LD writes between edge instances

Two additional portable native LD fixtures verify sequential writes between independent contact instances. The first rung combines Gate, rising A and falling B, then writes its result back to A. A later rung has separate rising-A/falling-B instances; these must sample the newly written A, while the first rung's history must retain the original sampled input. A final level contact exposes the written value at Lamp. Both no-initial-pulse and initial-pulse falling profiles are covered.

An independent host oracle enumerates every six-scan sequence of A, B and Gate: 1,572,864 checked program scans per fixture, 3,145,728 new scans total. Both fixtures pass unchanged Beremiz -> STruC++ -> MSVC generation/execution. The full 27-fixture edge corpus passes 27,787,264 checked scans. Nine portable native LD fixtures retain graphs and declarations after consumer save/reload; all 54 original/resaved XML files pass TC6 XSD validation. Full Rust suite: 1252 passed, 98 optional tests ignored; the specific consumer-resave test passes when run separately. No production semantic change was needed; this increment adds regression evidence for existing sequential behavior. Physical scheduler, I/O and restart/retention acceptance remains pending.


## 0.789.0: actionable native LD export diagnostics

Unsupported native LD programs now report all blocking networks together, including program name, 1-based network number, network name and concrete reason: disabled network, timer kind, counter kind or INT comparison. The normal portable exporter performs this preflight before edge expansion; the lower-level raw encoder uses the same network checks and additionally identifies falling contacts requiring portable state expansion. No partial exchange body is returned. The message directs users to ST export to preserve existing logic.

Expansion-limit errors now state the program name, required rung count, original network count, number of generated edge-state rungs and 128-rung limit. For example, 33 networks with one edge each require 132 rungs (33 source plus 99 state rungs). Diagnostics do not modify the source project, change supported semantics or silently omit blocked networks.

Validation: multi-network TON/CTU/comparison/disabled-network diagnostics, identical raw/portable preflight for non-edge blockers, checks with edge expansion enabled, expansion-size accounting and source immutability pass. Full Rust suite: 1253 passed, 98 optional tests ignored. This diagnostic-only increment does not add physical runtime acceptance or new graphical timer/counter/comparison support.


## 0.790.0: native LD INT comparison export

Native LD export now supports the editor's INT EQ/NE/LT/LE/GT/GE comparisons. Two INT operand inVariables feed a standard comparison function. A separate standard AND function combines its BOOL result with the rung's merged contact paths before the original coil. This avoids EN/ENO and disabled-function output-retention assumptions. Source coil mode, rung order and portable edge-state expansion remain unchanged. Operands are checked by the existing INT compiler, including -32768..32767 constants; the source project is not modified. Timers, counters and disabled LD networks remain blocked with network-specific ST-export guidance.

Import of these comparison-containing LD bodies is deliberately still rejected: the current importer cannot yet map the comparison/AND graph back to a Ladder comparison. Existing native comparison-free LD round trips remain supported. This is export support, not a complete graphical import/export round trip.

Six independent consumer fixtures cover every signed INT Left value against Right = -32768, -32767, -1, 0, 1, 32766, 32767. Each pair is executed with Gate TRUE, FALSE, TRUE, catching stale outputs when rung power changes. Beremiz save/reload and unchanged ST generation, STruC++ compilation and MSVC host execution pass 1,376,256 scans per operator (8,257,536 new scans). Full mixed fixture corpus: 33 files and 36,044,800 checked scans, all passing. All 66 original/resaved XML files pass TC6 XSD; existing portable LD resave equivalence test passes. Full Rust suite: 1254 passed, 98 optional tests ignored. Constant operands, parallel paths and comparison plus portable-edge expansion are additionally exercised by structural export tests; physical runtime acceptance remains pending.

Consumer integration exposed missing block-pin and block-output connection positions in initial drafts; the exporter now emits these coordinates. Failed draft fixtures are retained as local test evidence. No consumer or runtime code was patched to make the tests pass.


## 0.791.0: native LD INT comparison import

The reviewed 0.790 comparison/AND export shape now imports into the existing Ladder Comparison model: one EQ/NE/LT/LE/GT/GE block with two distinct simple INT inVariables, feeding IN2 of a standard AND whose IN1 carries the rung's contact/rail paths. Its OUT must be the sole input of the destination coil. The importer preserves operand order, operator, parallel contact paths, original coil mode and rung documentation. Comparison-containing documents use Ladder schema 8 (or schema 9 when an explicit first-FALSE falling profile requires it). Exported portable edge-state rungs remain ordinary LD rungs.

The importer checks exact IN1/IN2/OUT pins, producer-before-consumer execution order, one-coil ownership, declared INT types or signed INT constants, and absence of unused or shared comparison/input elements. EN/ENO, hidden/stateful/negated pins, instanceName, compound operand expressions, non-INT operands, unknown operators and ambiguous graphs are rejected. Custom EQ/NE/LT/LE/GT/GE/AND definitions in the source file or destination project block this standard mapping. Existing target capability checks and atomic import preview/apply still apply; incompatible targets are not enabled by this mapping. General LD function-block import remains outside this subset.

Validation: all six original and Beremiz-resaved native comparison bodies produce matching LD models and declarations, and native re-export is stable. Six additional ST fixtures generated from the imported model pass independent Beremiz -> STruC++ -> MSVC execution: 1,376,256 scans per operator, 8,257,536 new checked host scans. Full corpus: 39 fixtures / 44,302,336 checked host scans, all passing. All 78 original/resaved XML files pass TC6 XSD validation. Full Rust suite: 1256 passed, 98 optional tests ignored; the optional 15-fixture native LD consumer-resave test passes when run separately. Negative graph/type/collision cases and application through the import preview are covered. Combined graphical edge/comparison/coil hardware acceptance and restart/retention tests remain pending.


## 0.792.0: combined LD acceptance and demand-evaluated comparison blocks

Combined fixtures now include parallel contact paths, rising A and falling B, both falling startup profiles, changing signed INT comparisons, set/reset precedence, immediate downstream reads and a negated coil. Each native diagram and its imported-model ST form is checked against an independent oracle over all 1,048,576 five-scan sequences of four BOOL inputs (A/B/Gate/Reset). Six signed INT boundary pairs vary deterministically across those scans; this does not enumerate every possible integer sequence. Four fixtures pass 5,242,880 scans each: 20,971,520 additional checked host scans.

The first native fixtures failed while imported-model ST passed: the inspected Beremiz generator moves LD function blocks with explicit executionOrderId ahead of all coils. AND therefore read the previous edge-pulse locals before their sample/pulse helper rungs executed. Baseline failures were reproducible at wait sequence 1 / scan 1 and initial-pulse sequence 0 / scan 0, and retained with original XML, generated ST and execution reports. This is a consumer code-generation ordering mismatch, not a measured physical PLC difference.

Comparison/AND blocks in new LD exports omit explicit block executionOrderId, so the consumer computes them on demand at their owning coil, after preceding state rungs. Contact/coil execution IDs and geometry remain ordered. The importer accepts this reviewed demand-evaluated shape, checks explicit operand orders against the owning coil interval, and rejects older explicitly ordered comparison graphs if their contact paths read a variable written by an earlier network. Such ambiguous/stale-value forms require re-export with the corrected exporter or reviewed ST exchange. Ordinary comparison-only graphs without those earlier-write dependencies retain their existing mapping. No consumer or runtime library was patched.

All 43 fixture programs pass the unchanged Beremiz -> STruC++ -> MSVC pipeline, totaling 65,273,856 checked host scans. All 86 original/resaved XML files pass TC6 XSD, and the optional 17-fixture native LD model/declaration resave test passes. Full Rust suite: 1257 passed, 98 optional tests ignored. Regression tests cover rejection of the earlier unsafe ordered-block shape. The future Procerion Runtime contract above now explicitly forbids hoisting calculations ahead of writes to their inputs. Physical scheduler, I/O, restart and retention acceptance remain pending.


## 0.793.0: comparison input role detection on LD AND blocks

The reviewed native LD comparison pattern now accepts the comparison result on either IN1 or IN2 of the final rung-power AND. The other input must remain a valid contact/rail path. The importer identifies the comparison by its producer block and requires exactly one comparison side; it does not infer operand roles from geometry or input element order. The integer comparison's own IN1/IN2 operands retain their order, including noncommutative LT/LE/GT/GE. Canonical native re-export places rung power and the comparison result in the existing standard layout.

All six operators have model-equivalence and canonical re-export checks with swapped AND pins. Combined parallel-edge/comparison/set-reset/inverted-coil graphs also map to the same model after swapping their AND inputs. Duplicate comparison sides and the unsafe explicitly ordered earlier-write form remain rejected for either orientation. Existing pin/type/ownership/unused-node/custom-definition checks are unchanged; broader LD function graphs remain unsupported.

Independent native LT and imported-model ST execution both pass all signed INT Left values against seven Right boundary values with changing Gate: 1,376,256 scans each, 2,752,512 additional checked host scans. The full 45-fixture corpus passes 68,026,368 checked host scans. All 90 original/resaved XML files pass TC6 XSD validation; the optional 18-fixture native LD consumer-resave comparison passes. Full Rust suite: 1258 passed, 98 optional tests ignored. Physical runtime acceptance remains pending.


## 0.794.0: direct comparison-to-coil LD import

The importer now accepts a recognized stateless INT EQ/NE/LT/LE/GT/GE block whose OUT is the sole input of an LD coil, without a rung-power AND or left power rail. The model stores one empty contact branch (implicit TRUE power) plus the existing INT Comparison. Normal, negated, set and reset coils retain their source mode. Canonical re-export emits the existing left-rail/comparison/AND form with TRUE rung power; this normalizes layout while preserving the condition.

The comparison retains exact input/output validation, declared INT or supported integer-constant operands, producer/coil execution bounds, distinct input elements, single-coil ownership and custom-definition collision checks. Extra coil inputs, unrelated blocks, wrong operand types and leftover unused elements or rails are rejected. Ordinary contact-based LD still requires its left rail. This expands only the reviewed direct comparison shape; general LD function graphs remain outside the mapping.

Model and canonical re-import tests cover all six operators with all four coil modes (24 combinations). Independent LT execution compares the original direct diagram, normalized native export and imported-model ST, with every signed INT Left value, seven Right boundaries and changing unused Gate. All three forms pass 1,376,256 scans each, proving that no Gate condition is introduced: 4,128,768 additional checked host scans. The full corpus passes 48 fixtures / 72,155,136 checked host scans. All 96 original/resaved XML files pass TC6 XSD validation; the optional 20-fixture native LD model/declaration resave test passes. Full Rust suite: 1259 passed, 98 optional tests ignored. Physical runtime acceptance remains pending.


## 0.795.0: typed decimal INT operands in LD

LD comparison operand fields and native LD import now accept signed decimal INT# constants, case-insensitively: INT#100, INT#-32768 and int#+32767. The shared operand validator checks the complete signed 16-bit range before code generation. Project/TOML storage retains the entered spelling. Generated ST uses the checked canonical decimal value; native LD XML export also normalizes typed constants to decimal operands. Native re-import therefore preserves the value and INT validation rather than the original type-prefix spelling. Variable bindings retain their existing export spelling. The comparison inspector shows an INT# example.

Other typed literal kinds (including DINT#/UINT#), radix forms, underscore-separated numbers, real values, expressions and out-of-range payloads remain rejected for INT comparison operands. No implicit narrowing, wrap or rounding is introduced. Tests cover signed bounds, case and explicit plus signs, zero normalization, malformed payloads, injection-like text, TOML persistence, raw typed-input import, normalized XML and stable re-export.

The initial native draft kept signed INT# tokens in XML. Beremiz accepted them, but unchanged STruC++ 0.7.0 rejected the resulting signed typed INT tokens in ST. Failed XML, generated ST and compiler reports are retained locally. Normalizing during our export avoids rewriting consumer ST or patching the toolchain. This feature concerns LD fields and exchange; raw signed typed INT syntax in the ST editor remains subject to the existing target/compiler diagnostics.

Independent native and imported-model execution each exercise every signed INT Left value with changing Gate against typed -32768 and +32767 boundaries: 196,608 scans per fixture, 393,216 additional checked host scans. Both pass. The full corpus passes 50 fixtures / 72,548,352 checked host scans. All 100 original/resaved XML files pass TC6 XSD validation; the optional 21-fixture native LD model/declaration resave test passes. Full Rust suite: 1260 passed, 98 optional tests ignored. Physical runtime acceptance remains pending.


## 0.796.0: controlled sharing of LD comparison input elements

The native LD importer now accepts one simple INT inVariable feeding both input pins of a single comparison. All six operators retain the two identical operand expressions in the Ladder model. It also permits a checked fixed INT literal input element to be reused by comparisons in multiple networks, including both pins of a later comparison. Literal identity is determined by the shared signed-INT operand validator with no variable bindings, so a variable name cannot be mistaken for a constant.

Variables shared across networks, shared function blocks, unsupported expressions/types, unused elements and contradictory producer/coil orders remain rejected. Only immutable literal inputs are exempted from the prior-network ownership/lower-order check; the upper owning-coil execution bound still applies. Normal re-export creates independent operand elements with the same values, preserving model semantics rather than the source's pooling layout. This extends the earlier distinct-input restriction only for these reviewed pure operand cases.

Tests cover all six same-input operators, constant pooling across three networks, shared-variable and invalid-constant rejection, execution bounds, source-model equality and canonical re-export. Independent native and imported-model ST fixtures enumerate every signed INT Left value with changing Gate, checking Left=Left / Left<>Left, gated positive values, negative values and a pooled 0=0 output. Four fixtures pass 196,608 scans each: 786,432 additional checked host scans. The full corpus passes 54 fixtures / 73,334,784 checked host scans. All 108 original/resaved XML files pass TC6 XSD validation; the optional 23-fixture native LD model/declaration resave test passes. Full Rust suite: 1261 passed, 98 optional tests ignored. Physical runtime acceptance remains pending.


## 0.797.0 - Negated INT comparison outputs in LD

Native LD import accepts negated OUT on EQ/NE/LT/LE/GT/GE with INT operands. It normalizes to the inverse operator (EQ/NE, LT/GE, LE/GT), preserving contact power and normal, negated, set and reset coils. Re-export uses the ordinary output pin and inverse operator. Negated inputs, negated AND outputs and stateful/hidden pins remain rejected. Regression tests cover all six operators and four coil modes with direct and contact-gated wiring. Independent consumer execution of this new input form remains pending.


## 0.798.0 - Independent negated LD comparison execution

Beremiz 09bc6831d0d4 loaded/saved/reloaded and generated ST for all 57 fixtures; STruC++ 0.7.0 and MSVC compiled all 57 without modifying consumer-generated ST. All 57 host execution harnesses passed (77,463,552 checked scans). New coverage compares raw negated LT output, normalized GE export and imported ST against Gate AND NOT (Left < Right), using all 65,536 left INT values, seven right boundary values and three gate states (1,376,256 checks per form). This independently exercises noncommutative comparison polarity and inactive rung power. All 114 source/resaved XML files pass the TC6 schema; 25 native LD resave models retain their declarations and state. This is host fixture evidence, not physical runtime or scheduler validation.


## 0.799.0 - Negated comparison outputs and stateful coils

Independent consumer coverage now includes negated LT output feeding negated, set and reset coils, each in original native XML and imported ST. The oracle seeds each coil to both FALSE and TRUE states and checks active and inactive rung power across all 65,536 left INT values and seven right boundary values (1,376,256 checks per form). All 63 programs pass Beremiz load/save/reload, unmodified ST generation, STruC++ 0.7.0 compilation, MSVC compilation and host execution: 85,721,088 checked scans. All 126 source/resaved XML files pass schema validation; 28 native LD models retain their state and declarations after consumer resave. Ordinary suite: 1262 passed, 98 ignored; explicit LD resave test passed. Physical runtime/scheduler and restart acceptance remain separate.


## 0.800.0 - All negated INT comparison operators independently executed

All six operators EQ/NE/LT/LE/GT/GE now have independent execution coverage with a negated OUT feeding contact-gated normal coils. Each is checked as original native XML, normalized inverse-operator export and imported ST. The independent oracle uses NOT of the source comparison rather than the importer inverse table. Each form covers all 65,536 left INT values, seven right boundary values and three gate states (1,376,256 checks). Existing negated/set/reset coil coverage remains included. All 78 fixtures pass Beremiz load/save/reload and unchanged generated ST, STruC++ 0.7.0, MSVC and host execution: 106,364,928 checks. All 156 source/resaved XML files pass schema validation; 38 native LD resave models preserve state and declarations. Ordinary suite: 1262 passed, 98 ignored; explicit LD resave check passed. These checks do not establish physical runtime, scheduler or restart acceptance.


## 0.801.0 - Independent SR/RS instances and network-order acceptance

The native FBD fixture set now includes SR followed by RS and RS followed by SR in separate source networks. The second latch reads the first network output in the same call; each latch must retain independent state. Both source native XML and imported-model ST are compiled via the pinned, unmodified Beremiz consumer, STruC++ 0.7.0 and MSVC. Each cascade form passes all 65,536 eight-scan input sequences (524,288 checked scans), including simultaneous set/reset. Together with existing SR, RS and R_TRIG fixtures: seven programs and 4,194,304 host scans pass. All 14 source/resaved XML files pass TC6 schema validation. Ordinary suite: 1263 passed, 98 ignored. Source models also survive native re-export/reimport. The original SR/RS roadmap checkbox is now reconciled with work completed in 0.755-0.757 and this broader instance/order evidence. Shared instance calls, retained/nondefault startup and physical scheduling/restart acceptance remain unsupported or separately pending.


## 0.802.0 - Native LD fixed-preset timer export

Native LD export now represents TON, TOF and TP with fixed millisecond presets, separate default-state instances, IN/PT inputs and Q connected to the original coil. Generated PLCopenLdTimer_N names avoid existing identifiers; export adds matching instance declarations without modifying the original LD model. Calls are demand-evaluated at the owning coil so prior rung writes remain visible. The accepted LD preset range remains 1..3,600,000 ms. Normal, negated, set and reset coils retain their XML polarity/storage; tests cover distinct instances and preset endpoints. Native timer import and ET-bound LD export still fail explicitly with an ST alternative. Counters and disabled networks retain their existing rejection.

The pinned, unmodified Beremiz consumer loaded/resaved all nine timer fixtures and generated unchanged ST; STruC++ 0.7.0 and MSVC compiled/executed them. New coverage checks each native LD timer against its source-model ST export and the independent controlled-clock oracle, with PT=1500ms, repeated times, exact boundaries, inactive inputs and two clock offsets. All nine programs pass 18,874,368 host scans (12,582,912 across the six new LD/ST forms). All 18 source/resaved XML files pass TC6 schema validation. Execution acceptance in this increment uses normal coils and one timer per fixture; broader combined-timer/edge/comparison, multiple-instance and storage-coil execution remains a follow-up. This is not physical runtime/scheduler or restart/retention acceptance.


## 0.803.0 - Native LD elapsed-time export

TON/TOF/TP native LD export now connects ET to the optional declared TIME binding via an ordered outVariable before the Q coil. Export retains one timer instance and one call per rung. This supersedes the 0.802.0 ET-export restriction; native timer import remains blocked. Binding validation still uses the existing LD compiler, rejecting missing or non-TIME destinations before producing XML. Core LD timer models and declarations are unchanged.

The new --ld-timer-et option in all four optional consumer/compiler/native/execution checkers uses separate ld-timer-et-* evidence folders. Eighteen fixtures cover all three timer kinds at PT=1ms, 1500ms and 3,600,000ms, each as native LD and source-model ST export. The pinned, unmodified Beremiz consumer generates ST that passes STruC++ 0.7.0 and MSVC compilation. The execution checker also audits exactly one native timer call and ET assignment before the Q coil in generated ST, without rewriting it. All eighteen programs pass 37,748,736 controlled-clock host scans, checking Q and exact nanosecond ET, repeated timestamps, disabled input, timeout boundaries and two clock offsets. All 36 source/resaved XML files pass TC6 schema validation. Ordinary suite: 1265 passed, 98 ignored. Broader multiple-timer, combined edge/comparison/storage-coil, physical runtime and restart acceptance remain separate follow-ups.


## 0.804.0 - Reviewed native LD timer import

Native LD import accepts demand-evaluated TON/TOF/TP with IN/PT, Q and optional ET output, fixed whole-millisecond PT in 1..3,600,000ms, and separate declared local instances with default non-retained state. Input contact branches, optional INT comparison, coil polarity/storage and a single ET TIME destination map to the existing editable ladder model. ET reads and inputs must occur inside the owning rung evaluation interval. Shared instances/elements, custom timer definitions, retained or initialized instances, negated/hidden/stateful pins, dynamic/sub-millisecond presets, duplicate or incorrectly typed ET bindings and explicitly precomputed block calls are rejected. Existing project definitions and target timer support are checked before atomic import. Original instance declarations are retained, and later export reuses matching default generated declarations so repeated exchange does not accumulate new instances.

The existing nine native ET fixtures now also produce ST from the imported model. All 27 native/source-ST/imported-ST programs pass the pinned Beremiz, STruC++ 0.7.0 and MSVC chain and 56,623,104 controlled-clock Q/ET checks. All 54 source/resaved XML files pass schema validation, and a separate explicit regression compares all nine native models and declarations before/after consumer resave. Evidence hashes match the current inputs. Ordinary suite: 1267 passed, 99 ignored; explicit consumer-resave test passed. Negative tests cover instance aliases, startup/storage, pin/preset errors, interleaved order and runtime capability rejection. Broader multi-instance/edge/comparison/storage-coil execution, physical scheduling and restart/retention acceptance remain separate follow-ups. This supersedes the native timer-import restriction in 0.802/0.803.


## 0.805.0 - Preserve LD timer cascade order when ET is connected

The multi-instance acceptance test exposed a consumer scheduling defect in our earlier export form: explicit executionOrderId on ET outVariables caused Beremiz to process all ET sinks before LD coils. In TON-to-TOF code, the second timer was called before Stage received the first timer Q, so it could read the previous call value. The pre-fix XML, unchanged consumer ST and failed call-order audit are preserved under work/ld-timer-cascade-ordered-et-baseline in the validation workspace. No consumer ST/library changes were used to hide the failure.

Export now omits ET sink execution IDs and places each ET sink above its own coil and below the previous rung. ET and coils therefore share geometric evaluation order, preserving timer call, ET copy, Q coil, then next network. The generated ST audit requires one call per instance and upstream Q assignment before the downstream call. Import rejects explicit ET sink orders and requires vertically increasing coil positions with ET sinks inside their owning rung interval. Re-export older native timer XML from the source project to obtain the corrected form, or use reviewed ST exchange. This supersedes the ordered-ET representation in 0.803/0.804.

New fixtures cover TON-to-TON, TOF-to-TOF, TP-to-TP, TON-to-TOF and TOF-to-TON. Both timers have separate ET bindings and PT=1500ms/1000ms; the downstream timer uses current Stage AND Gate. Native XML, source-model ST and imported-model ST each execute all 65,536 eight-scan Enable/Gate sequences at two clock offsets, with repeated timestamps and timeout boundaries: 1,048,576 scans per form. The original single-timer Q/ET suite also reruns. Both suites pass: 49 programs, 76,546,048 host scans, 98 schema-valid source/resaved XML files with current evidence hashes. Explicit consumer-resave model/declaration checks pass for all five cascades and nine single-timer models. Ordinary suite: 1269 passed, 100 ignored.

Future Procerion Runtime requirement: LD evaluates each network in source order. Timer call, ET binding and coil writes are observable before later networks read those variables. ET output scheduling must not hoist a later timer call ahead of an earlier coil, and each timer instance is called exactly once per network evaluation. Physical task scheduling, restart/retention and broader edge/comparison/storage-coil combinations remain separate acceptance work.


## 0.806.0 - Combined LD edge, comparison and timer acceptance

Independent host checks cover five combined networks: TON with normal coil, TOF with negated coil, TP with set/reset coils, and TP with an initial-pulse falling contact and normal coil. Each combines parallel Gate AND rising-A / falling-B branches, a Left >= Right INT comparison, PT=1500ms and an ET binding. Every six-scan A/B/Gate sequence runs at two clock offsets, including repeated timestamps and timeout boundaries, with signed INT boundary/equality samples. Native XML, source-model ST and imported-model ST agree with an independent timer/edge/coil oracle. This checks that edge history updates even when incoming power or comparison is false, and that stored coils retain their value correctly.

The full stateful corpus passes: 37 programs, 67,108,864 host scans and 74 schema-valid source/resaved XML files. An explicit consumer-resave regression preserves all five combined models and declarations. Ordinary suite: 1270 passed, 101 ignored. No production semantics change was required for these cases. This is a selected combination matrix, not complete coverage of every timer, comparison and coil combination. Physical scheduling, restart and retention remain separate acceptance work.


## 0.807.0 - Complete the selected LD timer/coil combination matrix

The combined edge/comparison/timer acceptance corpus now covers every TON/TOF/TP timer with each normal, negated, set and reset coil (12 combinations), plus the existing TP initial-pulse falling-contact case. Each network retains parallel rising/falling branches, Gate, a signed INT >= comparison, PT=1500ms and an ET binding. Each case is checked as native LD XML, original-model ST and imported-model ST against the independent edge/timer/coil oracle. The six-scan exhaustive Boolean sequences, two clock offsets, repeated timestamps, timeout boundaries, INT boundary/equality samples and both initial stored-coil values remain unchanged. This completes this selected timer/coil matrix, not every comparison operator, edge startup profile, preset, scan schedule or runtime lifecycle combination.

All 61 stateful fixture programs pass the pinned Beremiz / STruC++ 0.7.0 / MSVC chain and 142,606,336 controlled host scans. All 122 source/resaved XML files pass schema validation with current evidence hashes. Explicit resave checks preserve all 13 combined models and declarations. Ordinary suite: 1270 passed, 101 ignored. Execution reports now enumerate the combined cases, timer/coil/profile mapping, three interchange forms, clock offsets, scan schedule, preset and checked outputs. No production semantics change was needed. Physical device scheduling, restart/retention and other startup/comparison profiles remain separate acceptance work.


## 0.808.0 - Native LD CTU/CTD export

Native LD export now maps CTU/CTD to distinct default local instances, CU/R or CD/LD, constant INT PV, Q to the original coil and optional CV to a declared INT binding. Presets remain bounded by the LD model to 1..32767. Empty control bindings become FALSE. Generated instance names avoid existing identifiers and reuse compatible default local declarations. Export retains source models unchanged, portable edge lowering and optional INT comparisons. Counter and timer in one network, CTUD and disabled networks retain explicit ST-export guidance. Native LD counter import remains unavailable and now reports an explicit ST-exchange alternative; FBD counter import is unchanged.

CV sinks use geometric network order, without an executionOrderId that could hoist a later call ahead of prior coils. Each counter is called once, publishes CV and then Q. Independent consumer generation initially exposed a missing CV connection coordinate; the failed XML/log is preserved in work/ld-counter-cv-coordinate-baseline in the validation workspace. Export now includes the coordinate, with no changes to consumer-generated ST.

Tests cover preset endpoints, optional CV/control bindings, coil modes, separate instances, compatible declaration reuse, collisions, invalid CV types and mixed timer/counter rejection. Executed acceptance uses PV=10 and normal coils: native LD, original-model ST and the existing FBD baseline for both CTU and CTD. For each form, every eight-scan clock/control sequence is run from counts 0..10 established through real reset/load and count calls. Wired CV and Q agree with the independent integer/edge oracle, including simultaneous control and count input, held clocks, thresholds and saturation: six programs, 34,603,008 verification scans, excluding setup calls. All 12 source/resaved XML files pass TC6 schema validation; evidence hashes match. Ordinary suite: 1271 passed, 101 ignored. Broader multi-instance, combined edge/comparison/storage-coil execution, native import, scheduler, physical I/O and restart/retention acceptance remain follow-ups.


## 0.809.0 - Reviewed native LD CTU/CTD import

Native LD import now reconstructs editable CTU/CTD networks with merged contact power, an optional standard INT comparison, fixed INT PV in 1..32767, simple BOOL reset/load or TRUE/FALSE, Q coil polarity/storage and optional single INT CV binding. Calls must be demand-evaluated without a block executionOrderId, with distinct default non-retained local instances. CV sinks must be unordered and spatially inside their own rung interval; coil geometry must follow network order. Presets, control inputs, instances and CV outputs cannot share mutable graph elements between networks. Dynamic/out-of-range PV, custom definitions, retained/initialized/external/shared instances, nonordinary pins, ambiguous CV wiring, explicit precomputed calls and mixed counter/timer networks are rejected. CTUD remains an ST-exchange case. Existing instance declarations are preserved and compatible names reused on subsequent native export. This supersedes the CTU/CTD import restriction in 0.808.

Source custom standard definitions and destination CTU/CTD conflicts are rejected. The selected target must advertise LD and the particular counter kind; review/apply fails atomically before adding objects when that capability is missing. Tests check successful application and unchanged object counts after rejected application for both counter kinds. Negative model tests include malformed pins, CV type, dynamic/invalid preset, reset/load type, instance aliasing/initialization/retention and sink order/geometry.

PV endpoints and repeated native exchange are model-tested. Independent executed acceptance uses PV=10 and normal coils, as in 0.808: both native LD programs, original-model ST, imported-model ST and existing FBD baselines pass the unchanged consumer/compiler chain. All eight forms match the integer/edge oracle for every eight-scan clock/control sequence from counts 0..10: 46,137,344 verification scans, excluding setup calls. All 16 source/resaved XML files pass XSD validation with current hashes. Explicit consumer-resave checks preserve both LD models and declarations. Ordinary suite: 1273 passed, 102 ignored. Combined edge/comparison/storage and multi-instance execution, physical scheduling, restart and retention remain separate acceptance work.


## 0.810.0 - Native LD counter followed by timer in one network

Native export/import now preserves the existing LD model order for CTU/CTD followed by TON/TOF/TP in a single network. Counter Q feeds timer IN; counter CV is published before the timer call, followed by ET and the original Q coil. Separate instance names, fixed PV/PT and default local state retain the same rules as the individual counter/timer mappings. Export places the timer after the counter horizontally and, when both bindings are present, places CV before ET before the coil vertically. Neither sink receives an executionOrderId. Import requires Q (not CV) into the timer and rejects CV/ET sink geometry that would change publication order. This supersedes the mixed-network restriction in 0.808/0.809 for this counter-then-timer topology. Reverse ordering, CTUD, dynamic presets and arbitrary stateful graphs remain unsupported.

All six CTU/CTD x TON/TOF/TP combinations are model round-tripped, with every optional CV/ET binding combination and stable re-export. Tests reject the wrong counter output pin and ambiguous CV/ET order. Atomic target checks require both counter and timer capabilities; missing either leaves project objects unchanged.

Independent execution checks each mixed case as native LD, original-model ST and imported-model ST, with PV=2, PT=1500ms, normal coils and both CV/ET bindings. Every eight-scan clock/reset-or-load sequence runs at two clock offsets using timestamps 0,0,1000,1499,1500,2000,2500,4000ms. A separate integer/edge and timer oracle checks Count, exact-nanosecond Elapsed and Lamp. Generated ST is audited for one call per instance and counter-call/CV/timer-call/ET/coil order. The 18 new forms pass 18,874,368 scans; together with the eight existing single-counter forms, all 26 programs pass 65,011,712 host verification scans. All 52 source/resaved XML files pass XSD validation with current hashes. Explicit consumer-resave checks preserve all eight native counter/mixed models and declarations. Ordinary suite: 1275 passed, 102 ignored. Other coil/edge/comparison combinations, broader multi-instance execution, physical scheduling and restart/retention remain separate acceptance work.

Future Procerion Runtime requirement: within this LD network, execute the counter, publish its CV binding, execute the timer using current counter Q, publish ET, then apply the coil. Do not hoist the timer call above CV publication or execute either stateful instance twice while resolving both outputs.


## 0.811.0 - Reject precomputed LD comparisons that read earlier CV writes

The ordered-comparison import guard previously considered earlier coil writes and power contacts, but missed mutable INT operands written through earlier counter CV sinks. An explicitly ordered comparison (or its AND wrapper) can be computed before the earlier LD counter/coil networks by the consumer. Importing it as ordinary source-order LD would then read the new CV instead of the value actually used by the source program. Import now checks comparison operands against earlier output-variable bindings as well as the existing coil/contact checks. This source form is rejected with re-export/ST guidance instead of silently changing execution order. Existing demand-evaluated exports are unchanged. If precomputation is intentional, preserve it through ST exchange; dropping order metadata is not a safe normalization.

The regression fails against the old importer because it accepts the ordered GE form. Its XML, original failure log, unchanged Beremiz-generated ST and a separately compiled host proof are preserved under work/ld-cv-comparison-hoisting-baseline in the validation workspace. With CTU count becoming 1 on the first call, Gate TRUE and calls at 0ms/1000ms, the ordered source reports ET=0 on the second call; source-order LD would report ET=1000ms. The proof compiles the consumer ST unchanged using the pinned STruC++ 0.7.0 and MSVC. Tests reject ordered GE and AND for both CTU/CTD source graphs.

Positive fixtures verify a counter network publishing Count and Stage followed by Gate AND Count >= 1 feeding TON and Elapsed/Lamp. Both counter kinds pass as native LD, source-model ST and imported-model ST for all six-scan three-BOOL input sequences at two clock offsets. The six new forms add 18,874,368 host scans; all 32 counter/mixed/comparison programs pass 83,886,080 scans. Generated ST is audited to place the CV assignment before comparison evaluation and the downstream timer call. All 64 source/resaved XML files pass XSD validation with current hashes, and explicit resave tests preserve all ten native models and declarations. Ordinary suite: 1276 passed, 102 ignored. Physical scheduling and restart/retention acceptance remain separate work.


## 0.812.0 - Native LD CTUD export with selected QU/QD

Native LD export now maps the existing up/down counter model to standard CTUD with CU rung power, independent CD/R/LD bindings, fixed INT PV, optional wired INT CV and the selected QU or QD BOOL output. Empty CD/R/LD bindings become FALSE. Both BOOL outputs remain declared on the block; only the selected output feeds the coil (or a following timer). Export adds a compatible default local CTUD instance declaration without changing the source model, avoids identifier collisions, and spaces the taller block so later networks do not overlap it. Preset endpoints, binding types, optional controls/CV, selected outputs and structural timer chaining are covered by model/export tests. Native CTUD import is still explicitly rejected; its mapping and atomic runtime-capability checks remain separate work. No new runtime capability is advertised by this increment.

Independent executed acceptance covers standalone normal-coil CTUD with PV=2 and wired CV, separately selecting QU and QD. Native LD and original-model ST each execute every four-scan combination of CU/CD/R/LD from counts 0,1,2 established through real reset/count calls: 786,432 verification scans per form, excluding setup calls, 3,145,728 across the four new forms. The integer/edge oracle verifies reset before load, independent edge sampling during reset/load, no count change on simultaneous rising CU/CD, held-clock behavior, CV and the selected BOOL output. The installed STruC++ 0.7.0 library saturates this counter between 0 and PV; this observation is scoped to that library and is not a universal IEC or target-runtime claim. Other implementations require separate acceptance.

All 36 counter/mixed/comparison fixture programs pass the unchanged Beremiz / STruC++ / MSVC chain and 87,031,808 total host verification scans. All 72 source/resaved XML files pass XSD validation with current hashes. Generated native CTUD ST is audited for a single call, CV publication and selected-output coil order. Existing explicit CTU/CTD/mixed/comparison resave checks still pass. Ordinary suite: 1277 passed, 102 ignored. Native CTUD import, independently executed mixed CTUD/timer and broader coil/edge/preset combinations, physical scheduling and restart/retention remain follow-ups.


## 0.813.0 - Reviewed native LD CTUD import and separate LD capabilities

Native LD import now reconstructs CTUD with CU rung power, simple BOOL CD/R/LD bindings, fixed INT PV in 1..32767, optional INT CV and selected QU/QD. The selected BOOL pin must be declared. Instances must be distinct default non-retained locals; standard pin visibility/polarity, graph ownership, CV sink order and input typing are checked as for CTU/CTD. Shared state, hidden/negated pins, ambiguous selected outputs, initialized/retained instances, dynamic presets and custom CTUD definitions are rejected. Re-export reuses compatible declarations rather than accumulating instances. This supersedes the CTUD import restriction in 0.812. Structural counter-then-timer mapping is retained; independently executed CTUD/timer and broader graph combinations remain follow-ups.

Runtime profiles gain optional [devices.editor].ld_blocks. Omitting the field preserves legacy LD timer/counter checks against fbd_blocks; an explicit list overrides that fallback, and [] denies all gated LD timers/counters even when FBD advertises them. Offline and OpenPLC editor profiles explicitly list ton/tof/tp/ctu/ctd/ctud. CTUD is not added to fbd_blocks: native FBD CTUD remains separate work. These are editor/import/build-source capability declarations, not physical execution acceptance. Language/object permissions and runtime operation checks remain in force. The package details view shows the LD list.

A shared LD target check now guards both import application and active-program/task-bound source generation. Missing counter/timer support fails before project insertion or external compilation. Tests cover legacy omission, explicit empty lists, CTUD-only LD support without FBD CTUD, missing CTUD, source/destination custom-definition conflicts, unchanged project object counts after failed import, and both active/task build routes. See docs/PAKKER-OG-APP-STORE.md for the manifest contract.

The CTUD QU/QD acceptance corpus adds imported-model ST to the existing native/original-ST forms. All six CTUD forms match the independent oracle for every four-scan CU/CD/R/LD sequence from counts 0,1,2 at PV=2. With existing counter/mixed/comparison fixtures, all 38 programs pass 88,604,672 host scans. All 76 source/resaved XML files pass XSD validation; hashes still match after the final ordinary suite. Explicit consumer-resave checks preserve all twelve native models and declarations, including QU and QD. Ordinary studio suite: 1280 passed, 102 ignored. Catalog suite: 20 passed. Physical task scheduling, other runtime-library behavior, restart and retention remain separate acceptance work.

### CTUD og timere: utvidet modellkontroll

Regresjonstesten dekker QU/QD koblet til TON, TOF og TP, med alle fire kombinasjoner av tilkoblet CV og ET (24 varianter). Eksport og import skal bevare hele LD-modellen og stabilt XML-innhold; CV aksepteres ikke som timerens BOOL-inngang. Atomisk import kontrollerer både CTUD- og timerstøtte i valgt runtime. Dette er modell- og valideringskontroll, ikke ny uavhengig kjoretest av de kombinerte blokkene eller fysisk runtime-akseptanse.

### 0.814.0: CTUD til timere, uavhengig vertskjoring

QU og QD er kontrollert mot TON, TOF og TP i seks koblinger, hver som native LD, ST fra originalmodell og ST fra importert modell. Uendret Beremiz 09bc6831d0d42fafc4c10c04c3678d57f12cb95b genererer ST; installert STruC++ 0.7.0 og MSVC bygger koden. Alle 18 programmer bestod 18 874 368 verifikasjonssykluser mot separat teller-/timerreferanse. PV=2, PT=1500ms; alle 65 536 fire-syklussekvenser av CU/CD/R/LD, to tidsskjemaer og klokkeoffset 0/86400000ms. Count, Lamp og Elapsed kontrolleres, sistnevnte i eksakte nanosekunder. Kallrekkefolge CTUD, CV, timer, ET og coil kontrolleres; hver instans kalles en gang.

36 kilde-/resavefiler bestod PLCopen XSD. Seks native modeller og deklarasjoner er uendret etter Beremiz-resave, med verifiserte filhashverdier. Den separate --ctud-timers-modusen lagrer bevis uten a erstatte tidligere tellertester. Ordinart: 1281 bestatt, 103 ignorert; relevant ignorert resavetest kjort separat og bestatt. Dette utvider forrige modellkontroll med kjorebevis. Referansen gjelder installert standardbibliotek; fysisk PLC, scheduler, retensjon og restart er fortsatt ikke akseptert av disse vertstestene.

### 0.815.0: CTUD/timer med etablerte starttilstander

Den uavhengige kjoretesten fra 0.814.0 er utvidet fra CV=0 til CV=0, 1 og 2. Hver sekvens etablerer tilstanden med faktisk R og CU-pulser ved samme klokketid; timerreferansen og programmet kalles gjennom hele oppsettet. Timerens tilstand beholdes, og Count, Lamp og ET kontrolleres ogsa etter oppsettet. Deretter kontrolleres alle fire-syklussekvenser av CU/CD/R/LD ved begge tidsskjemaer og klokkeoffset. Oppsettssykluser telles ikke med.

Alle 18 former bestod 3 145 728 verifikasjonssykluser hver, totalt 56 623 104. Hele kjeden Beremiz, STruC++, MSVC og vertskjoring kjores pa nytt mot 0.815.0-filene, med filhashkontroll. 36 XML-filer bestod XSD og kilde-/resavehashkontroll igjen. Ordinare tester: 1281 bestatt, 103 ignorert. Ingen ny produksjonsfeil funnet; endringen utvider bevisdekningen. Dette er fortsatt vertstester, ikke fysisk runtime-, restart- eller retensjonsakseptanse.

### 0.816.0: to CTUD/timer-nettverk i kjede

Seks utvalgte kjeder er verifisert: TON til TOF, TOF til TP og TP til TON, hver med CTUD-utgangene QU/QD og QD/QU. Begge tellere har PV=1, timere har PT=1500ms og 500ms. Forste coil Stage driver CU i andre nettverk; CD/R/LD er felles eksterne signaler. Instansene er separate, og delt teller-/timerinstans avvises ved import.

Hver kjede eksporteres som native LD, ST fra originalmodell og ST fra importert modell. Uendret Beremiz 09bc6831d0d42fafc4c10c04c3678d57f12cb95b genererer ST, STruC++ 0.7.0 og MSVC bygger alle 18 programmer. Separat referanse kontrollerer begge CV, begge ET i nanosekunder, Stage og Lamp. Alle 65 536 fire-syklussekvenser av CU/CD/R/LD folges av to sykluser med eksterne signaler av, med to tidsskjemaer og to klokkeoffset. 1 572 864 verifikasjonssykluser per form; totalt 28 311 552 bestatt. Statisk kontroll krever ett kall per instans og at forste nettverks coil publiseres for andre tellerkall.

36 XML-filer bestod XSD og kilde-/resavehashkontroll; seks native modeller og deklarasjoner er uendret etter lagring i Beremiz. 1282 ordinare tester bestatt, 104 ignorert; relevant resavetest kjort separat og bestatt. Ingen produksjonsfeil funnet. Dette er utvalgte kjeder, ikke alle timerpar, vilkaarlige grafer eller fysisk scheduler-/restart-/retensjonsakseptanse.

### 0.817.0: CTUD i FBD-modell, editor og ST

CTUD er en egen FBD-blokk med CU/CD/R/LD som paakrevde BOOL-innganger, valgfri INT PV pa pinne 4 og QU/QD/CV som separate utganger (BOOL/BOOL/INT). Uten PV-kobling brukes lagret preset 0..32767; tilkoblet PV er INT. ST-koden deklarerer en egen CTUD-instans per blokk, kaller den en gang og publiserer alle tre utganger. Lagring i prosjektmodellen, pinnetyper, feil koblinger, manglende LD-inngang og fast/dynamisk PV er regresjonstestet. Blokkbytte CTU/CTD til CTUD tilbys ikke som automatisk pinneomtolking.

Editoren har CTUD i tellerpaletten og PV-egenskaper, tre separate utgangspunkter og onlineverdier pa de ekstra utgangene. En eksisterende geometri-feil for innebygde blokker med flere utganger er rettet: CV/ET kunne dele klikkpunkt med Q. Hver utgang har na separat posisjon, og CTUD PV/QD/CV-kobling er GUI-testet med angre og skrivebeskyttelse.

FBD-blokker valideres mot valgt runtime for direkte programbygg og task-bygg. CTUD er tilgjengelig offline; en runtime maa eksplisitt oppgi ctud i fbd_blocks. LD-stotte aktiverer ikke FBD CTUD. OpenPLC-profilenes fbd_blocks er ikke utvidet i dette trinnet. Native grafisk FBD XML med CTUD er fortsatt eksplisitt avvist; ST XML kan brukes. Native mapping og runtime-kvalifisering gjenstar.

To FBD-genererte ST XML-programmer (fast/dynamisk PV) er behandlet uendret av Beremiz, STruC++ 0.7.0 og MSVC. 786432 statiske og 4718592 dynamiske verifikasjonssykluser bestod, totalt 5505024. Start-CV=0/1/2 etableres med reset og CU-pulser. Dynamiske PV=-32768,-1,0,1,2,32767 veksles hver syklus i seks faseforskyvninger; alle 65536 fire-syklussekvenser av CU/CD/R/LD kontrolleres. QU, QD og CV sammenlignes samtidig mot separat referanse for installert bibliotek. Fire XML-filer bestod XSD og kilde-/resavehashkontroll. 1285 ordinare tester bestatt, 104 ignorert. Dette er ikke native FBD XML- eller fysisk runtime-akseptanse.

### 0.818.0: native FBD CTUD XML

Native FBD XML eksporterer og importerer CTUD med CU/CD/R/LD/PV og QU/QD/CV. Hver kobling fra CTUD navngir eksplisitt QU, QD eller CV; pinnene beholdes separat som BOOL/BOOL/INT. Fast PV lagres som en typet INT-kilde, dynamisk PV som en vanlig INT-kobling. Preset-pinnen og alle utganger har egen geometri. Kallene beholder eksplisitt eksekveringsrekkefolge og separate, lokale instanser med standard ikke-retinert starttilstand.

Avgrensning: import krever alle fem navngitte innganger og deklarerte QU/QD/CV-utganger, selv om enkelte utganger er ukoblet. Delte instanser, ukjent/manglende utgangsidentitet, dupliserte pinner, skjulte/edge-utganger, negert blokkutgang, initialisert/retinert instans og kolliderende egendefinert CTUD avvises. Bruk eksplisitt NOT for BOOL-negasjon. Test med to nettverk bekrefter separate instanser og avviser deling. Import validerer maal-runtime for FBD CTUD for prosjektet endres. LD CTUD-stotte alene gir ikke FBD CTUD-stotte. OpenPLC-profilenes FBD-lister er fortsatt uendret.

Fast og dynamisk PV er kontrollert som originalmodellens ST, native FBD og importmodellens ST: seks programmer lest, lagret og generert uendret av Beremiz 09bc6831d0d42fafc4c10c04c3678d57f12cb95b, deretter bygget med STruC++ 0.7.0 og MSVC. 786432 faste og 4718592 dynamiske sykluser per form; totalt 16515072 verifikasjonssykluser bestatt. Samme separate referanse og PV-/starttilstander som 0.817.0; QU/QD/CV sammenlignes samtidig. Native programkode kaller hver CTUD-instans en gang.

Tolv XML-kilde-/resavefiler bestod XSD og hashkontroll. Begge native grafer og deklarasjoner er uendret etter Beremiz-resave. Ordinare tester: 1288 bestatt, 105 ignorert; relevant resavetest kjort separat og bestatt. Dette erstatter 0.817.0-begrensningen om bare ST XML for FBD CTUD, men gir ingen fysisk runtime-/scheduler-/restart-/retensjonsakseptanse.

### 0.819.0: FBD CTUD med timer og numerisk forbruker

Seks kombinasjoner kontrolleres: CTUD QU eller QD til TON, TOF eller TP, samtidig med CV til INT_TO_REAL og REAL ADD(+1). PV=2 og PT=1500ms. Alle tre tellerutganger er bundet; timerens Q og ET samt beregnet Adjusted er ogsa bundet. Native heltallsaritmetikk er fortsatt eksplisitt sperret; testen bruker en synlig INT-til-REAL-konvertering og utvider ikke den eksisterende aritmetikkmappingen.

Original ST, native FBD XML og ST fra importert modell gir 18 programmer. Alle er behandlet uendret av Beremiz 09bc6831d0d42fafc4c10c04c3678d57f12cb95b, STruC++ 0.7.0 og MSVC. Separat referanse kontrollerer QU, QD, CV, REAL(CV)+1, timer Q og ET i eksakte nanosekunder. REAL-resultatet sammenlignes eksakt for disse sma heltallsverdiene; dette er ikke generell flyttallskvalifisering.

Alle 65536 fire-syklussekvenser av CU/CD/R/LD folges av to sykluser med alle eksterne signaler av, ved tidsskjema [0,0,1000,1500,2500,4000] og [0,1000,1500,3000,4000,5500] ms og klokkeoffset 0/86400000ms. 1572864 sykluser per form, totalt 28311552 bestatt. Statisk kontroll krever ett CTUD-kall og ett timerkall, med tellerkallet for timer og ADD samt korrekt QU/QD til IN. Feil CV/QD-pinnetyper avvises ved eksport.

36 kilde-/resavefiler bestod XSD og hashkontroll. Seks native grafer og deklarasjoner er uendret etter Beremiz-resave. 1289 ordinare tester bestatt, 106 ignorert; relevant resavetest kjort separat og bestatt. Ingen produksjonsfeil funnet i dette trinnet. Dette utvider bevisdekningen for sammensatte grafer, ikke fysisk runtime-, scheduler-, restart- eller retensjonsakseptanse.

### 0.820.0: ingen stille omtolking av eksterne nulltidstimere

Gjennomgang av dynamisk PT avdekket at native TON/TOF/TP med konstant PT=0 ble importert som Procerions faste nulltidsmodell. Det var ikke semantisk sikkert: installert STruC++ 0.7.0 gir TON Q=FALSE ved forste aktive kall (Procerions faste nulltid gir TRUE), TP Q=TRUE ved forste aktive kall (Procerion FALSE), og TOF Q=TRUE ved forste fallende overgang (Procerion FALSE). Begge ET er 0 i disse konkrete avvikene. Observasjonene gjelder installert bibliotek og de beskrevne kallene; de er ikke en universell IEC-regel.

Raa native nulltidstimere avvises na med konkret feil om manglende kilde-/runtime-kontrakt. Bruk ST XML for a beholde den opprinnelige koden, eller eksporter eksplisitt nulltidslogikk fra kildeeditoren. Feilen gjelder TON/TOF/TP og TIME-literalaliaser med verdi null. Positive PT-verdier og teller PV=0 endres ikke. Ingen import-preview/prosjektendring opprettes for den avviste filen. Procerions egne nulltids-FBD-eksporter bruker allerede eksplisitt SEL/logikk og TIME-null; disse kan fortsatt importeres.

Bevis: work/raw-zero-import-baseline inneholder tre uendrede raa XML-filer, kopi av valideringsverktoy, Beremiz-resave og ST, C++/native objekter, kjoretest og rapport samt feilet regresjonstest for rettelsen. Alle tre raa programmer ble uendret lest/generert med Beremiz, kompilert med STruC++ og MSVC, og viste de dokumenterte Q-avvikene mot Procerions faste nulltidskontrakt. Disse forventede baseline-avvikene er bevart, ikke omskrevet til bestatte tester.

Rettelsen bestod 1291 ordinare tester (106 ignorert). De tre eksplisitte nulltids-FBD-eksportene bestod 6291456 uavhengige vertssykluser. Seks portable og seks baseline XML-kilde-/resavefiler bestod XSD og hashkontroll. Dynamisk PT er fortsatt ikke aktivert. For dette ma vi definere kilde-/maalprofil for PT<=0, PT-endring under og etter aktiv timing, ET ved endret PT og instansens videre tilstand. Portabel logikk eller eksplisitt profilvalg kreves; ukjent oppforsel skal ikke gjettes. Fysisk runtime-, restart- og retensjonsakseptanse gjenstar.

### 0.821.0: eksplisitt runtime-definert dynamisk FBD PT i editor/ST

TON/TOF/TP har na en valgfri TIME PT-inngang pa pinne 1. Uten kobling brukes lagret delay_ms som for, inkludert Procerions eksplisitte faste nulltidskontrakt. Ved PT-kobling kalles runtime-instansen en gang per programkall med den tilkoblede TIME-verdien uendret. Det er ingen klamping, enhetskonvertering, fast-nulltidsoverstyring eller gjentatte reset-kall. ET leses etter samme instanskall. Koblingen er et eksplisitt valg av runtime-definert oppforsel, ikke en paastand om portable dynamiske timersemantikker.

Modekontrakt: nul/negativ PT, endring under timing og endring etter timeout styres av runtime-biblioteket. For installert STruC++ 0.7.0 starter TON/TP ved forste relevante kall og TOF ved fallende IN; timeout vurderes i senere kall. Endring av PT i aktiv timing bruker samme starttid. Nar instansen har fullfort, kan Q og ET beholde fullfort status og fanget PT til IN gir riktig reset/frigivelse. PT kan da vokse uten at instansen starter om. Negativ PT kan gi negativ ET nar biblioteket rapporterer dette. Dette er observerte og verifiserte biblioteksemantikker, ikke universelle IEC-regler eller den fremtidige portable Procerion-kontrakten. Fast PT=0 endres ikke.

Runtime maa eksplisitt oppgi fbd_dynamic_timer_pt=["ton","tof","tp"] for de aktuelle timerne, i tillegg til vanlig fbd_blocks-stotte. Feltet er tomt nar det mangler; ST-/LD-/fast timerstotte aktiverer ikke dynamisk PT. Offline-editoren tilbyr modusen. OpenPLC-profilene er uendret og aktiverer den ikke. PT-kobling og timerbytte sperres i GUI ved manglende stotte, og direkte programbygg/task-bygg validerer igjen. Skrivebeskyttelse, TIME-type, angre og bevart fast fallback er testet. Katalogdetaljer viser den nye kapabiliteten.

ST XML er implementert. Native FBD XML avvises med konkret beskjed om ST XML til en eksplisitt kilde-/runtime-mapping foreligger. Den nye modusen omgaar ikke avvisningen av eksterne ra nulltidstimere fra 0.820.0. Import av en dynamisk graf uten et kildeprofilvalg er fortsatt ikke aktivert.

Tre genererte ST XML-programmer er behandlet uendret av Beremiz, STruC++ 0.7.0 og MSVC. Separat tilstandsreferanse kontrollerer Q og ET i eksakte signerte nanosekunder for PT=-1500,-1,0,1,1500,3000ms. Alle 1296 fire-kalls PT-sekvenser og 16 IN-sekvenser folges av TRUE med PT=3000ms og FALSE med PT=1ms. To tidsskjemaer og to klokkeoffset gir 497664 sykluser per timer, totalt 1492992 bestatt. Dette dekker valgte grense-/tilstandstilfeller, ikke hele TIME-omraadet eller klokkeoverlop. Seks kilde-/resave XML-filer bestod XSD og hashkontroll. 1294 ordinare tester og 21 katalogtester bestatt (106 ordinare ignorert). Fysisk runtime, restart/retensjon og plugin-/artefaktlaast semantikkmigrering gjenstar.

### 0.822.0: native dynamisk PT med eksplisitt timerprofil

Native FBD eksport/import stotter na TIME-koblet PT for TON/TOF/TP. PT kan komme fra TIME-variabel, representerbar TIME-konstant eller en annen blokks TIME-utgang, f.eks. ET. Vanlige positive, uannoterte og udelte presetkonstanter beholdes som fast preset. Delte/annoterte TIME-kilder bevares som grafelementer med PT-kobling nar profil er valgt. Eksplisitt PT-kobling fjernes ikke av nulltidsekspansjonen, og navn, typer, instans- og eksekveringskrav valideres som for.

Import av dynamisk PT eller ra standardtimer med PT=0 krever eksplisitt valg i importforhaandsvisningen. Forste navngitte profil er Verified STruC++ 0.7.0 runtime-defined PT, som betegner den oppforselen vertstestene er kjort mot. Velg bare etter verifisering av kilde og maal. Dette er en manuell semantikkbekreftelse, ikke automatisk kontroll av bibliotekhash eller fysisk runtime. PT, Q og ET bevares gjennom standard timerkall uten nulltidsnormalisering. Profiler registreres i nettverksnotater; notater/XML-metadata godkjenner aldri en profil automatisk. Reimport krever nytt eksplisitt valg.

Raa PT=0-timere som ble sperret i 0.820.0 forblir sperret som standard, men kan na importeres med verifisert timerprofil. De representeres med koblet TIME-null og standard timerkall, ikke Procerions faste-nulltidsoverstyring. Procerions egne faste nulltidsmodeller og portable SEL/logikk-eksporter er uendret. Timerprofil og F_TRIG-oppstartsprofil er uavhengige valg; en fil som trenger begge forblir blokkert til begge er valgt. Tilbakekalling av et valg tommer forhaandsvisningens objekter og sperrer import igjen.

Maal-runtime maa fortsatt eksplisitt oppgi fbd_dynamic_timer_pt for timeren. Profilvalget aktiverer ingen runtime-kapabilitet og oppgraderer ingen OpenPLC-profil. Manglende maalsupport, endret prosjekt/maal eller andre valideringsfeil stopper hele importen uten prosjektendring. XML inneholder ikke en ubrukt frakoblet fast preset for dynamiske timere; importert modell bruker eksisterende standard-fallback 1000ms. Denne vises i egenskaper og tas i bruk bare ved eksplisitt frakobling av PT.

Bevis: TON/TOF/TP med variabel PT er testet som original ST, native FBD og importert ST, 497664 sykluser per form. Tre raa PT=0-timere er i tillegg kjort som native FBD og profilimportert ST, 384 sykluser per form. Alle 15 programmer bestod totalt 4481280 sykluser mot separat, profilspesifikk tilstandsreferanse. Samme PT-grenseverdier, tidsplaner og klokkeoffset som 0.821.0. Nulltidstilfellene matcher na bibliotekets raa oppforsel, ikke den bevisst forskjellige faste Procerion-kontrakten. Uendret Beremiz, STruC++ 0.7.0 og MSVC; 30 XML-kilde-/resavefiler bestod XSD og hashkontroll. Seks native grafer og deklarasjoner er uendret etter resave med eksplisitt profil. 1298 ordinare tester bestatt, 107 ignorert; relevant resavetest kjort separat og bestatt. ET-til-PT og samtidige timer-/F_TRIG-profilvalg har egne modell-/importtester. Fysisk runtime, scheduler, restart/retensjon og automatisk profil-/artefaktlaasing gjenstar.
