# -*- coding: utf-8 -*-
# Procerion Logic Studio: CODESYS project export.
# Runs inside the user's own CODESYS (script engine, IronPython 2.7):
#   CODESYS.exe --profile="..." --noUI --runscript="<dir>\codesys_export.py"
# Opens <dir>\in.project (a copy of the user's project), writes <dir>\export.json and closes
# the project without saving. Reads the project's own objects only: POU, GVL and DUT text,
# tasks, the device tree with parameters and the library references (names and versions).
# Library contents are never opened or exported.
import os, io

HERE = os.path.dirname(os.path.abspath(__file__))
FORMAT = 1


def text(value):
    if value is None:
        return u"null"
    if not isinstance(value, unicode):
        try:
            value = unicode(value)
        except Exception:
            value = unicode(str(value), "utf-8", "replace")
    out = [u'"']
    for ch in value:
        code = ord(ch)
        if ch == u'"':
            out.append(u'\\"')
        elif ch == u"\\":
            out.append(u"\\\\")
        elif ch == u"\n":
            out.append(u"\\n")
        elif ch == u"\r":
            out.append(u"\\r")
        elif ch == u"\t":
            out.append(u"\\t")
        elif code < 0x20:
            out.append(u"\\u%04x" % code)
        else:
            out.append(ch)
    out.append(u'"')
    return u"".join(out)


def dump(value):
    if value is None:
        return u"null"
    if value is True:
        return u"true"
    if value is False:
        return u"false"
    if isinstance(value, (int, long)):
        return unicode(value)
    if isinstance(value, dict):
        return u"{" + u",".join(text(k) + u":" + dump(v) for k, v in value.items()) + u"}"
    if isinstance(value, (list, tuple)):
        return u"[" + u",".join(dump(v) for v in value) + u"]"
    return text(value)


def attr(o, name):
    try:
        return getattr(o, name)
    except Exception:
        return None


def flag(o, name):
    try:
        return bool(getattr(o, name))
    except Exception:
        return False


objects = []
tasks = []
devices = []
libraries = []
warnings = []


def walk(o, parent, path):
    name = o.get_name()
    here = path + [name]
    index = len(objects)
    entry = {"name": name, "parent": parent, "path": u"/".join(here)}
    kinds = []
    for k in ("is_device", "is_folder", "is_application", "is_libman", "is_task_configuration", "is_task"):
        if flag(o, k):
            kinds.append(k[3:])
    entry["kinds"] = kinds
    if flag(o, "has_textual_declaration"):
        try:
            entry["declaration"] = o.textual_declaration.text
        except Exception as e:
            warnings.append(u"%s: declaration: %s" % (entry["path"], e))
    if flag(o, "has_textual_implementation"):
        try:
            entry["implementation"] = o.textual_implementation.text
        except Exception as e:
            warnings.append(u"%s: implementation: %s" % (entry["path"], e))
    objects.append(entry)

    if "task" in kinds:
        pous = []
        try:
            for p in o.pous:
                pous.append(unicode(p))
        except Exception:
            pass
        tasks.append({
            "name": name,
            "kind": unicode(attr(o, "kind_of_task")),
            "interval": unicode(attr(o, "interval")),
            "interval_unit": unicode(attr(o, "interval_unit")),
            "priority": unicode(attr(o, "priority")),
            "pous": pous,
        })
    if "libman" in kinds:
        try:
            for r in o.references:
                libraries.append({
                    "name": unicode(attr(r, "name")),
                    "namespace": unicode(attr(r, "namespace")),
                    "resolution": unicode(attr(r, "effective_resolution")),
                    "placeholder": flag(r, "is_placeholder"),
                })
        except Exception as e:
            warnings.append(u"libraries: %s" % e)
    if "device" in kinds:
        device = {"object": index, "path": entry["path"], "name": name}
        try:
            ident = o.get_device_identification()
            device["type"] = unicode(ident.type)
            device["id"] = unicode(ident.id)
            device["version"] = unicode(ident.version)
        except Exception as e:
            warnings.append(u"%s: identification: %s" % (entry["path"], e))
        parameters = []
        try:
            for c in o.connectors:
                for p in c.host_parameters:
                    try:
                        parameters.append({
                            "connector": unicode(c.interface),
                            "id": unicode(p.id),
                            "name": unicode(p.name),
                            "value": unicode(p.value),
                        })
                    except Exception:
                        pass
        except Exception as e:
            warnings.append(u"%s: parameters: %s" % (entry["path"], e))
        device["parameters"] = parameters
        devices.append(device)

    for c in o.get_children(False):
        walk(c, index, here)


result = {"format": FORMAT}
try:
    proj = projects.open(os.path.join(HERE, "in.project"), primary=True)
    try:
        for top in proj.get_children(False):
            walk(top, None, [])
    finally:
        proj.close()
    result["ok"] = True
except Exception as e:
    result["ok"] = False
    result["error"] = unicode(e)
result["objects"] = objects
result["tasks"] = tasks
result["devices"] = devices
result["libraries"] = libraries
result["warnings"] = warnings

f = io.open(os.path.join(HERE, "export.json.tmp"), "w", encoding="utf-8")
f.write(dump(result))
f.close()
target = os.path.join(HERE, "export.json")
if os.path.exists(target):
    os.remove(target)
os.rename(os.path.join(HERE, "export.json.tmp"), target)
