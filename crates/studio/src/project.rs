//! Readable, versioned project snapshots. Secrets and runtime sessions are excluded.
use super::*;
use serde::{Deserialize, Serialize};
use std::path::Path;
#[cfg(test)]
mod tests {
    #[test]
    fn the_save_dialog_starts_with_the_projects_own_name() {
        assert_eq!(super::file_name("Pump station 2"), "Pump station 2.procerion");
        assert_eq!(super::file_name("Line 1/2: east?"), "Line 1-2- east-.procerion");
        let plain = format!("{}.procerion", crate::i18n::tr("My project"));
        assert_eq!(super::file_name("  "), plain);
        assert_eq!(super::file_name(crate::i18n::tr("Ulagret prosjekt")), plain);
    }
    #[test]
    fn visu_design_roundtrips_in_project_schema_ten() {
        use plc_studio::visu_design::{Design, Canvas, Kind, Preset, Widget};
        let mut studio = Studio::new();
        let preset = Preset::builtin(Kind::Trend);
        let design = Design {
            widgets: vec![Widget::new(preset.clone(), 0, Canvas::Standard)],
            palette: vec![preset],
            ..Default::default()
        };
        let mut info = crate::project_info::Information::new("Visu".into());
        info.visu = Some(design.clone());
        studio.project_info = Some(info);
        let project = studio.project_text().unwrap();
        assert!(project.contains("schema_version = 10"));
        let path = std::env::temp_dir().join(format!("procerion-visu-roundtrip-{}.procerion", std::process::id()));
        std::fs::write(&path, project).unwrap();
        let result = studio.prepare_project(&path);
        std::fs::remove_file(&path).unwrap();
        let info = result.unwrap().6.unwrap();
        assert_eq!(info.visu, None, "a schema 10 design is migrated");
        assert_eq!(info.visualizations.len(), 1);
        assert_eq!(info.visualizations[0].id, "visu");
        assert_eq!(info.visualizations[0].design, design);
    }

    #[test]
    fn several_visualizations_roundtrip_in_project_schema_eleven() {
        use plc_studio::visu_design::{Canvas, Design, Kind, Preset, Widget};
        let mut studio = Studio::new();
        let mut zone = Design::default();
        zone.set_canvas(Canvas::Portrait);
        zone.widgets.push(Widget::new(Preset::builtin(Kind::Gauge), 0, Canvas::Portrait));
        assert_eq!(studio.add_visualization("Teknikerrom", Design::default()), 0);
        assert_eq!(studio.add_visualization("Resepsjon", Design::default()), 1);
        assert_eq!(studio.add_visualization("Sone 1", zone.clone()), 2);
        assert_eq!(studio.active, Tab::Visu(2));
        let project = studio.project_text().unwrap();
        assert!(project.contains("schema_version = 11"));
        let path = std::env::temp_dir().join(format!("procerion-visus-{}.procerion", std::process::id()));
        std::fs::write(&path, &project).unwrap();
        let result = studio.prepare_project(&path);
        let downgraded = studio.prepare_project(&{
            std::fs::write(&path, project.replace("schema_version = 11", "schema_version = 10")).unwrap();
            path.clone()
        });
        std::fs::remove_file(&path).unwrap();
        let info = result.unwrap().6.unwrap();
        let ids: Vec<_> = info.visualizations.iter().map(|v| v.id.as_str()).collect();
        assert_eq!(ids, ["teknikerrom", "resepsjon", "sone-1"]);
        assert_eq!(info.visualizations[2].name, "Sone 1");
        assert_eq!(info.visualizations[2].design, zone);
        assert!(downgraded.is_err(), "visualizations require schema 11");

        studio.open(Tab::Visu(0));
        studio.remove_visualization(1);
        assert_eq!(studio.active, Tab::Visu(0));
        assert!(studio.tabs.contains(&Tab::Visu(1)), "Sone 1 moved to index 1");
        assert!(!studio.tabs.contains(&Tab::Visu(2)));
        assert_eq!(studio.visualization_list()[1].id, "sone-1");
    }

    #[test]
    fn the_cnc_setup_of_an_older_project_moves_to_the_cnc_tool_and_is_saved_there() {
        let mut studio = Studio::new();
        studio.project_info = Some(crate::project_info::Information::new("Shop".into()));
        let text = studio.project_text().unwrap().replacen("schema_version = 8", "schema_version = 9", 1)
            + "
[information.motion]
name = \"Workshop lathe\"
machine = \"lathe\"
";
        let path = std::env::temp_dir().join(format!("procerion-cnc-migration-{}.procerion", std::process::id()));
        std::fs::write(&path, &text).unwrap();
        let ((_, _, _, _, _, _, info), notes) = studio.prepare_project_with_notes(&path).unwrap();
        let info = info.unwrap();
        assert!(notes.moved);
        assert!(info.motion.is_none());
        let data = &info.tools["org.procerion.cnc/cnc"];
        assert_eq!(data.get("name").and_then(|v| v.as_str()), Some("Workshop lathe"));
        studio.project_info = Some(info);
        let saved = studio.project_text().unwrap();
        assert!(saved.contains("schema_version = 17"), "{saved}");
        assert!(saved.contains("[information.tools.\"org.procerion.cnc/cnc\"]"), "{saved}");
        assert!(!saved.contains("[information.motion]"));
        // A file that names tools with an older schema is refused.
        std::fs::write(&path, saved.replacen("schema_version = 17", "schema_version = 16", 1)).unwrap();
        assert!(studio.prepare_project(&path).err().unwrap().contains("schema 17"));
        std::fs::remove_file(&path).unwrap();
    }

