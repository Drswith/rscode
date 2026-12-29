"""Verify and report Rust test correspondence without compiling or executing upstream code.

By default use the committed index, including platform-conditional declarations.
Pass --verify-source PATH to compare the index with the pinned Git tree.
Pass --run to run all mapped local assertions and verify the exact known differences.
Mapping statuses describe the scope of assertions, never a test run's outcome.
"""
import argparse
import hashlib
import io
import json
import re
import subprocess
import tarfile
from collections import Counter, defaultdict
from pathlib import Path
from cleanup import test_env

BASE = Path(__file__).resolve().parent
REPO = BASE.parents[1]
LOCAL = REPO / "crates/rscode-workbench"
PIN = "edb1012db1568dacd019ace713bf8994a307dcd4"
WORKBENCH = "native/crates/app/src/workbench/"
INDEX = BASE / "behavior-index.tsv"
INDEX_SHA = "96b4631fda18ae41c66e7df043bdcb7d1e24a19880b211051642a8dfa0ed34ad"
VECTORS = BASE / "behavior-vectors.json"
VECTORS_SHA = "439760e630f28698976da4b8d4a0955f51840d9cdd0651fbaf2dfdc3a2a49d10"
EXCLUSIONS_SHA = "07aab456e64a4dcc2410375a86ce031e195a83f82c35324827970138aa573db7"
LIB_PORTS = {"src/vsc_ui/tooltip/rokartur.rs", "src/app/part_focus/rokartur.rs"}
UI_SCOPE_SHA = "927864c564eae99f87a546ccd3f1674bdf2fec7ebba79d7b388ec9a304e410d7"
FRAME_TIME = "rokartur_frame_time"

# These two attribute forms cover the pinned tree. Fail on an unmatched declaration.
ATTR = re.compile(r"^[ \t]*#\[((?:gpui::)?test)\]", re.MULTILINE)
FUNCTION = re.compile(r"\s*(?:#\[[^\n]+\]\s*)*(?:async )?fn (\w+)\(")


def declarations(path, source):
    for attr in ATTR.finditer(source):
        function = FUNCTION.match(source, attr.end())
        line = 1 + source.count("\n", 0, attr.start())
        if not function:
            raise ValueError(f"unparsed test at {path}:{line}")
        yield path, line, attr[1], function[1]


def vectors(sources):
    """Extract only the known literal assertion forms. No Rust evaluation."""
    keyboard = {}
    for test in (
        "a_single_chord_keybinding_is_dispatched",
        "a_multi_chord_keybinding_is_dispatched",
        "a_single_chord_keybinding_with_an_empty_command_unbinds_it",
        "a_multi_chord_keybinding_with_an_empty_command_is_not_a_command",
        "issue_16498_chord_mode_is_quit_for_invalid_chords",
        "can_trigger_command_that_is_sharing_keybinding_with_chord",
        "cannot_trigger_chord_if_command_is_overwriting",
    ):
        body = sources["keyboard/tests.rs"].split(f"fn {test}(", 1)[1].split("\n}", 1)[0]
        bindings = re.findall(r'kb_item\("([^"]+)", "([^"]*)", (None|Some\("key1"\))\)', body)
        steps = []
        for line in body.splitlines():
            if 'set_context(&workbench, "key1"' in line:
                steps.append(dict(context="Some(true)" in line))
            elif "assert_eq!(press(" in line:
                key = re.search(r'press\(&workbench, "([^"]+)"', line)[1]
                command = re.search(r'\["(\w+)"', line)
                steps.append(dict(key=key, command=command[1] if command else None,
                                  waiting="Some(waiting())" in line))
        if len(bindings) != body.count("kb_item(") or not steps or not bindings:
            raise ValueError(f"unrecognized keybinding case {test}")
        keyboard[test] = dict(bindings=[[key, cmd, when != "None"] for key, cmd, when in bindings],
                              steps=steps)
    edges = {}
    before = [0, 0]
    for command, anchor, head in re.findall(
        r'assert_eq!\(run\(&workbench, cx, "(cursorLine\w+)"\), \(\(0, (\d+)\), \(0, (\d+)\)\)',
        sources["editor_commands/tests.rs"],
    ):
        after = [int(anchor), int(head)]
        edges[command] = [before, after]
        before = after
    if len(edges) != 4:
        raise ValueError("unexpected line-edge command count")
    options = defaultdict(list)
    for key, raw, expected in re.findall(
        r'assert_eq!\(validate\(&(FONT_SIZE|LINE_HEIGHT|RENDER_WHITESPACE|CURSOR_STYLE|'
        r'CURSOR_BLINKING|TAB_SIZE), (Value::Null|json!\([^)]+\))\), ([^;]+)\);',
        sources["editor_options/tests.rs"],
    ):
        value = None if raw == "Value::Null" else json.loads(raw[6:-1])
        result = "default" if expected == "default" else json.loads(expected.removesuffix("."))
        options[key].append([value, result])
    if sum(map(len, options.values())) != 15:
        raise ValueError("unexpected option assertion count")
    blocks = {}
    for name in ("a_code_editor_reads_its_language_block",
                 "bracket_pair_colorization_takes_the_language_block",
                 "the_mouse_find_scroll_and_minimap_options_take_the_language_block"):
        body = sources["editor_options/tests.rs"].split(f"fn {name}(", 1)[1]
        blocks[name] = json.loads(body.split('let settings = r#"', 1)[1].split('"#;', 1)[0])
    return json.dumps(dict(keyboard=keyboard, line_edges=edges, options=options,
                           language_blocks=blocks), indent=2, sort_keys=True) + "\n"


