"""Optional headless Beremiz model interoperability check; no implicit downloads.

Run the Rust PLCopen tests first, then pass a separate Beremiz checkout.
Only the translation callback is supplied; consumer source is not patched.
Optionally generates ST using the real controller; no GUI or PLC execution.
"""
import argparse
import builtins
from collections import Counter
import hashlib
import json
import re
from pathlib import Path
import subprocess
import sys

COMMIT = "09bc6831d0d42fafc4c10c04c3678d57f12cb95b"


def audit_generated_st(project, text):
    """Limited declaration audit, not a proof of program equivalence.

    Compare XML enum names/numeric values with this pinned consumer's emitted
    declarations, and flag its invalid nested-array base token. Never rewrite ST.
    """
    diagnostics = []
    ns = {"p": "http://www.plcopen.org/xml/tc6_0201"}
    for datatype in project.xpath("./p:types/p:dataTypes/p:dataType", namespaces=ns):
        values = datatype.xpath("./p:baseType/p:enum/p:values/p:value", namespaces=ns)
        if not values:
            continue
        name = datatype.get("name")
        expected = []
        next_value = 0
        for value in values:
            explicit = value.get("value")
            if explicit is not None:
                next_value = int(explicit)
            expected.append((value.get("name").casefold(), next_value))
            next_value += 1
        matches = re.findall(r"^\s*" + re.escape(name) + r"\s*:\s*\(([^()]*)\)",
                             text, flags=re.MULTILINE | re.IGNORECASE)
        actual = []
        next_value = 0
        if len(matches) == 1:
            for member in matches[0].split(","):
                match = re.fullmatch(r"\s*([A-Za-z_][A-Za-z_0-9]*)\s*(?::=\s*([+-]?[0-9]+))?\s*", member)
                if not match:
                    actual = None
                    break
                if match[2] is not None:
                    next_value = int(match[2])
                actual.append((match[1].casefold(), next_value))
                next_value += 1
        else:
            actual = None
        if actual != expected:
            diagnostics.append({"kind": "enum-values", "datatype": name,
                                "expected": expected, "generated": actual})
    if re.search(r"^\s*[A-Za-z_][A-Za-z_0-9]*\s*:\s*ARRAY\b[^\r\n;:=]*\bOF\s+array\b(?!\s*\[)",
                 text, flags=re.IGNORECASE | re.MULTILINE):
        diagnostics.append({"kind": "nested-array-base", "message": "Consumer emitted OF array instead of the inner element type/dimensions"})
    return diagnostics


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def snapshot(project):
    result = []
    for pou in project.getpous():
        body = pou.getbodyType()
        nodes = []
        if body in ("FBD", "LD"):
            nodes = [(n.getLocalTag(), n.getlocalId()) for n in pou.getinstances()]
        result.append((pou.getname(), pou.getpouType(), body, nodes))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("beremiz", type=Path, help="Separate pinned Beremiz checkout")
    parser.add_argument("--codegen", action="store_true", help="Also generate ST; requires genuine wxPython")
    parser.add_argument("--require-declaration-fidelity", action="store_true",
                        help="Fail on detected enum-value/nested-array generation defects; requires --codegen")
    parser.add_argument("--python-deps", type=Path, help="Optional isolated Python dependency directory")
    parser.add_argument("--stateful", action="store_true", help="Use separate SR/RS fixture evidence directories")
    parser.add_argument("--timers", action="store_true", help="Use separate TON/TOF/TP fixture evidence directories")
    parser.add_argument("--dynamic-pt", action="store_true", help="Use explicit runtime-defined dynamic TIME PT evidence")
    parser.add_argument("--fbd-ctud-chain", action="store_true", help="Use FBD CTUD/timer/numeric consumer evidence")
    parser.add_argument("--fbd-ctud", action="store_true", help="Use FBD CTUD core ST evidence")
    parser.add_argument("--ctud-cascade", action="store_true", help="Use two-network CTUD/timer cascade evidence")
    parser.add_argument("--ctud-timers", action="store_true", help="Use CTUD to timer evidence")
    parser.add_argument("--counters", action="store_true", help="Use separate CTU/CTD fixture evidence directories")
    parser.add_argument("--counter-cv", action="store_true", help="Use connected CTU/CTD CV fixtures")
    parser.add_argument("--timer-et", action="store_true", help="Use connected TON/TOF/TP ET fixtures")
    parser.add_argument("--timer-zero", action="store_true", help="Verify explicit zero-time ST export")
    parser.add_argument("--time-selectors", action="store_true", help="Use TIME SEL/MUX fixtures")
    parser.add_argument("--time-selector-st", action="store_true", help="Use TIME SEL/MUX ST-export fixtures")
    parser.add_argument("--scalar-mux", action="store_true", help="Use BOOL/INT/DINT/REAL MUX fixtures")
    parser.add_argument("--timer-zero-native", action="store_true", help="Use portable native zero-time timer graphs")
    parser.add_argument("--dynamic-counters", action="store_true", help="Use counters with wired INT PV")
    parser.add_argument("--time-comparisons", action="store_true", help="Verify typed TIME comparisons")
    parser.add_argument("--falling-edge", action="store_true", help="Verify portable falling-edge exports")
    parser.add_argument("--ld-timer-et", action="store_true", help="Use native LD timer ET fixtures")
    args = parser.parse_args()
    if args.ld_timer_et:
        args.timer_et = True
    if sum([args.dynamic_pt, args.fbd_ctud_chain, args.fbd_ctud, args.ctud_cascade, args.ctud_timers, args.falling_edge, args.time_comparisons, args.stateful, args.timers, args.counters, args.counter_cv, args.timer_et, args.timer_zero, args.time_selectors, args.time_selector_st, args.scalar_mux, args.timer_zero_native, args.dynamic_counters]) > 1:
        parser.error("Select one fixture set")
    prefix = "fbd-dynamic-pt" if args.dynamic_pt else "fbd-ctud-chain" if args.fbd_ctud_chain else "fbd-ctud-core" if args.fbd_ctud else "ld-ctud-cascade" if args.ctud_cascade else "ld-ctud-timer" if args.ctud_timers else "ld-timer-et" if args.ld_timer_et else "fbd-falling" if args.falling_edge else "fbd-time-comparison" if args.time_comparisons else "fbd-dynamic-counter" if args.dynamic_counters else "fbd-timer-zero-native" if args.timer_zero_native else "fbd-scalar-mux" if args.scalar_mux else "fbd-time-selector-st" if args.time_selector_st else "fbd-time-selector" if args.time_selectors else "fbd-timer-zero" if args.timer_zero else "fbd-timer-et" if args.timer_et else "fbd-counter-cv" if args.counter_cv else "plcopen-counter" if args.counters else "plcopen-timer" if args.timers else "plcopen-stateful" if args.stateful else "plcopen"
    if args.require_declaration_fidelity and not args.codegen:
        parser.error("--require-declaration-fidelity requires --codegen")
    checkout = args.beremiz.resolve()
    commit = subprocess.check_output(
        ["git", "-C", str(checkout), "rev-parse", "HEAD"], text=True
    ).strip()
    if commit != COMMIT:
        parser.error(f"Expected Beremiz {COMMIT}; found {commit}")
    changes = subprocess.check_output(
        ["git", "-C", str(checkout), "status", "--porcelain", "--untracked-files=no"],
        text=True,
    )
    if changes:
        parser.error("Beremiz tracked files must be unmodified")
    root = Path(__file__).resolve().parents[1] / "target"
    fixtures = sorted((root / f"{prefix}-tests").glob("*.xml"))
    if not fixtures:
        parser.error("Run the Rust PLCopen fixture tests first")
    output = root / f"{prefix}-beremiz"
    output.mkdir(exist_ok=True)
    # An application translation hook without patching consumer implementation.
    builtins._ = lambda value: value
    sys.path.insert(0, str(checkout))
    if args.python_deps:
        sys.path.insert(0, str(args.python_deps.resolve()))
    from plcopen import LoadProject, SaveProject
    if args.codegen:
        from PLCControler import PLCControler

    records = []
    bodies = Counter()
    generated = Counter()
    rejected = []
    for source in fixtures:
        project, error = LoadProject(str(source))
        if error is not None or project is None:
            raise RuntimeError(f"{source.name}: Beremiz load failed: {error}")
        before = snapshot(project)
        destination = output / source.name
        SaveProject(project, str(destination))
        reloaded, error = LoadProject(str(destination))
        if error is not None or reloaded is None:
            raise RuntimeError(f"{source.name}: Beremiz reload failed: {error}")
        if snapshot(reloaded) != before:
            raise RuntimeError(f"{source.name}: Beremiz model identity changed")
        bodies.update(item[2] for item in before)
        records.append({"name": source.name, "input_sha256": sha256(source),
                        "output_sha256": sha256(destination)})
        if args.codegen:
            controller = PLCControler()
            error = controller.OpenXMLFile(str(destination))
            if error:
                raise RuntimeError(f"{source.name}: controller load failed: {error}")
            text, errors, warnings = controller.GenerateProgram(noconfig=True)
            # This one source-interchange fixture intentionally contains only a
            # blank Main placeholder plus DUT/GVL definitions. Do not alter it or
            # the consumer to pretend it is an executable program.
            if source.name == "structured-roundtrip.xml":
                pous = controller.Project.getpous()
                if (len(pous) != 1 or pous[0].getname() != "Main"
                        or pous[0].getbodyType() != "ST"
                        or pous[0].getinterface().getcontent()
                        or pous[0].gettext().strip()
                        or list(map(str, errors)) != ['No variable defined in "Main" POU']):
                    raise RuntimeError("Unexpected structured placeholder/codegen result")
                rejected.append({"name": source.name, "errors": list(map(str, errors))})
            else:
                if errors or not text.strip():
                    raise RuntimeError(f"{source.name}: code generation failed: {errors}")
                st_file = output / (source.stem + ".st")
                st_file.write_text(text, encoding="utf-8")
                records[-1]["st_sha256"] = sha256(st_file)
                records[-1]["warnings"] = list(map(str, warnings))
                records[-1]["declaration_diagnostics"] = audit_generated_st(project, text)
                generated.update(item[2] for item in before)
    report = {"consumer": "Beremiz", "commit": commit,
              "scope": "Headless model load/save/reload; no code generation or runtime test",
              "bodies": dict(bodies), "files": records}
    if args.codegen:
        report["scope"] = "Headless model load/save/reload and ST generation; no runtime test"
        report["codegen"] = {"scope": "ST generation with noconfig=True; no compilation or execution",
                             "bodies": dict(generated), "expected_rejections": rejected}
    (output / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(f"Beremiz {commit[:12]}: {len(records)} files loaded/saved/reloaded; bodies {dict(bodies)}")
    if not args.dynamic_pt and not args.fbd_ctud_chain and not args.fbd_ctud and not args.ctud_cascade and not args.ctud_timers and not args.falling_edge and not args.time_comparisons and not args.stateful and not args.timers and not args.counters and not args.counter_cv and not args.timer_et and not args.timer_zero and not args.time_selectors and not args.time_selector_st and not args.scalar_mux and not args.timer_zero_native and not args.dynamic_counters:
        print("Now run the ignored Rust beremiz_round_trip_preserves_imported_objects test.")
    if args.codegen:
        print(f"ST generated: {dict(generated)}; expected placeholder rejections: {len(rejected)}")
        affected = [record for record in records if record.get("declaration_diagnostics")]
        print(f"Limited declaration audit: {len(affected)} files with detected defects (not a full equivalence check)")
        for record in affected:
            print(f"{record['name']}: {json.dumps(record['declaration_diagnostics'])}")
        if affected and args.require_declaration_fidelity:
            raise SystemExit(1)


if __name__ == "__main__":
    main()
