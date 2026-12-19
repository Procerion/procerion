"""Independent XSD and BOOL truth-table checks for generated Rust test fixtures.

Run after `cargo test --manifest-path crates/studio/Cargo.toml plcopen`:
  python crates/studio/tests/validate_plcopen.py /path/to/tc6_xml_v201.xsd
Requires lxml. Schema acquisition is explicit; this test never downloads anything.
"""
from pathlib import Path
import sys
import struct
import math
from itertools import product
from lxml import etree

NS = {"p": "http://www.plcopen.org/xml/tc6_0201"}


def float32(value):
    value = float(value)
    try:
        return struct.unpack("!f", struct.pack("!f", value))[0]
    except OverflowError:
        return math.copysign(float("inf"), value)


def literal(expression):
    if expression in ("TRUE", "FALSE"):
        return expression == "TRUE"
    if expression.upper().startswith("REAL#"):
        return float32(expression[5:])
    return int(expression.split("#", 1)[-1])


def negated(element):
    return element.get("negated", "false") in ("true", "1")


def evaluate(fbd, inputs):
    values, outputs = {}, {}
    ordered = sorted(
        (e for e in fbd if "executionOrderId" in e.attrib),
        key=lambda e: int(e.get("executionOrderId")),
    )
    assert len({e.get("executionOrderId") for e in ordered}) == len(ordered)

    def read(element):
        connection = element.find("p:connectionPointIn/p:connection", NS)
        result = values[connection.get("refLocalId")]
        return (not result) if negated(element) else result

    for element in ordered:
        tag = etree.QName(element).localname
        if tag == "inVariable":
            expression = element.findtext("p:expression", namespaces=NS)
            value = inputs[expression] if expression in inputs else literal(expression)
            values[element.get("localId")] = (not value) if negated(element) else value
        elif tag == "block":
            args = [read(v) for v in element.findall("p:inputVariables/p:variable", NS)]
            kind = element.get("typeName")
            if kind in ("ADD", "SUB", "MUL"):
                pins = {v.get("formalParameter"): read(v) for v in element.findall("p:inputVariables/p:variable", NS)}
                assert set(pins) == {f"IN{i}" for i in range(1,len(pins)+1)}
                assert len(pins) == 2 if kind == "SUB" else 2 <= len(pins) <= 16
                operands = [pins[f"IN{i}"] for i in range(1,len(pins)+1)]
                assert all(type(v) is float for v in operands)
                value = operands[0]
                for operand in operands[1:]:
                    value = float32(value + operand if kind == "ADD" else value - operand if kind == "SUB" else value * operand)
            elif kind in ("BOOL_TO_INT", "INT_TO_DINT", "INT_TO_REAL", "DINT_TO_REAL"):
                assert len(args) == 1
                if kind == "BOOL_TO_INT":
                    assert type(args[0]) is bool
                    value = 1 if args[0] else 0
                else:
                    assert type(args[0]) is int
                    value = args[0] if kind == "INT_TO_DINT" else float32(args[0])
            elif kind in ("MIN", "MAX"):
                pins = {v.get("formalParameter"): read(v) for v in element.findall("p:inputVariables/p:variable", NS)}
                assert set(pins) == {f"IN{i}" for i in range(1,len(pins)+1)}
                values_in_order = [pins[f"IN{i}"] for i in range(1,len(pins)+1)]
                value = values_in_order[0]
                for candidate in values_in_order[1:]:
                    if (candidate < value) if kind == "MIN" else (candidate > value):
                        value = candidate
            elif kind == "MUX":
                pins = {v.get("formalParameter"): read(v) for v in element.findall("p:inputVariables/p:variable", NS)}
                count = len(pins) - 1
                assert set(pins) == {"K"} | {f"IN{i}" for i in range(count)}
                index = pins["K"]
                assert type(index) is int
                first = pins["IN0"]
                value = pins[f"IN{index}"] if 0 <= index < count else (False if type(first) is bool else 0)
            elif kind == "SEL":
                pins = {v.get("formalParameter"): read(v) for v in element.findall("p:inputVariables/p:variable", NS)}
                assert set(pins) == {"G", "IN0", "IN1"}
                value = pins["IN1"] if pins["G"] else pins["IN0"]
            elif kind == "NOT":
                assert len(args) == 1
                value = not args[0]
            elif kind == "AND":
                value = all(args)
            elif kind == "OR":
                value = any(args)
            elif kind == "XOR":
                value = sum(args) % 2 == 1
            elif kind in ("EQ", "NE", "LT", "LE", "GT", "GE"):
                assert len(args) == 2
                a, b = args
                value = {"EQ": a == b, "NE": a != b, "LT": a < b, "LE": a <= b, "GT": a > b, "GE": a >= b}[kind]
            else:
                raise AssertionError(f"Unexpected block {kind}")
            output = element.find("p:outputVariables/p:variable", NS)
            values[element.get("localId")] = (not value) if negated(output) else value
        elif tag == "outVariable":
            outputs[element.findtext("p:expression", namespaces=NS)] = read(element)
        else:
            raise AssertionError(f"Unexpected executable element {tag}")
    return outputs