def pinned_data(path):
    archive = subprocess.check_output(["git", "-C", path, "archive", "--format=tar", PIN, WORKBENCH])
    rows = []
    sources = {}
    with tarfile.open(fileobj=io.BytesIO(archive)) as files:
        for file in sorted(files.getmembers(), key=lambda f: f.name):
            if file.isfile() and file.name.endswith(".rs"):
                source = files.extractfile(file).read().decode("utf-8")
                path = file.name.removeprefix(WORKBENCH)
                rows.extend(declarations(path, source))
                if path in ("keyboard/tests.rs", "editor_commands/tests.rs", "editor_options/tests.rs"):
                    sources[path] = source
    index = "".join(f"{file}\t{line}\t{attr}\t{name}\n" for file, line, attr, name in rows)
    return index, vectors(sources)


def rows(name):
    for row in (BASE / name).read_text(encoding="utf8").splitlines():
        if row and not row.startswith("#"):
            yield row.split("\t")


def difference_ids():
    differences = {}
    ids = set()
    for code, name, message in rows("behavior-differences.tsv"):
        if not re.fullmatch(r"RK-\d{3,}", code) or not message or code in ids or name in differences:
            raise ValueError(f"invalid or duplicate difference: {code} {name}")
        ids.add(code)
        differences[name] = dict(failure_id=code, panic=f"[{code}] {message}")
    return differences


def cargo_filter(location, name, modules):
    path = Path(location.rsplit(":", 1)[0])
    if path.as_posix() in LIB_PORTS:
        return "lib", "::".join((*path.with_suffix("").parts[1:], name))
    if path.parts[0] == "src":
        return "lib", "::".join((*path.with_suffix("").parts[1:], "tests", name))
    if path.parent.as_posix() == "tests":
        return path.stem, name
    if len(modules[path]) == 1:
        target, module = modules[path][0]
        return target, f"{module}::{name}"
    raise ValueError(f"need a qualified test filter for {location}")


def check_previous_map(previous, upstream):
    strength = {"probe": 0, "partial": 1, "direct": 2}
    current = {(key, item["test"]): item["scope"] for key, case in upstream.items()
               for item in case["evidence"]}
    errors = []
    for key, scope, test, _ in previous:
        new_scope = current.get((key, test))
        if new_scope is None:
            errors.append(f"{key} / {test} removed")
        elif strength[new_scope] < strength[scope]:
            errors.append(f"{key} / {test} downgraded from {scope} to {new_scope}")
    if errors:
        raise ValueError("behavior mapping regressions: " + ", ".join(errors))