    use super::*;
    #[test]
    fn integration_project_roundtrip_keeps_endpoints_isolated_and_blocks_program_build() {
        let mut studio=Studio::new();
        studio.runtimes=RuntimeCatalog::discover(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/packages"));
        let model=studio.runtimes.models().into_iter().find(|m|!m.package.programmable()).unwrap();
        for (name,ip) in [("Controller_A","192.168.10.51"),("Controller_B","192.168.10.50")] {
            studio.add_instance(add_device::DeviceSelection{name:name.into(),entry:model.clone()}).unwrap();
            studio.instances.last_mut().unwrap().runtime.set_endpoint(ip);
        }
        assert!(studio.configured_build_source().unwrap_err().contains("not supported"));
        assert!(!studio.current_runtime().can_build());
        assert!(studio.add_object(objects::Request{owner:Some(2),name:"Logic".into(),kind:objects::Kind::Program,language:objects::Language::St,return_type:"BOOL".into()}).is_err());
        let text=studio.project_text().unwrap();
        assert!(!text.lines().any(|l|l.starts_with("password =")));assert!(!text.contains("HMIPin"));
        let path=std::env::temp_dir().join(format!("integration-project-{}.procerion",std::process::id()));
        std::fs::write(&path,text).unwrap();
        let devices=studio.prepare_project(&path).unwrap().3;
        assert_eq!(devices[0].runtime.endpoint(),"192.168.10.51");
        assert_eq!(devices[1].runtime.endpoint(),"192.168.10.50");
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn an_obsolete_price_profile_is_ignored_on_open_and_dropped_on_save() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut studio = Studio::new();
        studio.runtimes = RuntimeCatalog::discover(&root.join("packages"));
        let template = crate::project_templates::Template::load(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/modbus-source/template.toml"),
        )
        .unwrap();
        let prepared = template
            .prepare(
                &crate::project_templates::Choices::defaults(&template.manifest),
                &studio.runtimes.models(),
            )
            .unwrap();
        studio.apply_project_template(prepared);
        let text = studio.project_text().unwrap();
        assert!(text.contains("schema_version = 5"));
        // A project saved before the price profile was removed.
        let mut old: toml::Value = toml::from_str(&text).unwrap();
        old["schema_version"] = toml::Value::Integer(7);
        old["devices"][0].as_table_mut().unwrap().insert(
            "price_profile".into(),
            toml::from_str::<toml::Value>(&format!(
                "path = 'C:/elsewhere/price.json'\nsha256 = '{}'\nvalues = [1, 2, 3]",
                "a".repeat(64)
            ))
            .unwrap(),
        );
        let path = std::env::temp_dir().join(format!(
            "procerion-obsolete-price-profile-{}.procerion",
            std::process::id()
        ));
        std::fs::write(&path, toml::to_string(&old).unwrap()).unwrap();
        let ((_, _, _, devices, _, _, _), notes) =
            studio.prepare_project_with_notes(&path).unwrap();
        assert_eq!(notes.obsolete, ["SourcePLC"]);
        assert!(!notes.changed);
        assert_eq!(
            devices[0].runtime.runtime_io,
            studio.instances[0].runtime.runtime_io
        );
        assert_eq!(devices[0].main, studio.source);
        assert!(studio.load_project(&path));
        assert!(studio.has_unsaved_changes());
        assert!(!studio.project_text().unwrap().contains("price_profile"));
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn template_project_reopens_without_the_template_files() {
        let mut studio = Studio::new();
        studio.runtimes =
            RuntimeCatalog::discover(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"));
        let template = crate::project_templates::Template::load(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/03-openplc/template.toml"),
        )
        .unwrap();
        let prepared = template
            .prepare(
                &crate::project_templates::Choices::defaults(&template.manifest),
                &studio.runtimes.models(),
            )
            .unwrap();
        studio.pending_new = true;
        studio.pending_template = Some(prepared);
        studio.finish_project_change();
        let path = std::env::temp_dir().join(format!(
            "procerion-template-reopen-{}.procerion",
            std::process::id()
        ));
        std::fs::write(&path, studio.project_text().unwrap()).unwrap();
        let (_, _, _, devices, objects, _, _) = studio.prepare_project(&path).unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(objects.len(), 2);
        assert_eq!(objects[0].owner, Some(devices[0].id));
        assert!(objects[1].source.contains("FUNCTION_BLOCK FB_PulseCounter"));
        assert!(devices[0].main.contains("Lamp := Enable"));
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn ladder_project_roundtrips_and_generates_real_diagram_source() {
        let mut studio = Studio::new();
        studio
            .add_object(objects::Request {
                owner: None,
                name: "Ladder".into(),
                kind: objects::Kind::Program,
                language: objects::Language::Ld,
                return_type: "BOOL".into(),
            })
            .unwrap();
        assert!(studio.active_is_program());
        assert!(studio
            .active_build_source()
            .unwrap()
            .contains("Lamp := ((Enable));"));
        studio.objects[0].ladder.rungs[0].coil = crate::ladder::Coil::Set;
        let text = studio.project_text().unwrap();
        let path =
            std::env::temp_dir().join(format!("ladder-roundtrip-{}.procerion", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let (_, _, _, _, objects, _, _) = studio.prepare_project(&path).unwrap();
        assert_eq!(objects[0].ladder, studio.objects[0].ladder);
        let _ = std::fs::remove_file(path);
    }
    /// An SFC program (Studio 0.999.125): created with a chart that builds, built through the
    /// active program, saved and opened again with the same chart.
    /// Studio 0.999.168: methods and properties belong to a function block or an interface, are
    /// named within it, follow it when it is renamed, go with it when it is deleted, and keep
    /// their parent in the project file.
    #[test]
    fn methods_and_properties_live_under_their_parent() {
        let mut studio = Studio::new();
        for (name, kind) in [("Motor", objects::Kind::FunctionBlock), ("I_Run", objects::Kind::Interface), ("Pump", objects::Kind::FunctionBlock)] {
            studio
                .add_object(objects::Request { owner: None, name: name.into(), kind, language: objects::Language::St, return_type: "BOOL".into() })
                .unwrap();
        }
        assert!(studio.objects[1].source.starts_with("INTERFACE I_Run"));
        let run = studio.add_member(None, "Motor", objects::Kind::Method, "Run", "INT").unwrap();
        studio.add_member(None, "Motor", objects::Kind::Property, "Speed", "REAL").unwrap();
        studio.add_member(None, "I_Run", objects::Kind::Method, "Run", "INT").unwrap();
        // The same method name in another block is fine; twice in one is not.
        studio.add_member(None, "Pump", objects::Kind::Method, "Run", "INT").unwrap();
        assert!(studio.add_member(None, "Motor", objects::Kind::Method, "run", "INT").is_err());
        assert!(studio.add_member(None, "Nothing", objects::Kind::Method, "Go", "INT").is_err());
        assert!(studio.objects[run].source.starts_with("METHOD PUBLIC Run : INT"));
        assert!(studio.objects[5].source.starts_with("METHOD Run : INT") && !studio.objects[5].source.contains("\nVAR\n"), "a prototype: {}", studio.objects[5].source);
        // A name for a top-level object may repeat a method's.
        assert!(studio.object_names(None).iter().all(|n| n != "Run" && n != "Speed"));
        // In the tree: each parent followed by its members.
        let order: Vec<_> = super::super::tree_order(&studio.objects, None).into_iter().map(|(i, depth)| (studio.objects[i].name.clone(), depth)).collect();
        let names: Vec<_> = order.iter().map(|(n, d)| format!("{n}{d}")).collect();
        assert_eq!(names, ["Motor0", "Run1", "Speed1", "I_Run0", "Run1", "Pump0", "Run1"]);
        // Saved and opened again.
        let text = studio.project_text().unwrap();
        assert!(text.contains("parent = \"Motor\""), "{text}");
        let path = std::env::temp_dir().join(format!("members-roundtrip-{}.procerion", std::process::id()));
        std::fs::write(&path, &text).unwrap();
        let (_, _, _, _, objects, _, _) = studio.prepare_project(&path).unwrap();
        assert_eq!(objects.iter().filter(|o| o.parent.as_deref() == Some("Motor")).count(), 2);
        assert_eq!(objects[run].kind, objects::Kind::Method);
        // A member without a parent is refused.
        std::fs::write(&path, text.replacen("parent = \"Motor\"\n", "", 1)).unwrap();
        assert!(studio.prepare_project(&path).is_err());
        let _ = std::fs::remove_file(path);
        // Renaming the method changes its declaration; renaming the block takes its members along.
        studio.act_on_object(run, Some("Start")).unwrap();
        assert!(studio.objects[run].source.starts_with("METHOD PUBLIC Start : INT"), "{}", studio.objects[run].source);
        // The interface: its name in IMPLEMENTS follows, and its method's parent.
        studio.objects[0].source = studio.objects[0].source.replacen("FUNCTION_BLOCK Motor", "FUNCTION_BLOCK Motor IMPLEMENTS I_Run", 1);
        studio.act_on_object(1, Some("I_Drive")).unwrap();
        assert!(studio.objects[0].source.contains("IMPLEMENTS I_Drive"), "{}", studio.objects[0].source);
        assert_eq!(studio.objects[5].parent.as_deref(), Some("I_Drive"));
        // Deleting the interface deletes its method, not Motor's or Pump's.
        studio.act_on_object(1, None).unwrap();
        let left: Vec<_> = studio.objects.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(left, ["Motor", "Pump", "Start", "Speed", "Run"]);
    }
    /// Studio 0.999.177: an interface takes a property (STruC++ 0.8.1), written as a prototype
    /// with GET and SET; OpenPLC builds are told it needs the Procerion runtime.
    #[test]
    fn an_interface_takes_a_property() {
        let mut studio = Studio::new();
        studio
            .add_object(objects::Request { owner: None, name: "I_Tank".into(), kind: objects::Kind::Interface, language: objects::Language::St, return_type: "BOOL".into() })
            .unwrap();
        assert_eq!(crate::source_bundle::interface_property(None, &studio.objects), None);
        let level = studio.add_member(None, "I_Tank", objects::Kind::Property, "Level", "REAL").unwrap();
        let source = &studio.objects[level].source;
        assert!(source.starts_with("PROPERTY Level : REAL\nGET\nEND_GET\nSET\nEND_SET\nEND_PROPERTY"), "{source}");
        assert_eq!(crate::source_bundle::interface_property(None, &studio.objects).as_deref(), Some("I_Tank.Level"));
        // Also when written in the interface's own text, but not in a comment.
        studio.objects.truncate(1);
        studio.objects[0].source = "INTERFACE I_Tank\n(* PROPERTY Old *)\nEND_INTERFACE\n".into();
        assert_eq!(crate::source_bundle::interface_property(None, &studio.objects), None);
        studio.objects[0].source = "INTERFACE I_Tank\nPROPERTY Volume : REAL\nGET\nEND_GET\nEND_PROPERTY\nEND_INTERFACE\n".into();
        assert_eq!(crate::source_bundle::interface_property(None, &studio.objects).as_deref(), Some("I_Tank.Volume"));
    }
    /// Studio 0.999.181: a class is its own object with methods and properties under it. They build
    /// before its END_CLASS (the rewrite makes the class a function block), a class that EXTENDS
    /// it follows a rename, the project file keeps the kind, and OpenPLC builds are told it needs
    /// the Procerion runtime (`first_class`).
    #[test]
    fn a_class_holds_methods_and_properties_and_builds_them_before_its_end() {
        let mut studio = Studio::new();
        for name in ["Shape", "Square"] {
            studio
                .add_object(objects::Request { owner: None, name: name.into(), kind: objects::Kind::Class, language: objects::Language::St, return_type: "BOOL".into() })
                .unwrap();
        }
        assert_eq!(studio.objects[0].source, "CLASS Shape\nVAR\nEND_VAR\n\nEND_CLASS\n");
        assert_eq!(crate::source_bundle::first_class(None, &studio.objects).as_deref(), Some("Shape"));
        studio.objects[1].source = "CLASS Square EXTENDS Shape\nVAR PUBLIC\n    Side : REAL;\nEND_VAR\nEND_CLASS\n".into();
        let area = studio.add_member(None, "Square", objects::Kind::Method, "Area", "REAL").unwrap();
        studio.objects[area].source = "METHOD PUBLIC Area : REAL\nArea := Side * Side;\nEND_METHOD\n".into();
        studio.add_member(None, "Square", objects::Kind::Property, "Width", "REAL").unwrap();
        assert!(super::super::tree_order(&studio.objects, None).iter().any(|(i, depth)| studio.objects[*i].name == "Width" && *depth == 1));
        let source = crate::source_bundle::assemble_entries(&[("Main".into(), None, "PROGRAM Main\nEND_PROGRAM\n".into())], None, &studio.objects);
        let at = |text: &str| source.find(text).unwrap_or_else(|| panic!("{text} in {source}"));
        assert!(at("Side : REAL;") < at("METHOD PUBLIC Area") && at("PROPERTY PUBLIC Width") < source.rfind("END_CLASS").unwrap(), "{source}");
        // Saved and opened again as a class.
        let text = studio.project_text().unwrap();
        let path = std::env::temp_dir().join(format!("class-roundtrip-{}.procerion", std::process::id()));
        std::fs::write(&path, &text).unwrap();
        let (_, _, _, _, objects, _, _) = studio.prepare_project(&path).unwrap();
        let _ = std::fs::remove_file(path);
        assert_eq!(objects[1].kind, objects::Kind::Class);
        assert_eq!(objects.iter().filter(|o| o.parent.as_deref() == Some("Square")).count(), 2);
        // A rename reaches EXTENDS in the other class and the members' parent.
        studio.act_on_object(0, Some("Figure")).unwrap();
        assert!(studio.objects[0].source.starts_with("CLASS Figure"), "{}", studio.objects[0].source);
        assert!(studio.objects[1].source.contains("EXTENDS Figure"), "{}", studio.objects[1].source);
        studio.act_on_object(1, Some("Box")).unwrap();
        assert_eq!(studio.objects[area].parent.as_deref(), Some("Box"));
        // A CLASS written in the text of another object counts too, not one in a comment.
        let mut texts = vec![objects::Object::new(None, "Lib".into(), objects::Kind::FunctionBlock, objects::Language::St, "BOOL")];
        texts[0].source = "(* CLASS Old *)\nFUNCTION_BLOCK Lib\nEND_FUNCTION_BLOCK\n".into();
        assert_eq!(crate::source_bundle::first_class(None, &texts), None);
        texts[0].source = "CLASS FINAL Counter\nEND_CLASS\n".into();
        assert_eq!(crate::source_bundle::first_class(None, &texts).as_deref(), Some("Counter"));
        assert_eq!(crate::source_bundle::first_union(None, &texts), None);
        texts[0].source = "TYPE Word32 :
UNION
    Bits : DWORD;
END_UNION
END_TYPE
".into();
        assert_eq!(crate::source_bundle::first_union(None, &texts).as_deref(), Some("Word32"));
    }
    /// Studio's own assembly of a class with method and property objects, built and run on the
    /// runtime: `cargo test project::tests::a_class_object_runs -- --ignored` (needs a release
    /// runtime, `PROCERION_COMPILER` for STruC++ 0.8.1 and `PROCERION_VCVARS`).
    #[test]
    #[ignore]
    fn a_class_object_runs_on_the_procerion_runtime() {
        let mut studio = Studio::new();
        studio
            .add_object(objects::Request { owner: None, name: "Square".into(), kind: objects::Kind::Class, language: objects::Language::St, return_type: "BOOL".into() })
            .unwrap();
        studio.objects[0].source = "CLASS Square\nVAR PUBLIC\n    Side : REAL;\nEND_VAR\nEND_CLASS\n".into();
        let area = studio.add_member(None, "Square", objects::Kind::Method, "Area", "REAL").unwrap();
        studio.objects[area].source = "METHOD PUBLIC Area : REAL\nArea := Side * Side;\nEND_METHOD\n".into();
        let width = studio.add_member(None, "Square", objects::Kind::Property, "Width", "REAL").unwrap();
        studio.objects[width].source = "PROPERTY PUBLIC Width : REAL\nGET\nWidth := Side;\nEND_GET\nSET\nSide := Width;\nEND_SET\nEND_PROPERTY\n".into();
        let main = "PROGRAM Main\nVAR\n    Q : Square;\n    Size, Back : REAL;\nEND_VAR\nQ.Width := 3.0;\nSize := Q.Area();\nBack := Q.Side;\nEND_PROGRAM\n";
        let source = crate::source_bundle::assemble_entries(&[("Main".into(), None, main.into())], None, &studio.objects);
        let values = crate::sfc::tests::run_native(&source, 2, "MAININSTANCE.SIZE,MAININSTANCE.BACK");
        // REAL comes as its bytes (little-endian): 9.0 and 3.0.
        assert_eq!(values["MAININSTANCE.SIZE"], serde_json::json!(9.0f32.to_le_bytes()), "{values}");
        assert_eq!(values["MAININSTANCE.BACK"], serde_json::json!(3.0f32.to_le_bytes()), "{values}");
    }
    #[test]
    fn an_sfc_program_builds_and_roundtrips() {
        let mut studio = Studio::new();
        studio
            .add_object(objects::Request {
                owner: None,
                name: "Sequence".into(),
                kind: objects::Kind::Program,
                language: objects::Language::Sfc,
                return_type: "BOOL".into(),
            })
            .unwrap();
        assert!(studio.active_is_program());
        let source = studio.active_build_source().unwrap();
        assert!(source.contains("PROGRAM Sequence"), "{source}");
        assert!(source.contains("ProcerionSfcFire1 := Init_X AND (Init_T >= T#1s);"));
        let step = studio.objects[0].sfc.add_step();
        studio.objects[0].sfc.add_transition(2, step);
        studio.objects[0].sfc.steps[2].actions.push(crate::sfc::Action {
            qualifier: crate::sfc::Qualifier::N,
            target: crate::sfc::Target::Variable("Lamp".into()),
            time_ms: 0,
        });
        let text = studio.project_text().unwrap();
        let path = std::env::temp_dir().join(format!("sfc-roundtrip-{}.procerion", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let (_, _, _, _, objects, _, _) = studio.prepare_project(&path).unwrap();
        assert_eq!(objects[0].language, objects::Language::Sfc);
        assert_eq!(objects[0].sfc, studio.objects[0].sfc);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn remote_io_topology_roundtrips_and_older_schema_cannot_silently_drop_it() {
        let mut studio = Studio::new();
        studio.runtimes =
            RuntimeCatalog::discover(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"));
        let entry = studio
            .runtimes
            .models()
            .into_iter()
            .find(|model| model.model.id == "openplc-v4")
            .unwrap();
        studio
            .add_instance(add_device::DeviceSelection {
                name: "TestPLC".into(),
                entry,
            })
            .unwrap();
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.modules.push(crate::io_topology::Module { submodule: String::new(), parameters: Vec::new(),
            slot: 1,
            model: "750-400".into(),
            version: "test".into(),
            source_hash: "a".repeat(64),
            channels: Vec::new(),
        });
        let mut channel = crate::io_mapping::Channel::new(1);
        channel.target = Some(crate::io_mapping::Target {
            source: "GVL".into(),
            scope: "GLOBAL".into(),
            instance: String::new(),
            path: "Enable".into(),
            datatype: crate::io_mapping::DataType::Bool,
            writable: true,
        });
        coupler.modules[0].channels.push(channel);
        studio.instances[0].remote_io.push(coupler.clone());
        let text = studio.project_text().unwrap();
        assert!(text.contains("schema_version = 4"));
        let path = std::env::temp_dir().join(format!(
            "procerion-remote-io-{}.procerion",
            std::process::id()
        ));
        std::fs::write(&path, &text).unwrap();
        let (_, _, _, devices, _, _, _) = studio.prepare_project(&path).unwrap();
        assert_eq!(devices[0].remote_io, vec![coupler]);
        // The scope's event filter goes with the PLC (0.999.147), written only when set.
        assert!(!text.contains("hidden_kinds"));
        studio.instances[0].runtime.scope.set_view(Some(crate::scope::ScopeView { hidden_kinds: ["write".to_owned()].into(), ..Default::default() }));
        let filtered = studio.project_text().unwrap();
        assert!(filtered.contains("hidden_kinds = [\"write\"]"), "{filtered}");
        std::fs::write(&path, &filtered).unwrap();
        let (_, _, _, devices, _, _, _) = studio.prepare_project(&path).unwrap();
        assert_eq!(devices[0].runtime.scope.view(), studio.instances[0].runtime.scope.view());
        studio.instances[0].runtime.scope.set_view(None);
        std::fs::write(&path, &text).unwrap();
        std::fs::write(
            &path,
            text.replace("schema_version = 4", "schema_version = 2"),
        )
        .unwrap();
        assert!(studio.prepare_project(&path).is_err());
        studio.instances[0].runtime.runtime_io = Some(crate::runtime_io::tests::config());
        let configured = studio.project_text().unwrap();
        assert!(configured.contains("schema_version = 5"));
        std::fs::write(&path, &configured).unwrap();
        let (_, _, _, devices, _, _, _) = studio.prepare_project(&path).unwrap();
        assert_eq!(
            devices[0].runtime.runtime_io,
            studio.instances[0].runtime.runtime_io
        );
        std::fs::write(
            &path,
            configured.replace("schema_version = 5", "schema_version = 4"),
        )
        .unwrap();
        assert!(studio.prepare_project(&path).is_err());
        let duplicate = studio.instances[0].remote_io[0].modules[0].clone();
        studio.instances[0].remote_io[0].modules.push(duplicate);
        assert!(studio.project_text().is_err());
    }
    #[test]
    #[ignore = "read-only saved Blink verification; requires PROCERION_TEST_ROOT and PROCERION_BLINK"]
    fn saved_blink_runtime_io_loads_and_matches_source() {
        let root = std::path::PathBuf::from(std::env::var("PROCERION_TEST_ROOT").unwrap());
        let path = std::path::PathBuf::from(std::env::var("PROCERION_BLINK").unwrap());
        let mut studio = Studio::new();
        studio.runtimes = RuntimeCatalog::discover(&root.join("packages"));
        let (_, _, _, devices, _, _, _) = studio.prepare_project(&path).unwrap();
        let config = devices[0].runtime.runtime_io.as_ref().unwrap();
        assert!(config.enabled);
        config.validate_source(&devices[0].main).unwrap();
    }
    #[test]
    #[ignore = "explicit requested Blink migration; requires PROCERION_BLINK and local repository"]
    fn apply_requested_wago_topology_to_blink_with_backup() {
        let root = std::path::PathBuf::from(std::env::var("PROCERION_TEST_ROOT").unwrap());
        let path = std::path::PathBuf::from(std::env::var("PROCERION_BLINK").unwrap());
        assert_eq!(path.file_name().unwrap(), "Blink.procerion");
        let original = std::fs::read(&path).unwrap();
        let mut studio = Studio::new();
        studio.runtimes = RuntimeCatalog::discover(&root.join("packages"));
        studio.prepare_project(&path).unwrap();
        studio.load_project(&path);
        let before = studio.project_text().unwrap();
        let repository =
            plc_catalog::device_library::Repository::open(root.join(".studio/device-library"))
                .unwrap();
        let index = studio
            .instances
            .iter()
            .position(|device| device.entry.package.id == "org.procerion.openplc")
            .unwrap();
        assert!(
            studio.instances[index].remote_io.is_empty(),
            "Do not replace existing topology"
        );
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.name = "WAGO_750_362".into();
        for (slot, model) in [
            "750-400", "750-400", "750-508", "750-508", "750-507", "750-508", "750-504", "750-466",
            "750-466", "750-466",
        ]
        .iter()
        .enumerate()
        {
            let name = if *model == "750-466" {
                "750-466#04"
            } else {
                model
            };
            let entry = repository
                .entries
                .iter()
                .find(|entry| {
                    entry.device.name == *name
                        && entry
                            .origins
                            .iter()
                            .any(|origin| origin.contains("2.0.9.3.package"))
                })
                .unwrap();
            coupler.modules.push(crate::io_topology::Module { submodule: String::new(), parameters: Vec::new(),
                slot: slot as u16 + 1,
                model: model.to_string(),
                version: entry.device.version.clone(),
                source_hash: entry.source_hash.clone(),
                channels: Vec::new(),
            });
        }
        studio.instances[index].remote_io.push(coupler);
        let text = studio.project_text().unwrap();
        let mut after: toml::Value = toml::from_str(&text).unwrap();
        for device in after["devices"].as_array_mut().unwrap() {
            device.as_table_mut().unwrap().remove("remote_io");
        }
        assert_eq!(
            after,
            toml::from_str::<toml::Value>(&before).unwrap(),
            "Existing project data must be unchanged"
        );
        let backup = path.with_file_name(format!(
            "Blink.before-remote-io-{}.procerion",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&backup)
            .unwrap();
        std::io::Write::write_all(&mut file, &original).unwrap();
        crate::project_backup::write(&path, &text).unwrap();
        let (_, _, _, devices, _, _, _) = studio.prepare_project(&path).unwrap();
        assert_eq!(devices[index].remote_io[0].modules.len(), 10);
        assert_eq!(std::fs::read(&backup).unwrap(), original);
        println!(
            "Blink topology saved; original preserved at {}",
            backup.display()
        );
    }
    #[test]
    fn unsaved_detection_tracks_edits_and_reverts() {
        let mut studio = Studio::new();
        studio.saved_project = studio.project_text().unwrap();
        assert!(!studio.has_unsaved_changes());
        let saved = studio.source.clone();
        studio.source.push_str("\n(* changed *)");
        assert!(studio.has_unsaved_changes());
        studio.source = saved;
        assert!(!studio.has_unsaved_changes());
        studio.pending_new = true;
        studio.wago_scanners.entry((1, 1)).or_default();
        studio.channel_reads.entry((1, 1, 1)).or_default();
        studio.io_address_history.entry((1, 1, 1)).or_default();
        studio.io_module_selection.insert((1, 1), 1);
        studio.finish_project_change();
        assert!(studio.wago_scanners.is_empty());
        assert!(studio.channel_reads.is_empty());
        assert!(studio.io_address_history.is_empty());
        assert!(studio.io_module_selection.is_empty());
        assert!(!studio.has_unsaved_changes());
    }
    #[test]
    fn separate_main_sources_roundtrip_and_legacy_migration_preserve_content() {
        let mut studio = Studio::new();
        studio.runtimes =
            RuntimeCatalog::discover(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"));
        let entry = studio
            .runtimes
            .models()
            .into_iter()
            .find(|model| model.model.id == "openplc-v4")
            .unwrap();
        studio.source = "PROGRAM Local END_PROGRAM".into();
        for name in ["PLC_A", "PLC_B"] {
            studio
                .add_instance(add_device::DeviceSelection {
                    name: name.into(),
                    entry: entry.clone(),
                })
                .unwrap();
            studio.source = format!("PROGRAM {name} END_PROGRAM");
        }
        // As in projects from before the first PLC took it over (0.999.380).
        studio.local_main = "PROGRAM Local END_PROGRAM".into();
        studio.instances[0].runtime.task.interval_ms = 50;
        studio.instances[1].runtime.task.interval_ms = 250;
        studio.select_device(Some(1));
        // Outside an editor the build uses the selected device's Main.
        assert!(studio.active_build_source().unwrap().contains("PROGRAM PLC_A"));
        studio.active = Tab::Main;
        let first_build = studio.active_build_source().unwrap();
        assert!(first_build.contains("PROGRAM PLC_A"));
        assert!(!first_build.contains("PROGRAM PLC_B"));
        assert_eq!(studio.source, "PROGRAM PLC_A END_PROGRAM");
        studio.editor.definition_request = Some(3);
        studio.select_device(Some(2));
        assert!(studio.editor.definition_request.is_none());
        assert_eq!(studio.source, "PROGRAM PLC_B END_PROGRAM");
        studio.select_device(Some(1));
        assert_eq!(studio.editor.definition_request, Some(3));
        let text = studio.project_text().unwrap();
        studio.select_device(Some(2));
        assert_eq!(studio.project_text().unwrap(), text);
        let path = std::env::temp_dir().join(format!(
            "procerion-main-isolation-{}.procerion",
            std::process::id()
        ));
        std::fs::write(&path, &text).unwrap();
        let (local, _, _, devices, _, _, _) = studio.prepare_project(&path).unwrap();
        assert_eq!(local, "PROGRAM Local END_PROGRAM");
        assert_eq!(devices[0].main, "PROGRAM PLC_A END_PROGRAM");
        assert_eq!(devices[1].main, "PROGRAM PLC_B END_PROGRAM");
        assert_eq!(devices[0].runtime.task.interval_ms, 50);
        assert_eq!(devices[1].runtime.task.interval_ms, 250);
        let mut incomplete: toml::Value = toml::from_str(&text).unwrap();
        incomplete["devices"].as_array_mut().unwrap()[0]
            .as_table_mut()
            .unwrap()
            .remove("main");
        std::fs::write(&path, toml::to_string(&incomplete).unwrap()).unwrap();
        assert!(studio.prepare_project(&path).is_err());
        assert_eq!(studio.source, "PROGRAM PLC_B END_PROGRAM");
        studio.select_device(Some(999));
        assert_eq!(studio.active_device, Some(2));
        let mut legacy: toml::Value = toml::from_str(&text).unwrap();
        legacy["schema_version"] = toml::Value::Integer(1);
        for device in legacy["devices"].as_array_mut().unwrap() {
            device.as_table_mut().unwrap().remove("main");
        }
        let old_text = toml::to_string(&legacy).unwrap();
        std::fs::write(&path, &old_text).unwrap();
        let (_, _, _, devices, _, _, _) = studio.prepare_project(&path).unwrap();
        assert!(devices.iter().all(|device| device.main == local));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old_text);
        studio.load_project(&path);
        assert_eq!(studio.source, local);
        assert_eq!(studio.main_source(None), local);
        assert!(!studio.has_unsaved_changes());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn removing_device_preserves_other_main_and_remaps_tabs_for_roundtrip() {
        let mut studio = Studio::new();
        studio.runtimes =
            RuntimeCatalog::discover(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"));
        let entry = studio
            .runtimes
            .models()
            .into_iter()
            .find(|model| model.model.id == "openplc-v4")
            .unwrap();
        let local = studio.source.clone();
        for name in ["PLC_A", "PLC_B"] {
            studio
                .add_instance(add_device::DeviceSelection {
                    name: name.into(),
                    entry: entry.clone(),
                })
                .unwrap();
            studio.source = format!("PROGRAM {name} END_PROGRAM");
        }
        studio.local_main = local.clone();
        studio.objects = vec![
            objects::Object::new(
                Some(1),
                "Removed".into(),
                objects::Kind::Program,
                objects::Language::St,
                "BOOL",
            ),
            objects::Object::new(
                Some(2),
                "Kept".into(),
                objects::Kind::Program,
                objects::Language::St,
                "BOOL",
            ),
        ];
        studio.open(Tab::Object(0));
        studio.open(Tab::Object(1));
        studio.saved_project = studio.project_text().unwrap();
        let built = studio.active_build_source().unwrap();
        studio.instances[1]
            .runtime
            .set_build_snapshot_for_test(built);
        studio.instances[0].runtime.set_busy_for_test(true);
        studio.remove_device(1);
        assert_eq!(studio.instances.len(), 2);
        for device in &mut studio.instances {
            device.runtime.set_busy_for_test(false);
        }
        studio.remove_device(1);
        assert_eq!(studio.instances.len(), 1);
        assert_eq!(studio.active_device, Some(2));
        assert_eq!(studio.source, "PROGRAM PLC_B END_PROGRAM");
        assert_eq!(studio.main_source(None), local);
        assert_eq!(studio.active, Tab::Object(0));
        assert!(!studio.tabs.contains(&Tab::Object(1)));
        assert_eq!(studio.objects[0].name, "Kept");
        assert!(studio.has_unsaved_changes());
        let text = studio.project_text().unwrap();
        let path = std::env::temp_dir().join(format!(
            "procerion-remove-device-{}.procerion",
            std::process::id()
        ));
        std::fs::write(&path, &text).unwrap();
        let (_, _, _, devices, objects, _, _) = studio.prepare_project(&path).unwrap();
        assert_eq!(devices[0].id, 2);
        assert_eq!(devices[0].main, "PROGRAM PLC_B END_PROGRAM");
        assert_eq!(objects[0].owner, Some(2));
        studio.remove_device(2);
        assert!(studio.instances.is_empty());
        assert!(studio.objects.is_empty());
        assert_eq!(studio.active_device, None);
        assert_eq!(studio.source, local);
        assert_eq!(studio.active, Tab::Main);
        assert!(studio.tabs.contains(&Tab::Main));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn old_projects_default_task_and_invalid_settings_are_rejected() {
        let studio = Studio::new();
        let mut project: Project = toml::from_str(&studio.project_text().unwrap()).unwrap();
        project.task.interval_ms = 0;
        let path =
            std::env::temp_dir().join(format!("procerion-task-{}.procerion", std::process::id()));
        std::fs::write(&path, toml::to_string(&project).unwrap()).unwrap();
        assert!(studio
            .prepare_project(&path)
            .err()
            .unwrap()
            .contains("Task interval"));
        let mut value: toml::Value = toml::from_str(&studio.project_text().unwrap()).unwrap();
        value.as_table_mut().unwrap().remove("task");
        std::fs::write(&path, toml::to_string(&value).unwrap()).unwrap();
        assert_eq!(
            studio.prepare_project(&path).unwrap().5,
            crate::task::Settings::default()
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_referenced_ca_certificate_is_embedded_on_open_and_travels_with_the_project() {
        const PEM: &str =
            "-----BEGIN CERTIFICATE-----\nZm9vYmFy\n-----END CERTIFICATE-----\n";
        let root = std::env::temp_dir().join(format!("procerion-ca-project-{}", std::process::id()));
        let first = root.join("first");
        let second = root.join("second");
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        std::fs::write(first.join("plc.pem"), PEM).unwrap();

        let mut old = Studio::new();
        old.runtime.restore_settings(&profiles::Profile {
            name: "PLC".into(),
            ca_path: "plc.pem".into(),
            ..Default::default()
        });
        let text = old.project_text().unwrap();
        assert!(!text.contains("schema_version = 12"), "a path alone keeps the old schema");
        let path = first.join("Anlegg.procerion");
        std::fs::write(&path, text).unwrap();

        let mut studio = Studio::new();
        assert!(studio.load_project(&path));
        assert_eq!(studio.runtime.project_settings().ca_pem, PEM);
        assert!(studio.has_unsaved_changes(), "embedding must be saved");
        let saved = studio.project_text().unwrap();
        assert!(saved.contains("schema_version = 12"));
        assert!(!saved.contains("plc.pem"));

        // Sent to a colleague: another folder, and the certificate file is gone.
        let moved = second.join("Anlegg.procerion");
        std::fs::write(&moved, &saved).unwrap();
        std::fs::remove_file(first.join("plc.pem")).unwrap();
        let mut colleague = Studio::new();
        assert!(colleague.load_project(&moved));
        assert_eq!(colleague.runtime.project_settings().ca_pem, PEM);
        assert!(!colleague.has_unsaved_changes());

        // An old project whose certificate is missing keeps the path and says so.
        assert!(colleague.load_project(&path));
        assert_eq!(colleague.runtime.project_settings().ca_path, "plc.pem");
        assert!(colleague.project_message.contains("plc.pem"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn new_project_clears_editor_and_project_identity() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM Old END_PROGRAM".into();
        studio.project_path = Some("old.procerion".into());
        studio.pending_new = true;
        studio.finish_project_change();
        assert!(studio.source.is_empty());
        assert!(studio.objects.is_empty());
        assert!(studio.instances.is_empty());
        assert!(studio.project_path.is_none());
        assert!(studio.runtime.snapshot.is_none());
        assert!(!studio.pending_new);
    }
    #[test]
    fn project_roundtrip_preserves_devices_sources_and_networks() {
        let mut studio = Studio::new();
        studio.runtimes =
            RuntimeCatalog::discover(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"));
        let entry = studio
            .runtimes
            .models()
            .into_iter()
            .find(|m| m.model.id == "openplc-v4")
            .unwrap();
        studio
            .add_instance(add_device::DeviceSelection {
                name: "Lab".into(),
                entry,
            })
            .unwrap();
        studio
            .add_object(objects::Request {
                owner: Some(1),
                name: "Logic".into(),
                kind: objects::Kind::Program,
                language: objects::Language::Fbd,
                return_type: "BOOL".into(),
            })
            .unwrap();
        studio.objects[0].fbd.document = networks::Document::demo();
        studio.source.push_str("\n(* saved text *)\n");
        studio.runtime.task.interval_ms = 250;
        studio.runtime.task.instance = "MainCycle".into();
        studio.runtime.task.name = "RootTask".into();
        studio.runtime.task.program = Some("@main".into());
        studio.instances[0].runtime.task.interval_ms = 500;
        studio.instances[0].runtime.task.instance = "LabCycle".into();
        studio.instances[0].runtime.task.name = "LabTask".into();
        studio.instances[0].runtime.task.program = Some("Logic".into());
        let calls = vec![
            task::Call {
                program: "Logic".into(),
                instance: "First".into(),
            },
            task::Call {
                program: "Logic".into(),
                instance: "Second".into(),
            },
        ];
        studio.instances[0].runtime.task.set_calls(calls.clone());
        let text = studio.project_text().unwrap();
        assert!(!text
            .lines()
            .any(|l| l.starts_with("password =") || l.starts_with("token =")));
        let path = std::env::temp_dir().join(format!(
            "procerion-roundtrip-{}.procerion",
            std::process::id()
        ));
        std::fs::write(&path, &text).unwrap();
        let (source, _, _, devices, objects, task, _) = studio.prepare_project(&path).unwrap();
        assert_eq!(task.interval_ms, 250);
        assert_eq!(task.instance, "MainCycle");
        assert_eq!(task.name, "RootTask");
        assert_eq!(devices[0].runtime.task.name, "LabTask");
        assert_eq!(devices[0].runtime.task.instance, "LabCycle");
        assert_eq!(task.program.as_deref(), Some("@main"));
        assert_eq!(devices[0].runtime.task.entries(), calls);
        assert_eq!(devices[0].runtime.task.interval_ms, 500);
        assert_eq!(source, studio.main_source(None));
        assert_eq!(devices[0].main, studio.source);
        assert_eq!(devices[0].name, "Lab");
        assert_eq!(
            toml::to_string(&objects[0].fbd.document).unwrap(),
            toml::to_string(&studio.objects[0].fbd.document).unwrap()
        );
        let invalid = text.replacen("schema_version = 4", "schema_version = 99", 1);
        std::fs::write(&path, invalid).unwrap();
        assert!(studio.prepare_project(&path).is_err());
        assert_eq!(studio.instances[0].name, "Lab");
        std::fs::remove_file(path).unwrap();
    }
}
/// A project as it is restored into the Studio.
/// How a project file is opened.
enum Opened<'a> {
    File,
    /// A template, as a new and unsaved project with this name.
    Template(&'a str),
    /// Another content for the project that is open.
    Change,
}
pub(super) type Prepared = (
    String,
    Dialect,
    profiles::Profile,
    Vec<add_device::ProjectDevice>,
    Vec<objects::Object>,
    crate::task::Settings,
    Option<crate::project_info::Information>,
);
/// What happened to referenced files while a project was loaded.
#[derive(Default)]
pub(super) struct LoadNotes {
    /// Something was embedded, so the project differs from its file until it is saved.
    pub changed: bool,
    /// References that could not be embedded; they stay in the project unchanged.
    pub problems: Vec<String>,
    /// Devices that still name a price profile, which Studio no longer has.
    /// Saving leaves it out.
    pub obsolete: Vec<String>,
    /// The CNC setup of an older project became the CNC tool's data (Studio 0.999.321).
    pub moved: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    schema_version: u32,
    main: String,
    dialect: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    information: Option<crate::project_info::Information>,
    #[serde(default)]
    task: crate::task::Settings,
    connection: profiles::Profile,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    devices: Vec<Device>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    objects: Vec<Object>,
}
#[derive(Serialize, Deserialize)]
struct Device {
    #[serde(default)]
    main: Option<String>,
    id: u64,
    name: String,
    package: String,
    model: String,
    /// Builds measure the time of each POU (Studio 0.999.335); a value, so before the tables.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    profile: bool,
    /// Builds carry the debugger (Studio 0.999.336); a value, so before the tables.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    debug: bool,
    /// The Watch list (Studio 0.999.370); values, so before the tables.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    watch: Vec<String>,
    #[serde(default)]
    task: crate::task::Settings,
    connection: profiles::Profile,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    remote_io: Vec<crate::io_topology::Coupler>,
    /// The controller's own K-bus modules (schema 15).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    local_io: Option<crate::device_view::LocalRack>,
    /// The last import of an electrical design (Studio 0.999.349).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    design: Option<crate::electrical_plan::Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    runtime_io: Option<crate::runtime_io::Config>,
    /// KNX via the signal bus (schema 14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    knx: Option<crate::knx_setup::Config>,
    /// The HMI gateway on the PLC (Procerion runtime v0.17.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plc_hmi: Option<crate::plc_hmi::Settings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plc_opcua: Option<crate::plc_opcua::Settings>,
    /// The PLC services: Modbus server, status page, Modbus RTU (Studio 0.999.126).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plc_services: Option<crate::plc_services::Settings>,
    /// The black box on the PLC (Studio 0.999.136, runtime v0.27.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    blackbox: Option<plc_runtime_client::blackbox::BlackBoxConfig>,
    /// The scope's event filter (Studio 0.999.147).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scope: Option<crate::scope::ScopeView>,
    /// The trace objects: scope setups kept with the PLC (Studio 0.999.192).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    traces: Vec<crate::scope_trace::Trace>,
    /// The scope's views of one's own, with their analyses (Studio 0.999.357).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    scope_views: Vec<crate::scope_views::View>,
    /// The scope's measuring instruments (Studio 0.999.371).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    instruments: Vec<crate::scope::InstrumentConfig>,
    /// Sensors against a reference and the airflow per valve (Studio 0.999.373).
    #[serde(default, skip_serializing_if = "crate::commissioning::Plan::is_default")]
    commissioning: crate::commissioning::Plan,
    /// What the HMI gateway on the PLC may reach (Studio 0.999.193).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    symbols: Option<crate::symbol_config::Settings>,
    /// The recipe definitions (Studio 0.999.194).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    recipes: Vec<crate::recipes::Definition>,
    /// The alarm configuration (Studio 0.999.195).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    alarms: Option<crate::alarm_config::Settings>,
    /// The data sources the PLC fetches (Studio 0.999.249).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    data_sources: Option<crate::data_sources::Settings>,
    /// The setups of extensions that run on the PLC (Studio 0.999.294).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    extensions: Vec<crate::extension_setup::Use>,
    /// Price profile from projects before 0.979.0. Read so that such projects
    /// still open, never written.
    #[serde(default, skip_serializing)]
    price_profile: Option<toml::Value>,
}
#[derive(Serialize, Deserialize)]
struct Object {
    owner: Option<u64>,
    name: String,
    kind: objects::Kind,
    /// The function block or interface of a method or property (Studio 0.999.168); a plain
    /// value, so before the tables.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent: Option<String>,
    language: objects::Language,
    source: String,
    declarations: String,
    fbd: networks::Document,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ladder: Option<crate::ladder::Document>,
    /// SFC programs (Studio 0.999.125).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sfc: Option<crate::sfc::Chart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    library: Option<crate::library_repository::Lock>,
}
/// A file name of the project's name, without the characters a file name cannot have.
fn file_name(project: &str) -> String {
    let name: String = project
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '-' } else { c })
        .collect();
    let name = name.trim().trim_end_matches('.').trim();
    let name = if name.is_empty() || name == crate::i18n::tr("Ulagret prosjekt") {
        crate::i18n::tr("My project")
    } else {
        name
    };
    format!("{name}.procerion")
}

impl Studio {
    pub(super) fn has_unsaved_changes(&self) -> bool {
        if self.project_path.is_none()
            && self.project_info.is_none()
            && self.source.is_empty()
            && self.instances.is_empty()
            && self.objects.is_empty()
            && self.runtime.task == crate::task::Settings::default()
        {
            return false;
        }
        self.project_text()
            .map(|text| text != self.saved_project)
            .unwrap_or(true)
    }
    pub(super) fn exit_dialog(&mut self, ctx: &egui::Context) {
        if !self.pending_exit {
            return;
        }
        if !self.has_unsaved_changes() {
            self.exit_approved = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        egui::Window::new(crate::i18n::tr("Ulagrede endringer")).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center())
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(crate::i18n::tr(
                    "Lagre før du avslutter? PLC-programmet fortsetter å kjøre.",
                ));
                crate::page::dialog_buttons(ui, |ui| {
                    if crate::page::primary(ui, true, crate::i18n::tr("Lagre og avslutt")).clicked()
                        && self.save_project(false)
                    {
                        self.exit_approved = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if ui.button(crate::i18n::tr("Avslutt uten å lagre")).clicked() {
                        self.exit_approved = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if ui.button(crate::i18n::tr("Avbryt")).clicked() {
                        self.pending_exit = false;
                    }
                });
            });
    }
    pub(super) fn project_name(&self) -> String {
        if let Some(info) = &self.project_info {
            if !info.name.trim().is_empty() {
                return info.name.clone();
            }
        }
        self.project_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| crate::i18n::tr("Ulagret prosjekt").into())
    }
    pub(super) fn project_text(&self) -> Result<String, String> {
        for device in &self.instances {
            crate::io_topology::validate(&device.remote_io)?;
            if let Some(config) = &device.runtime.runtime_io {
                config.validate()?;
            }
        }
        for object in &self.objects {
            if let Some(lock) = &object.library {
                lock.validate(&object.source)?;
            }
            if object.language == objects::Language::Ld {
                object.ladder.validate()?;
            }
        }
        if let Some(info) = &self.project_info {
            info.validate()?;
        }
        let embedded_files = self.project_info.as_ref().is_some_and(|info| {
            info.documents.iter().any(|document| document.file.is_some())
        });
        let embedded_ca = !self.runtime.project_settings().ca_pem.is_empty()
            || self
                .instances
                .iter()
                .any(|device| !device.runtime.project_settings().ca_pem.is_empty());
        let project = Project {
            information: self.project_info.clone(),
            schema_version: if self.project_info.as_ref().is_some_and(|i| !i.tools.is_empty()) {17} else if self.instances.iter().any(|d| d.remote_io.iter().any(|c| c.input_offset != 0 || c.output_offset != 0)) {16} else if self.instances.iter().any(|d| d.local_io.is_some()) {15} else if self.instances.iter().any(|d| d.runtime.knx.is_some()) {14} else if embedded_files {13} else if embedded_ca {12} else if self.project_info.as_ref().is_some_and(|i| !i.visualizations.is_empty()) {11} else if self.project_info.as_ref().is_some_and(|i|i.visu.is_some()) {10} else if self.project_info.is_some() {
                8
            } else if self.objects.iter().any(|object| object.library.is_some()) {
                6
            } else if self
                .instances
                .iter()
                .any(|device| device.runtime.runtime_io.is_some())
            {
                5
            } else {
                4
            },
            task: self.runtime.task.clone(),
            main: self.main_source(None).to_owned(),
            dialect: if self.dialect == Dialect::Portable {
                "portable"
            } else {
                "codesys"
            }
            .into(),
            connection: self.runtime.project_settings(),
            devices: self
                .instances
                .iter()
                .map(|d| Device {
                    main: Some(self.main_source(Some(d.id)).to_owned()),
                    task: d.runtime.task.clone(),
                    id: d.id,
                    name: d.name.clone(),
                    package: d.entry.package.id.clone(),
                    model: d.entry.model.id.clone(),
                    connection: d.runtime.project_settings(),
                    remote_io: d.remote_io.clone(),
                    local_io: d.local_io.clone(),
                    design: d.design.clone(),
                    runtime_io: d.runtime.runtime_io.clone(),
                    knx: d.runtime.knx.clone(),
                    plc_hmi: d.runtime.plc_hmi.clone(),
                    plc_opcua: d.runtime.plc_opcua.clone(),
                    profile: d.runtime.profile,
                    debug: d.runtime.debug.on,
                    watch: d.runtime.watch_list(),
                    plc_services: d.runtime.plc_services.clone(),
                    blackbox: d.runtime.scope.black_box.clone(),
                    scope: d.runtime.scope.view(),
                    traces: d.runtime.scope.traces.clone(),
                    scope_views: d.runtime.scope.boards.views.clone(),
                    instruments: d.runtime.scope.instruments.configs(),
                    commissioning: d.runtime.scope.commissioning.plan.clone(),
                    symbols: d.runtime.symbols.clone(),
                    recipes: d.runtime.recipes.clone(),
                    alarms: d.runtime.alarms.clone(),
                    data_sources: d.runtime.data_sources.clone(),
                    extensions: d.runtime.extensions.clone(),
                    price_profile: None,
                })
                .collect(),
            objects: self
                .objects
                .iter()
                .map(|o| Object {
                    owner: o.owner,
                    name: o.name.clone(),
                    kind: o.kind,
                    parent: o.parent.clone(),
                    language: o.language,
                    source: o.source.clone(),
                    library: o.library.clone(),
                    declarations: o.declarations.clone(),
                    fbd: o.fbd.document.clone(),
                    ladder: (o.language == objects::Language::Ld).then(|| o.ladder.clone()),
                    sfc: (o.language == objects::Language::Sfc).then(|| o.sfc.clone()),
                })
                .collect(),
        };
        toml::to_string(&project).map_err(|e| e.to_string())
    }
    /// The file name the save dialog starts with: the file's own, else the project's name.
    fn suggested_file_name(&self) -> String {
        if let Some(name) = self.project_path.as_ref().and_then(|p| p.file_name()).and_then(|n| n.to_str()) {
            return name.to_owned();
        }
        file_name(self.project_info.as_ref().map(|info| info.name.as_str()).unwrap_or_default())
    }
    pub(super) fn save_project(&mut self, save_as: bool) -> bool {
        let path = if save_as || self.project_path.is_none() {
            rfd::FileDialog::new()
                .add_filter(crate::i18n::tr("Procerion project"), &["procerion"])
                .set_file_name(self.suggested_file_name())
                .save_file()
        } else {
            self.project_path.clone()
        };
        let Some(path) = path else {
            return false;
        };
        // A project named before it was saved ("Unsaved project") takes the name of its file.
        if let (Some(info), Some(stem)) = (self.project_info.as_mut(), path.file_stem()) {
            if info.name.trim() == crate::i18n::tr("Ulagret prosjekt") {
                info.name = stem.to_string_lossy().into_owned();
            }
        }
        self.relink_designs(&path);
        self.give_diagram_ids();
        let result = self.project_text().and_then(|text| {
            crate::project_backup::write(&path, &text)?;
            Ok(text)
        });
        match result {
            Ok(text) => {
                self.saved_project = text;
                self.project_message = crate::i18n::format("Saved: {}", &[&path.display().to_string()]);
                let exported = self.export_after_save(&path);
                self.project_message.push_str(&exported);
                self.watched.seen(&path);
                self.project_path = Some(path);
                if let Err(error) = crate::recent::remember(self.project_path.as_ref().unwrap()) {
                    self.project_message
                        .push_str(&format!(" · Recent history: {error}"));
                }
                true
            }
            Err(error) => {
                self.project_message = crate::i18n::format("Saving failed: {}", &[&error]);
                false
            }
        }
    }
    pub(super) fn choose_project(&mut self) {
        if self.instances.iter().any(|d| d.runtime.busy()) || self.runtime.busy() {
            self.project_message = crate::i18n::tr("Wait for the current runtime operation to finish.").into();
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(crate::i18n::tr("Procerion project"), &["procerion"])
            .pick_file()
        {
            self.pending_open = Some(path);
        }
    }
    pub(super) fn finish_project_change(&mut self) {
        self.task_picker_open = false;
        self.task_semantic = semantic::Client::default();
        self.device_semantic = semantic::Client::default();
        self.device_semantic_owner = None;
        self.task_auto_check = semantic::AutoCheck::default();
        self.task_navigation = task_view::Navigation::default();
        self.rename = None;
        self.object_dialog = None;
        self.symbol_search = symbol_search::Search::default();
        if self.pending_new {
            self.recovery.next_document();
            self.reset_io_sessions();
            self.pending_new = false;
            self.pending_open = None;
            self.picker = add_device::DevicePicker::default();
            self.object_picker = objects::Picker::default();
            self.main_epoch = self.main_epoch.wrapping_add(1);
            self.project_fbs = user_fb::Catalog::default();
            self.source.clear();
            self.local_main.clear();
            self.local_main_editor = editor::StEditor::default();
            self.main_owner = None;
            self.instances.clear();
            self.objects.clear();
            self.runtime = runtime::RuntimePanel::default();
            self.active_device = None;
            self.next_device_id = 1;
            self.tabs = vec![Tab::Main];
            self.active = Tab::Main;
            self.editor = editor::StEditor::default();
            self.project_path = None;
            self.assistant.project_opened();
            self.project_info = None;
            self.project_tools.close_all();
            self.engineering.close_all();
            self.settings_pages = Default::default();
            self.visu_designers.clear();
            self.visu_dialogs = Default::default();
            self.trace_dialogs = Default::default();
            self.saved_project.clear();
            self.project_message = crate::i18n::tr("New empty project.").into();
            self.start.visible = false;
            if let Some(prepared) = self.pending_template.take() {
                self.apply_project_template(prepared);
            }
        } else if let Some(path) = self.pending_open.take() {
            self.load_project(&path);
        }
    }
    pub(super) fn project_dialog(&mut self, ctx: &egui::Context) {
        if self.pending_open.is_none() && !self.pending_new {
            return;
        }
        egui::Window::new(crate::i18n::tr("Bytt prosjekt")).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center())
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                if let Some(template) = &self.pending_template {
                    ui.strong(crate::i18n::format("Create project from {}", &[&template.name]));
                    ui.separator();
                }
                let restoring = self.pending_open.as_ref().is_some_and(|p| p.extension().is_some_and(|e| e=="bak"));
                ui.label(crate::i18n::tr(
                    if restoring { "Gjenopprett forrige lagring? Ulagrede endringer forkastes. Prosjektfilen endres først når du lagrer." } else { "Lagre gjeldende prosjekt først? PLC-programmet fortsetter å kjøre." },
                ));
                crate::page::dialog_buttons(ui, |ui| {
                    if !restoring && crate::page::primary(ui, true, crate::i18n::tr("Lagre og fortsett")).clicked()
                        && self.save_project(false)
                    {
                        self.finish_project_change();
                    }
                    if ui
                        .button(crate::i18n::tr("Fortsett uten å lagre"))
                        .clicked()
                    {
                        self.finish_project_change();
                    }
                    if ui.button(crate::i18n::tr("Avbryt")).clicked() {
                        self.pending_open = None;
                        self.pending_new = false;
                        self.pending_template = None;
                    }
                });
            });
    }
    pub(super) fn load_project(&mut self, path: &Path) -> bool {
        self.open_project_file(path, Opened::File)
    }
    /// Another content for the project that is open (a proposal from the assistant): the project
    /// keeps its file and has unsaved changes.
    pub(super) fn take_in_project(&mut self, path: &Path) -> bool {
        self.open_project_file(path, Opened::Change)
    }
    /// Opens a template's project (Studio 0.999.207) as a new, unsaved project named `name`:
    /// no path, a project id of its own, not in the recent list.
    pub(super) fn load_template_project(&mut self, path: &Path, name: &str) -> bool {
        self.open_project_file(path, Opened::Template(name))
    }
    fn open_project_file(&mut self, path: &Path, how: Opened) -> bool {
        let recovery_origin = if matches!(how, Opened::Change) { None } else { match crate::project_recovery::origin(path) {
            Ok(origin) => origin,
            Err(error) => {
                self.project_message = crate::i18n::format("The project was not opened: {}", &[&error.to_string()]);
                return false;
            }
        } };
        match self.prepare_project_with_notes(path) {
            Ok(((source, dialect, connection, instances, objects, task, information), notes)) => {
                if !matches!(how, Opened::Change) {
                    self.recovery.next_document();
                }
                self.project_info = information;
                self.project_tools.close_all();
                self.engineering.close_all();
                self.settings_pages = Default::default();
                self.visu_designers.clear();
            self.visu_dialogs = Default::default();
            self.trace_dialogs = Default::default();
                self.reset_io_sessions();
                self.start.visible = false;
                self.task_picker_open = false;
                self.task_semantic = semantic::Client::default();
                self.device_semantic = semantic::Client::default();
                self.device_semantic_owner = None;
                self.task_auto_check = semantic::AutoCheck::default();
                self.task_navigation = task_view::Navigation::default();
                self.rename = None;
                self.object_dialog = None;
                self.symbol_search = symbol_search::Search::default();
                self.main_epoch = self.main_epoch.wrapping_add(1);
                self.project_fbs = user_fb::Catalog::default();
                self.source = source;
                self.local_main.clear();
                self.local_main_editor = editor::StEditor::default();
                self.main_owner = None;
                self.active_device = None;
                self.editor = editor::StEditor::default();
                self.dialect = dialect;
                self.instances = instances;
                self.objects = objects;
                self.runtime = runtime::RuntimePanel::default();
                if let Some(package) = self
                    .runtimes
                    .packages
                    .iter()
                    .find(|p| p.id == connection.adapter)
                {
                    self.runtime.select(package.clone());
                }
                self.runtime.restore_settings(&connection);
                self.runtime.task = task;
                self.next_device_id = self.instances.iter().map(|d| d.id).max().unwrap_or(0) + 1;
                self.select_device(self.instances.first().map(|d| d.id));
                self.tabs = vec![Tab::Main];
                self.active = Tab::Main;
                // The CNC operator preview is not opened by itself: it is in the project tree
                // (the user found it in the way every time a project opened).
                if matches!(how, Opened::Change) {
                    self.project_dirty = true;
                    self.dirty_checked = None;
                    return true;
                }
                let previous_save = crate::project_backup::original(path);
                self.project_path = if let Some(origin) = &recovery_origin {
                    origin.project.clone()
                } else {
                    Some(previous_save.clone().unwrap_or_else(|| path.to_owned()))
                };
                if let Opened::Template(name) = how {
                    self.project_path = None;
                    self.assistant.project_opened();
                    let info = self.project_info.get_or_insert_with(|| crate::project_info::Information::new(name.to_owned()));
                    let fresh = crate::project_info::Information::new(name.to_owned());
                    info.id = fresh.id;
                    self.saved_project.clear();
                    self.project_dirty = true;
                    self.dirty_checked = None;
                    self.project_message = crate::i18n::format("Created from template: {}. Use Save As to name and save the project.", &[name]);
                    return true;
                }
                self.assistant.project_opened();
                if let Some(original) = &self.project_path {
                    self.watched.seen(original);
                    let _ = crate::recent::remember(original);
                }
                self.saved_project = if recovery_origin.is_some() || previous_save.is_some() || notes.changed || notes.moved || !notes.obsolete.is_empty() {
                    self.project_path
                        .as_ref()
                        .and_then(|path| std::fs::read_to_string(path).ok())
                        .unwrap_or_default()
                } else {
                    self.project_text().unwrap_or_default()
                };
                self.project_message = if recovery_origin.is_some() {
                    "Recovery snapshot opened in memory. Review the contents, then Save or Save As. The original project was not changed.".into()
                } else if previous_save.is_some() {
                    "Previous save recovered in memory. Use Save to replace the project file."
                        .into()
                } else if notes.changed {
                    crate::i18n::format(
                        "Åpnet: {} · {}",
                        &[
                            &path.display().to_string(),
                            crate::i18n::tr("Filer prosjektet pekte til er lagt inn i prosjektet. Lagre for å beholde dem."),
                        ],
                    )
                } else {
                    crate::i18n::format("Åpnet: {}", &[&path.display().to_string()])
                };
                if !notes.problems.is_empty() {
                    self.project_message.push_str(&format!(
                        " · {} {}",
                        crate::i18n::tr("Ikke funnet:"),
                        notes.problems.join(" · ")
                    ));
                }
                if notes.moved {
                    self.project_message.push_str(&format!(
                        " · {}",
                        crate::i18n::tr("The CNC setup is now kept by the CNC tool (Tools in the project tree). Save to keep it there.")
                    ));
                }
                if !notes.obsolete.is_empty() {
                    self.project_message.push_str(&format!(
                        " · {} {}",
                        crate::i18n::tr("Prisprofilen finnes ikke lenger i Studio og fjernes når du lagrer:"),
                        notes.obsolete.join(", ")
                    ));
                }
                true
            }
            Err(error) => {
                self.project_message = crate::i18n::format("Prosjektet ble ikke åpnet: {}", &[&error.to_string()]);
                false
            }
        }
    }
    #[cfg(test)]
    pub(super) fn prepare_project(&self, path: &Path) -> Result<Prepared, String> {
        self.prepare_project_with_notes(path).map(|(prepared, _)| prepared)
    }
    /// Reads a project and embeds files it only referenced. The notes tell whether the
    /// project changed while loading and which references could not be embedded.
    pub(super) fn prepare_project_with_notes(
        &self,
        path: &Path,
    ) -> Result<(Prepared, LoadNotes), String> {
        let metadata = std::fs::metadata(path).map_err(|e| e.to_string())?;
        if metadata.len() > plc_studio::visu_project::MAX_PROJECT_BYTES {
            return Err("Prosjektfilen er for stor.".into());
        }
        let mut project: Project =
            toml::from_str(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        let mut notes = LoadNotes::default();
        let base = path.parent();
        for (owner, profile) in std::iter::once(("Main".to_owned(), &mut project.connection)).chain(
            project
                .devices
                .iter_mut()
                .map(|device| (device.name.clone(), &mut device.connection)),
        ) {
            match profile.embed_ca(base) {
                Ok(changed) => notes.changed |= changed,
                Err(error) => notes.problems.push(format!("{owner}: CA {error}")),
            }
        }
        notes.obsolete = project
            .devices
            .iter()
            .filter(|device| device.price_profile.is_some())
            .map(|device| device.name.clone())
            .collect();
        if let Some(info) = &mut project.information {
            use crate::project_info::{Document, MAX_DOCUMENTS_BYTES};
            let mut total: u64 = info.documents.iter().map(Document::embedded_size).sum();
            for document in &mut info.documents {
                if document.file.is_some() || document.path.trim().is_empty() {
                    continue;
                }
                let mut embedded = document.clone();
                match embedded.embed(Some(path)) {
                    Ok(size) if total + size <= MAX_DOCUMENTS_BYTES => {
                        total += size;
                        *document = embedded;
                        notes.changed = true;
                    }
                    Ok(_) => notes.problems.push(format!(
                        "document «{}»: the project's documents are full; kept as a reference",
                        document.title
                    )),
                    Err(error) => notes.problems.push(error),
                }
            }
        }
        if !(1..=plc_studio::visu_project::PROJECT_SCHEMA).contains(&project.schema_version)
            || project.devices.len() > 128
            || project.objects.len() > 2048
        {
            return Err("Ukjent skjema eller for stort prosjekt.".into());
        }
        if let Some(info) = &project.information {
            if info.visu.is_some() && project.schema_version < 10 { return Err("Visu designs require schema 10".into()); }
            if !info.visualizations.is_empty() && project.schema_version < 11 {
                return Err("Visualizations require schema 11".into());
            }
            if info.motion.is_some() && project.schema_version<9 {return Err("CNC project setup requires schema 9".into());}
            if !info.tools.is_empty() && project.schema_version < 17 {
                return Err("Project tools require schema 17".into());
            }
            if project.schema_version < 8 {
                return Err("Project information requires schema 8".into());
            }
            info.validate()?;
        }
        if let Some(info) = project.information.as_mut() {
            notes.moved = crate::project_tools::migrate(info);
        }
        project.task.validate()?;
        let dialect = match project.dialect.as_str() {
            "portable" => Dialect::Portable,
            "codesys" => Dialect::Codesys,
            _ => return Err("Ukjent ST-dialekt.".into()),
        };
        let models = self.runtimes.models();
        let mut devices = Vec::new();
        let mut names = Vec::new();
        for device in project.devices {
            device.task.validate()?;
            crate::io_topology::validate(&device.remote_io)?;
            if let Some(config) = &device.runtime_io {
                if project.schema_version < 5 {
                    return Err("Runtime I/O configuration requires schema 5".into());
                }
                config.validate()?;
            }
            if device.knx.is_some() {
                if project.schema_version < 14 {
                    return Err("KNX setup requires schema 14".into());
                }
                if device.package != "org.procerion.runtime" {
                    return Err(format!("{}: KNX requires the Procerion runtime", device.name));
                }
            }
            if let Some(rack) = &device.local_io {
                if project.schema_version < 15 {
                    return Err("Local K-bus modules require schema 15".into());
                }
                rack.validate()?;
            }
            if project.schema_version < 16
                && device
                    .remote_io
                    .iter()
                    .any(|c| c.input_offset != 0 || c.output_offset != 0)
            {
                return Err("Coupler address areas require schema 16".into());
            }
            if project.schema_version < 3 && !device.remote_io.is_empty() {
                return Err("Remote I/O requires schema 3".into());
            }
            if device.id == 0
                || device.id == u64::MAX
                || devices
                    .iter()
                    .any(|d: &add_device::ProjectDevice| d.id == device.id)
            {
                return Err(crate::i18n::tr("Ugyldig enhets-ID.").into());
            }
            add_device::valid_name(&device.name, &names)?;
            names.push(device.name.clone());
            let entry = models
                .iter()
                .find(|m| m.package.id == device.package && m.model.id == device.model)
                .ok_or_else(|| {
                    format!(
                        "Installer pakken {} med modellen {} først.",
                        device.package, device.model
                    )
                })?
                .clone();
            if device.runtime_io.is_some() && !entry.package.runtime_io("modbus") {
                return Err(format!(
                    "Package {} cannot configure runtime Modbus.",
                    device.package
                ));
            }
            let mut instance = add_device::ProjectDevice::new(
                device.id,
                add_device::DeviceSelection {
                    name: device.name,
                    entry,
                },
            );
            instance.main = if project.schema_version == 1 {
                project.main.clone()
            } else {
                device
                    .main
                    .ok_or_else(|| "Schema 2 device is missing its Main source.".to_owned())?
            };
            instance.remote_io = device.remote_io;
            instance.local_io = device.local_io;
            instance.design = device.design;
            instance.runtime.knx = device.knx;
            instance.runtime.plc_hmi = device.plc_hmi;
            instance.runtime.plc_opcua = device.plc_opcua;
            instance.runtime.profile = device.profile;
            instance.runtime.debug.on = device.debug;
            instance.runtime.set_watch_list(device.watch);
            instance.runtime.plc_services = device.plc_services;
            instance.runtime.scope.black_box = device.blackbox;
            instance.runtime.scope.boards.views = device.scope_views;
            instance.runtime.scope.instruments.set(device.instruments);
            device.commissioning.check()?;
            instance.runtime.scope.commissioning.plan = device.commissioning;
            instance.runtime.scope.set_view(device.scope);
            instance.runtime.scope.traces = device.traces;
            instance.runtime.symbols = device.symbols;
            instance.runtime.recipes = device.recipes;
            instance.runtime.alarms = device.alarms;
            instance.runtime.data_sources = device.data_sources;
            instance.runtime.extensions = device.extensions;
            // Home Assistant from the data sources of Studio 0.999.289–0.999.293.
            crate::extension_setup::migrate(&mut instance.runtime.data_sources, &mut instance.runtime.extensions);
            for definition in &mut instance.runtime.recipes {
                definition.normalize();
            }
            instance.runtime.runtime_io = device.runtime_io;
            instance.runtime.restore_settings(&device.connection);
            instance.runtime.task = device.task;
            devices.push(instance);
        }
        let mut objects = Vec::new();
        for object in project.objects {
            if let Some(lock) = &object.library {
                if project.schema_version < 6
                    || object.language != objects::Language::St
                    || !matches!(
                        object.kind,
                        objects::Kind::FunctionBlock | objects::Kind::Function
                    )
                {
                    return Err(
                        "Locked ST libraries require schema 6 and FUNCTION_BLOCK or FUNCTION objects"
                            .into(),
                    );
                }
                lock.validate(&object.source)?;
            }
            if object
                .owner
                .is_some_and(|id| !devices.iter().any(|d| d.id == id))
            {
                return Err("Objektet peker til ukjent enhet.".into());
            }
            // Methods and properties are named within their function block or interface.
            let names = objects
                .iter()
                .filter(|o: &&objects::Object| {
                    o.owner == object.owner
                        && o.kind.is_member() == object.kind.is_member()
                        && (!o.kind.is_member()
                            || o.parent.as_deref().map(str::to_ascii_uppercase)
                                == object.parent.as_deref().map(str::to_ascii_uppercase))
                })
                .map(|o| o.name.clone())
                .collect::<Vec<_>>();
            add_device::valid_name(&object.name, &names)?;
            object.fbd.validate()?;
            if let Some(ladder) = &object.ladder {
                if project.schema_version < 4 || object.language != objects::Language::Ld {
                    return Err("Ladder data requires project schema 4 and LD language".into());
                }
                ladder.validate()?;
            }
            if object.language == objects::Language::Ld && object.ladder.is_none() {
                return Err("Missing Ladder document".into());
            }
            if object.kind.is_member() && object.parent.as_deref().is_none_or(str::is_empty) {
                return Err(format!("The method or property {} names no function block or interface", object.name));
            }
            if object.sfc.is_some() != (object.language == objects::Language::Sfc) {
                return Err("An SFC chart belongs to an SFC program, and an SFC program needs its chart".into());
            }
            let mut restored = objects::Object::new(
                object.owner,
                object.name,
                object.kind,
                object.language,
                "BOOL",
            );
            restored.source = object.source;
            restored.library = object.library;
            restored.parent = object.parent;
            restored.declarations = object.declarations;
            restored.fbd.document = object.fbd;
            if let Some(ladder) = object.ladder {
                restored.ladder = ladder;
            }
            if let Some(sfc) = object.sfc {
                restored.sfc = sfc;
            }
            objects.push(restored);
        }
        Ok((
            (
                project.main,
                dialect,
                project.connection,
                devices,
                objects,
                project.task,
                project.information.map(|mut info| {
                    crate::visualizations::migrate(&mut info);
                    info
                }),
            ),
            notes,
        ))
    }
}