def evaluate_ld(ld, inputs, edge_memory=None):
    state = dict(inputs)
    if edge_memory is None:
        edge_memory = {}
    power = {}
    def order(element):
        if element.get("executionOrderId") is not None:
            return int(element.get("executionOrderId"))
        kind = etree.QName(element).localname
        assert kind in ("leftPowerRail", "rightPowerRail")
        return 0 if kind == "leftPowerRail" else float("inf")
    ordered = sorted(ld, key=order)
    assert len({e.get("localId") for e in ordered}) == len(ordered)
    explicit = [e.get("executionOrderId") for e in ordered if e.get("executionOrderId") is not None]
    assert len(set(explicit)) == len(explicit)
    for element in ordered:
        tag = etree.QName(element).localname
        if tag == "leftPowerRail":
            value = True
        else:
            connections = element.findall("p:connectionPointIn/p:connection", NS)
            assert connections
            incoming = [power[c.get("refLocalId")] for c in connections]
            value = any(incoming)
            if tag == "contact":
                symbol = element.findtext("p:variable", namespaces=NS)
                sample = state[symbol]
                edge = element.get("edge", "none")
                if edge == "rising":
                    previous = edge_memory.get(element.get("localId"), False)
                    edge_memory[element.get("localId")] = sample
                    condition = sample and not previous
                    assert not negated(element)
                else:
                    assert edge == "none", edge
                    condition = sample ^ negated(element)
                value = value and condition
            elif tag == "coil":
                symbol = element.findtext("p:variable", namespaces=NS)
                storage = element.get("storage", "none")
                if storage == "none":
                    state[symbol] = value ^ negated(element)
                elif storage in ("set", "reset"):
                    if value:
                        state[symbol] = storage == "set"
                else:
                    raise AssertionError(storage)
            else:
                assert tag == "rightPowerRail", tag
        power[element.get("localId")] = value
    return state