def apply_scope(upstream, scope):
    if [row[0] for row in scope] != list(upstream):
        raise ValueError("missing, extra or reordered UI scope entries")
    for key, kind, reason in scope:
        if kind not in {"ui", "mixed", "internal", "excluded"} or not reason.strip():
            raise ValueError(f"invalid UI review for {key}")
        case = upstream[key]
        if (kind == "excluded") != ("excluded" in case):
            raise ValueError(f"unexpected architecture exclusion for {key}")
        if kind == "internal" and (case["evidence"] or "gap" in case):
            raise ValueError(f"internal test in UI audit: {key}")
        case.update(kind=kind, review=reason)


def report(index):
    upstream = {}
    for row in index.splitlines():
        path, line, attr, name = row.split("\t")
        key = f"{path}::{name}"
        if key in upstream:
            raise ValueError(f"duplicate upstream case {key}")
        upstream[key] = dict(line=int(line), attribute=attr, evidence=[])
    if Counter(case["attribute"] for case in upstream.values()) != {"gpui::test": 2025, "test": 712}:
        raise ValueError("unexpected upstream test totals")

    local = defaultdict(list)
    test_modules = defaultdict(list)
    probes = set()
    for base, files in ((LOCAL, sorted((LOCAL / "src").rglob("*.rs"))),
                        (LOCAL, sorted((LOCAL / "tests").rglob("*.rs")))):
        for file in files:
            path = file.relative_to(base).as_posix()
            source = file.read_text(encoding="utf8")
            if file.parent == LOCAL / "tests":
                for subfile, module in re.findall(r'#\[path = "([^"]+)"\]\s*mod (\w+);', source):
                    test_modules[Path("tests") / subfile].append((file.stem, module))
            port = path.startswith("tests/rokartur") or path in LIB_PORTS
            lines = source.splitlines() if port else []
            for _, line, _, name in declarations(path, source):
                local[name].append(f"{path}:{line}")
                if port and lines[line].strip().startswith("#[ignore"):
                    probes.add(name)

    differences = difference_ids()
    linked = set()
    for row in rows("behavior-map.tsv"):
        key, scope, name, note = row
        if key not in upstream or scope not in {"direct", "partial", "probe"} or not note:
            raise ValueError(f"invalid mapping: {row}")
        if len(local[name]) != 1:
            raise ValueError(f"missing or ambiguous local test: {name}")
        location = local[name][0]
        target, test_filter = cargo_filter(location, name, test_modules)
        if (scope == "probe") != (name in probes):
            raise ValueError(f"unexpected difference target: {row}")
        if (key, name) in linked:
            raise ValueError(f"duplicate mapping: {row}")
        linked.add((key, name))
        evidence = dict(test=name, location=location, target=target, filter=test_filter,
                        scope=scope, note=note)
        if name in probes:
            evidence["failure_id"] = differences[name]["failure_id"]
        upstream[key]["evidence"].append(evidence)

    ports = {name for name, locations in local.items()
             if any(location.startswith("tests/rokartur") or location.rsplit(":", 1)[0] in LIB_PORTS
                    for location in locations)}
    unmapped = ports - {name for _, name in linked}
    if unmapped:
        raise ValueError(f"unmapped behavior tests: {sorted(unmapped)}")
    if probes != differences.keys():
        raise ValueError(f"difference table and tests disagree: {sorted(probes ^ differences.keys())}")
    for key, reason in rows("behavior-gaps.tsv"):
        if key not in upstream or not reason.strip() or "gap" in upstream[key] or upstream[key]["evidence"]:
            raise ValueError(f"invalid, duplicate or obsolete gap: {key}")
        upstream[key]["gap"] = reason
    exclusions = BASE / "behavior-exclusions.tsv"
    if hashlib.sha256(exclusions.read_text(encoding="utf8").encode()).hexdigest() != EXCLUSIONS_SHA:
        raise ValueError("changed ADR-0002 exclusion list")
    for key, boundary, reason in rows(exclusions):
        if (key not in upstream or boundary not in {"ADR-0002:js", "ADR-0002:webview"} or not reason.strip()
                or "gap" in upstream[key] or upstream[key]["evidence"]):
            raise ValueError(f"invalid exclusion: {key}")
        upstream[key].update(excluded=boundary, gap=reason)
    scope = BASE / "ui-scope.tsv"
    if hashlib.sha256(scope.read_text(encoding="utf8").encode()).hexdigest() != UI_SCOPE_SHA:
        raise ValueError("changed UI scope review")
    apply_scope(upstream, list(rows(scope)))
    totals = Counter()
    modules = defaultdict(Counter)
    for key, case in upstream.items():
        scopes = {item["scope"] for item in case["evidence"]}
        default = case["kind"] if case["kind"] in {"excluded", "internal"} else "unmapped"
        scope = next((s for s in ("probe", "direct", "partial") if s in scopes), default)
        if scope == "unmapped" and not case.get("gap"):
            raise ValueError(f"unreviewed upstream test: {key}")
        case["scope"] = scope
        totals[scope] += 1
        modules[key.split("/")[0].split(".")[0]][scope] += 1
    if totals["excluded"] != 15:
        raise ValueError("changed architecture exclusions")
    return dict(revision=PIN, tree=WORKBENCH, baseline="1.151.1", totals=totals,
                modules=modules, cases=upstream, workbench_declarations=local,
                expected_differences=differences)


