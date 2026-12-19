"""Optional offline MSVC object compilation of accepted PLCopen consumer fixtures.

Requires current Beremiz and ST-compiler reports and explicit local tool paths.
No implicit installs, source rewriting, linking, PLC execution or device traffic.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cl', required=True, type=Path)
    parser.add_argument('--vcvars', required=True, type=Path)
    parser.add_argument('--runtime-include', required=True, type=Path)
    parser.add_argument("--stateful", action="store_true", help="Use separate SR/RS fixture evidence directories")
    parser.add_argument("--timers", action="store_true", help="Use separate TON/TOF/TP fixture evidence directories")
    parser.add_argument("--dynamic-pt", action="store_true", help="Use explicit runtime-defined dynamic TIME PT evidence")
    parser.add_argument("--fbd-ctud-chain", action="store_true", help="Use FBD CTUD/timer/numeric consumer evidence")
    parser.add_argument("--fbd-ctud", action="store_true", help="Use FBD CTUD core ST evidence")
    parser.add_argument("--ctud-cascade", action="store_true", help="Use two-network CTUD/timer cascade evidence")
    parser.add_argument("--ctud-timers", action="store_true", help="Use CTUD to timer evidence")
    parser.add_argument("--counters", action="store_true", help="Use separate CTU/CTD fixture evidence directories")
    parser.add_argument("--timer-et", action="store_true", help="Use connected TIME ET timer fixtures")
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
    if sum([args.dynamic_pt, args.fbd_ctud_chain, args.fbd_ctud, args.ctud_cascade, args.ctud_timers, args.falling_edge, args.time_comparisons, args.stateful, args.timers, args.counters, args.timer_et, args.timer_zero, args.time_selectors, args.time_selector_st, args.scalar_mux, args.timer_zero_native, args.dynamic_counters]) > 1:
        parser.error("Select one fixture set")
    prefix = "fbd-dynamic-pt" if args.dynamic_pt else "fbd-ctud-chain" if args.fbd_ctud_chain else "fbd-ctud-core" if args.fbd_ctud else "ld-ctud-cascade" if args.ctud_cascade else "ld-ctud-timer" if args.ctud_timers else "ld-timer-et" if args.ld_timer_et else "fbd-falling" if args.falling_edge else "fbd-time-comparison" if args.time_comparisons else "fbd-dynamic-counter" if args.dynamic_counters else "fbd-timer-zero-native" if args.timer_zero_native else "fbd-scalar-mux" if args.scalar_mux else "fbd-time-selector-st" if args.time_selector_st else "fbd-time-selector" if args.time_selectors else "fbd-timer-zero" if args.timer_zero else "fbd-timer-et" if args.timer_et else "plcopen-counter" if args.counters else "plcopen-timer" if args.timers else "plcopen-stateful" if args.stateful else "plcopen"
    compiler, vcvars, includes = (p.resolve() for p in (args.cl, args.vcvars, args.runtime_include))
    if not compiler.is_file() or not vcvars.is_file() or not includes.is_dir():
        parser.error('Compiler, environment script and runtime include directory must exist')
    if vcvars.suffix.lower() != '.bat' or any(c in str(vcvars) for c in '&|<>"^%!\r\n'):
        parser.error('Expected a plain local vcvars batch path without shell expansion characters')
    root = Path(__file__).resolve().parents[1] / 'target'
    codegen = root / f'{prefix}-beremiz'
    cpp = root / f'{prefix}-compile'
    output = root / f'{prefix}-native'
    report = json.loads((cpp / 'report.json').read_text(encoding='utf-8'))
    consumer = json.loads((codegen / 'report.json').read_text(encoding='utf-8'))
    if (report.get('compiler') != 'STruC++' or report.get('version') != '0.7.0'
            or report.get('commit') != '09bc6831d0d42fafc4c10c04c3678d57f12cb95b'):
        parser.error('Expected pinned compiler/consumer report')
    fixtures = sorted(p.name for p in (root / f'{prefix}-tests').glob('*.xml'))
    if fixtures != [r['name'] for r in consumer['files']]:
        parser.error('Fixture list changed; rerun consumer checks')
    records = {r['name']: r for r in consumer['files']}
    if [r['name'] for r in report['results']] != [r['name'] for r in consumer['files'] if r.get('st_sha256')]:
        parser.error('Compiler fixture list changed')
    # Validate the entire evidence chain before starting any native compiler.
    for record in consumer['files']:
        name = record['name']
        if Path(name).name != name or not name.endswith('.xml'):
            parser.error('Invalid fixture filename')
        if (sha256(root / f'{prefix}-tests' / name) != record['input_sha256']
                or sha256(codegen / name) != record['output_sha256']):
            parser.error('Stale XML: ' + name)
    for record in report['results']:
        name = record['name']
        if (sha256(codegen / (Path(name).stem + '.st')) != record['st_sha256']
                or record['st_sha256'] != records[name]['st_sha256']):
            parser.error('Stale ST: ' + name)
        if record['success']:
            if record.get('declaration_diagnostics') or not record.get('cpp_files'):
                parser.error('Missing clean audit/C++ hashes: rerun compiler checker')
            for filename, expected in record['cpp_files'].items():
                if Path(filename).name != filename or not filename.endswith(('.cpp', '.hpp')):
                    parser.error('Invalid compiler output filename')
                if sha256(cpp / Path(name).stem / filename) != expected:
                    parser.error('Stale C++: ' + name + '/' + filename)
    # Capture the installed developer environment; compiler calls below use argv,
    # never a shell. No filesystem operations are composed across shells.
    setup = subprocess.run(f'cmd.exe /d /s /c ""{vcvars}" >nul && set"',
                           capture_output=True, text=True, check=True)
    env = dict(os.environ)
    for line in setup.stdout.splitlines():
        if '=' in line and not line.startswith('='):
            key, value = line.split('=', 1)
            env[key] = value
    header_hashes = {p.relative_to(includes).as_posix(): sha256(p)
                     for p in sorted(includes.rglob('*')) if p.is_file()}
    output.mkdir(exist_ok=True)
    results = []
    for record in report['results']:
        if not record['success']:
            continue
        source = cpp / Path(record['name']).stem
        destination = output / source.name
        destination.mkdir(exist_ok=True)
        sources = [source / name for name in record['cpp_files'] if name.endswith('.cpp')]
        if not sources:
            parser.error('No C++ translation units')
        command = [str(compiler), '/nologo', '/std:c++17', '/EHsc', '/c', '/I' + str(includes)]
        compiled = subprocess.run(command + list(map(str, sources)), cwd=destination, env=env,
                                  capture_output=True, text=True)
        objects = [destination / (p.stem + '.obj') for p in sources]
        success = compiled.returncode == 0 and all(p.is_file() for p in objects)
        results.append({'name': record['name'], 'success': success,
                        'cpp_files': record['cpp_files'], 'returncode': compiled.returncode,
                        'diagnostics': compiled.stdout + compiled.stderr,
                        'objects': {p.name: sha256(p) for p in objects} if success else {}})
        print(f"{len(results)}: {record['name']}: {'OK' if success else 'FAILED'}", flush=True)
    summary = {'scope': 'MSVC C++17 object compilation only; no linking or execution',
               'cl': str(compiler), 'cl_sha256': sha256(compiler), 'vcvars_sha256': sha256(vcvars),
               'runtime_headers': header_hashes, 'results': results,
               'skipped': [r['name'] for r in report['results'] if not r['success']]}
    (output / 'report.json').write_text(json.dumps(summary, indent=2) + '\n', encoding='utf-8')
    failed = sum(not r['success'] for r in results)
    print(f'{len(results)-failed}/{len(results)} compiled to native objects; {len(summary["skipped"])} upstream failures excluded')
    if failed:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