def main():
    schema = etree.XMLSchema(etree.parse(sys.argv[1]))
    folder = Path(__file__).resolve().parents[1] / "target/plcopen-tests"
    files = list(folder.glob("*.xml"))
    assert len(files) >= 16, "Run the Rust PLCopen tests first"
    cases = 0
    int_cases = 0
    dint_cases = 0
    real_cases = 0
    sel_cases = 0
    mux_cases = 0
    extrema_cases = 0
    conversion_cases = 0
    arithmetic_cases = 0
    ld_cases = 0
    for path in files:
        tree = etree.parse(str(path))
        schema.assertValid(tree)
        for fbd in tree.findall(".//p:FBD", NS):
            ids = [e.get("localId") for e in fbd]
            assert len(ids) == len(set(ids)), path
            for connection in fbd.findall(".//p:connection", NS):
                assert connection.get("refLocalId") in ids, path
            if path.stem.startswith("arithmetic-"):
                operation = path.stem.split("-")[1]
                samples = [-float32(3.4028235e38),-2.0,-0.0,0.0,float32(1e-45),1.0,2.0,float32(3.4028235e38)]
                for operands in product(samples,repeat=2 if operation == "sub" else 3):
                    expected = operands[0]
                    for operand in operands[1:]:
                        expected = float32(expected + operand if operation == "add" else expected - operand if operation == "sub" else expected * operand)
                    inputs = {"Left":operands[0],"Right":operands[1]}
                    if len(operands) == 3:
                        inputs["Third"] = operands[2]
                    actual = evaluate(fbd,inputs)["Lamp"]
                    assert math.isnan(actual) if math.isnan(expected) else actual == expected,(path.name,operands)
                    assert struct.pack("!f",actual) == struct.pack("!f",expected)
                    arithmetic_cases += 1
            if path.stem.startswith("convert-"):
                operation = path.stem.split("-")[1]
                samples = [False,True] if operation == "bool_to_int" else ([-2147483648,-16777217,-16777216,-1,0,1,16777216,16777217,2147483647] if operation == "dint_to_real" else [-32768,-1,0,1,32767])
                for sample in samples:
                    expected = int(sample) if operation in ("bool_to_int","int_to_dint") else float32(sample)
                    actual = evaluate(fbd,{"Enable":sample})["Lamp"]
                    assert actual == expected,(path.name,sample)
                    if operation not in ("bool_to_int","int_to_dint"):
                        assert struct.pack("!f",actual) == struct.pack("!f",expected)
                    conversion_cases += 1
            if path.stem.startswith("extrema-"):
                _, family, operation, *_ = path.stem.split("-")
                samples = {"int": [-32768,-1,0,1,32767], "dint": [-2147483648,-1,0,1,2147483647],
                           "real": [-float32(3.4028235e38),-1.25,-0.0,0.0,float32(1e-45),1.25,float32(3.4028235e38),float("nan"),float("inf"),-float("inf")]}[family]
                for left, right, third in product(samples,repeat=3):
                    expected = (min if operation == "min" else max)(left,right,third)
                    actual = evaluate(fbd,{"Left":left,"Right":right,"Third":third})["Lamp"]
                    if family == "real" and math.isnan(expected):
                        assert math.isnan(actual)
                    else:
                        assert actual == expected,(path.name,left,right,third)
                    if family == "real":
                        assert struct.pack("!f",actual) == struct.pack("!f",expected)
                    extrema_cases += 1
            if path.stem.startswith("mux-"):
                _, family, *_ = path.stem.split("-")
                samples = {"bool": [False,True], "int": [-32768,-1,0,1,32767],
                           "dint": [-2147483648,-1,0,1,2147483647],
                           "real": [-float32(3.4028235e38),-1.25,-0.0,float32(1e-45),1.25,float32(3.4028235e38)]}[family]
                for index, left, right, third in product([-32768,-1,0,1,2,3,32767],samples,samples,samples):
                    expected = [left,right,third][index] if 0 <= index < 3 else (False if family == "bool" else 0)
                    actual = evaluate(fbd,{"Index":index,"Left":left,"Right":right,"Third":third})["Lamp"]
                    assert actual == expected,(path.name,index,left,right,third)
                    if family == "real":
                        assert struct.pack("!f",actual) == struct.pack("!f",expected)
                    mux_cases += 1
            if path.stem.startswith("sel-"):
                _, family, inverted, *_ = path.stem.split("-")
                samples = {"bool": [False,True], "int": [-32768,-1,0,1,32767],
                           "dint": [-2147483648,-1,0,1,2147483647],
                           "real": [-float32(3.4028235e38),-1.25,-0.0,float32(1e-45),1.25,float32(3.4028235e38)]}[family]
                for gate, left, right in product([False,True],samples,samples):
                    expected = right if (gate ^ (inverted == "true")) else left
                    actual = evaluate(fbd,{"Gate":gate,"Left":left,"Right":right})["Lamp"]
                    assert actual == expected,(path.name,gate,left,right)
                    if family == "real":
                        assert struct.pack("!f",actual) == struct.pack("!f",expected)
                    sel_cases += 1
            if path.stem.startswith(("int-", "dint-", "real-")):
                family, kind, inverted, *_ = path.stem.split("-")
                samples = [-2147483648,-1,0,1,2147483647] if family == "dint" else [-32768,-1,0,1,32767]
                if family == "real":
                    largest = struct.unpack("!f", bytes.fromhex("7f7fffff"))[0]
                    smallest = struct.unpack("!f", bytes.fromhex("00000001"))[0]
                    samples = [-largest, -1.25, -0.0, smallest, 1.25, largest]
                for a, b in product(samples, repeat=2):
                    right = ({"dint": -2147483648, "int": -15, "real": 1.25}[family]) if "constant" in path.stem else b
                    expected = {"eq": a == right, "ne": a != right, "lt": a < right, "le": a <= right, "gt": a > right, "ge": a >= right}[kind]
                    outputs = evaluate(fbd, {"Enable":a,"Right":b})
                    assert outputs["Lamp"] == (expected ^ (inverted == "true")),path.name
                    if family == "real":
                        assert outputs["Wide"] == a
                        real_cases += 1
                    elif family == "dint":
                        assert outputs["Wide"] == a
                        dint_cases += 1
                    else:
                        int_cases += 1
            if path.stem.startswith("native-") and path.stem != "native-fbd":
                _, kind, inverted = path.stem.split("-")
                for a, b in product([False, True], repeat=2):
                    left = a ^ (inverted == "true")
                    expected = {"not": not left, "and": left and b, "or": left or b,
                                "xor": left != b, "nand": not (left and b), "nor": not (left or b)}[kind]
                    assert evaluate(fbd, {"Enable": a, "Right": b})["Lamp"] == expected, (path.name, a, b)
                    cases += 1
        for ld in tree.findall(".//p:LD", NS):
            if path.stem.startswith("ld-rising"):
                for sequence in product(list(product([False, True], repeat=2)), repeat=3):
                    for latched in (False, True):
                        state = {"Output": False, "Latched": latched, "NegOut": True}
                        memory = {}
                        previous_a = False
                        previous_b = False
                        for scan, (a, b) in enumerate(sequence):
                            ack = scan == 2
                            expected = (a and not previous_a and not b) if path.stem.startswith("ld-rising-shared") else (a and b and not previous_b)
                            latched = False if ack else latched or expected
                            state.update({"A": a, "B": b, "C": False, "Ack": ack})
                            state = evaluate_ld(ld, state, memory)
                            assert state["Output"] == expected, (path.name, sequence, scan)
                            assert state["Latched"] == latched
                            assert state["NegOut"] is False
                            previous_a = a
                            previous_b = b
                            ld_cases += 1
                continue
            for a, b, c, ack, previous in product([False, True], repeat=5):
                state = evaluate_ld(ld, {"A": a, "B": b, "C": c, "Ack": ack,
                                         "Output": False, "Latched": previous, "NegOut": True})
                expected = ((a or c) and not b) if path.stem.startswith("ld-joined") else ((a and not b) or c)
                assert state["Output"] == expected
                assert state["Latched"] == (False if ack else previous or expected)
                assert state["NegOut"] is False
                ld_cases += 1
    assert cases == 48, cases
    assert int_cases == 650, int_cases
    assert dint_cases == 350, dint_cases
    assert real_cases == 504, real_cases
    assert sel_cases == 720, sel_cases
    assert mux_cases == 6636, mux_cases
    assert extrema_cases == 7500, extrema_cases
    assert conversion_cases == 52, conversion_cases
    assert arithmetic_cases == 3264, arithmetic_cases
    assert ld_cases == 1792, ld_cases
    print(f"{len(files)} XML fixtures passed TC6 2.01 XSD validation; {cases} BOOL FBD, {int_cases} INT FBD, {dint_cases} DINT FBD, {real_cases} REAL FBD, {sel_cases} SEL, {mux_cases} MUX, {extrema_cases} MIN/MAX, {conversion_cases} conversion, {arithmetic_cases} REAL arithmetic and {ld_cases} LD logic/state cases passed.")


if __name__ == "__main__":
    main()