def check_output(names, expected, output, returncode, *, filtered=False):
    # libtest prints panics on stderr between the test name and FAILED under --nocapture.
    # Both streams are redirected to a single file and the suite runs on one test thread.
    started = re.findall(r"^test ([\w:]+) \.\.\.", output, re.MULTILINE)
    passed = re.findall(r"^test ([\w:]+) \.\.\. ok$", output, re.MULTILINE)
    panics = re.findall(r"^thread '([^']+)' (?:\(\d+\) )?panicked at [^\n]+:\n([^\n]*)",
                        output, re.MULTILINE)
    errors = []
    if Counter(started) != Counter(names):
        missing = sorted(names - set(started))
        extra = sorted((Counter(started) - Counter(names)).elements())
        errors.append(f"wrong test inventory, missing {missing}, unexpected {extra}")
    if (Counter(passed + [name for name, _ in panics]) != Counter(started)
            or output.count("panicked at ") != len(panics)):
        errors.append("missing or duplicate outcomes, or unexpected background panic")
    if returncode != (101 if panics else 0):
        errors.append(f"unexpected cargo exit {returncode} with {len(panics)} panic(s)")
    status = "FAILED" if panics else "ok"
    summary = (f"test result: {status}. {len(passed)} passed; {len(panics)} failed; "
               "0 ignored; 0 measured; ")
    pattern = r"\d+" if filtered else "0"
    if len(re.findall(re.escape(summary) + pattern + " filtered out;", output)) != 1:
        errors.append(f"missing exact libtest summary {summary}")
    known, unexpected = {}, {}
    for name, message in panics:
        if name not in expected or message != expected[name]["panic"]:
            unexpected[name] = message
            errors.append(f"unexpected failure in {name}: {message}")
        else:
            known[name] = expected[name]["failure_id"]
    fixed = {name: expected[name]["failure_id"] for name in passed if name in expected}
    return dict(exit_code=returncode, passed=sorted(passed), known=known, unexpected=unexpected, fixed=fixed, errors=errors)


def frame_times(output):
    samples = {}
    for name, distance, minimum, ms in re.findall(
            r"^---- (\w+) stdout ----\nframe-time frames=600 "
            r"moved=([\d.]+) min=(\d+) "
            r"median/p95/p99/max\(ms\)=\[([\d., ]+)\]$", output, re.MULTILINE):
        values = [float(x) for x in ms.split(",")]
        if len(values) != 4 or values != sorted(values) or name in samples:
            raise ValueError(f"invalid frame times: {name}")
        samples[name] = dict(ms=values, frames=600)
        samples[name].update(distance=float(distance), minimum=int(minimum))
    return samples


