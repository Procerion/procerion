"""Pure declaration-audit regression tests; no Beremiz checkout or wx required."""
import unittest
from lxml import etree
from validate_plcopen_beremiz import audit_generated_st


def project(values):
    root = etree.Element("{http://www.plcopen.org/xml/tc6_0201}project")
    current = root
    for tag in ("types", "dataTypes", "dataType", "baseType", "enum", "values"):
        current = etree.SubElement(current, "{http://www.plcopen.org/xml/tc6_0201}" + tag)
        if tag == "dataType":
            current.set("name", "Mode")
    for name, value in values:
        member = etree.SubElement(current, "{http://www.plcopen.org/xml/tc6_0201}value", name=name)
        if value is not None:
            member.set("value", str(value))
    return root


class DeclarationAudit(unittest.TestCase):
    def test_sparse_and_negative_values_must_survive(self):
        model = project([("Idle", 0), ("Running", 5), ("Failed", -2)])
        self.assertEqual(audit_generated_st(model, "Mode : (Idle := 0, Running := 5, Failed := -2);"), [])
        issue, = audit_generated_st(model, "Mode : (Idle, Running, Failed);")
        self.assertEqual(issue["expected"], [("idle", 0), ("running", 5), ("failed", -2)])
        self.assertEqual(issue["generated"], [("idle", 0), ("running", 1), ("failed", 2)])

    def test_implicit_values_and_identifier_case(self):
        model = project([("Idle", None), ("Running", None), ("Failed", None)])
        self.assertEqual(audit_generated_st(model, "MODE : (IDLE, Running, failed);"), [])

    def test_mixed_explicit_and_implicit_increment(self):
        model = project([("Idle", -2), ("Running", None), ("Failed", 5)])
        self.assertEqual(audit_generated_st(model, "Mode : (Idle := -2, Running := -1, Failed := 5);"), [])

    def test_reordering_missing_or_ambiguous_declaration_is_not_accepted(self):
        model = project([("Idle", None), ("Running", None)])
        for text in ("Mode : (Running, Idle);", "", "Mode : (Idle, Running);\nMode : (Idle, Running);",
                     "Mode : (Idle := SOME_EXPR, Running);"):
            with self.subTest(text=text):
                self.assertTrue(audit_generated_st(model, text))

    def test_invalid_nested_array_base_is_reported(self):
        model = project([])
        self.assertEqual(audit_generated_st(model, "Matrix : ARRAY [0..1] OF ARRAY [0..1] OF INT;"), [])
        self.assertEqual(audit_generated_st(model, "Message : ARRAY [0..1] OF STRING := ['OF array', 'ok'];"), [])
        issue, = audit_generated_st(model, "Matrix : ARRAY [0..1] OF array := [[1,2],[3,4]];")
        self.assertEqual(issue["kind"], "nested-array-base")


if __name__ == "__main__":
    unittest.main()