def run_suite(result, target, log):
    tests = {item["filter"]: item["test"] for case in result["cases"].values()
             for item in case["evidence"] if item["target"] == target}
    expected = {name: result["expected_differences"][key] for name, key in tests.items()
                if key in result["expected_differences"]}
    command = ["cargo", "test", "--locked", "-p", "rscode-workbench"]
    command.extend(["--lib"] if target == "lib" else ["--test", target])
    if target == FRAME_TIME:
        command.append("--release")
    command.extend(["--", "--include-ignored"])
    if target == FRAME_TIME:
        command.append("--show-output")
    elif expected:
        command.append("--nocapture")
    filtered = not target.startswith("rokartur_")
    if filtered:
        command.extend(["--exact", *sorted(tests)])
    command.extend(["--test-threads=1", "--color", "never"])
    print(" ".join(command), flush=True)
    with log.open("wb") as stream, test_env() as env:
        run = subprocess.run(command, cwd=REPO, env=env, stdout=stream, stderr=subprocess.STDOUT)
    output = log.read_text(encoding="utf8", errors="replace")
    run_info = check_output(set(tests), expected, output, run.returncode, filtered=filtered)
    if target == FRAME_TIME:
        run_info["samples"] = frame_times(output)
        if set(run_info["samples"]) != set(tests):
            run_info["errors"].append("missing frame times or unexpected performance case")
    run_info.update(command=command, log=log.name)
    print(f"{target}: {len(run_info['passed'])} passed, {len(run_info['known'])} known "
          f"differences, {len(run_info['errors'])} errors -> {log}")
    for name in sorted(run_info["known"]):
        print(f"  {expected[name]['panic']} ({name})")
    for name, code in run_info["fixed"].items():
        print(f"  {code} now passes. Remove #[ignore] from {name} and update both tables.")
    if run_info["errors"]:
        print(output)
        for error in run_info["errors"]:
            print(f"ERROR: {error}")
    return run_info


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--previous-map", type=Path, help="Check per-case coverage against a prior TSV")
    parser.add_argument("--verify-source", type=Path, metavar="REPOSITORY")
    parser.add_argument("--run", action="store_true")
    parser.add_argument("--output", type=Path, default=REPO / "target/rokartur/behavior.json")
    args = parser.parse_args()
    index = INDEX.read_text(encoding="utf8")
    if hashlib.sha256(index.encode()).hexdigest() != INDEX_SHA:
        raise SystemExit("changed behavior-index.tsv")
    data = VECTORS.read_text(encoding="utf8")
    if hashlib.sha256(data.encode()).hexdigest() != VECTORS_SHA:
        raise SystemExit("changed behavior-vectors.json")
    if args.verify_source and pinned_data(args.verify_source) != (index, data):
        raise SystemExit(f"behavior data does not match {PIN}:{WORKBENCH}")
    result = report(index)
    if args.previous_map:
        check_previous_map(rows(args.previous_map.resolve()), result["cases"])
    args.output.parent.mkdir(parents=True, exist_ok=True)
    if args.run:
        logs = {"rokartur_behavior": "behavior", "rokartur_differences": "differences", "lib": "hover"}
        suites = {item["target"] for case in result["cases"].values() for item in case["evidence"]}
        result["runs"] = {name: run_suite(result, name, args.output.parent / (logs.get(name, name) + ".log"))
                          for name in sorted(suites)}
    args.output.write_text(json.dumps(result, sort_keys=True, indent=2) + "\n", encoding="utf8")
    print(f"{len(result['cases'])} upstream declarations: {dict(result['totals'])} -> {args.output}")
    if any(run["errors"] for run in result.get("runs", {}).values()):
        raise SystemExit("behavior gate failed")


if __name__ == "__main__":
    main()
