//! Explicit asynchronous read-only inspection of one configured FC03 DINT block.
use super::{datasource::EditRequest, Config};
use eframe::egui;
use procerion_modbus::{Function, Request, Values};
use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
#[derive(Clone)]
struct Probe {
    endpoint: SocketAddr,
    unit: u8,
    offset: u16,
    first: u32,
    count: u16,
    timeout: Duration,
}
impl Probe {
    fn from_request(request: &EditRequest) -> Result<Self, String> {
        request.config.validate()?;
        let (_, kind, index) = super::point_location(&request.address)?;
        if kind != 'D' {
            return Err("Select a configured FC03 DINT input".into());
        }
        for device in request.config.devices()? {
            for point in device.config.io_points {
                if point.fc != 3 || !super::point_location(&point.iec_location).is_ok_and(|(_,kind,_)|kind=='D') {
                    continue;
                }
                let (_, _, first) = super::point_location(&point.iec_location)?;
                if index < first || index >= first + u32::from(point.len) {
                    continue;
                }
                let offset = if let Some(hex) = point
                    .offset
                    .strip_prefix("0x")
                    .or_else(|| point.offset.strip_prefix("0X"))
                {
                    u16::from_str_radix(hex, 16).map_err(|_| "Invalid register offset")?
                } else {
                    point
                        .offset
                        .parse()
                        .map_err(|_| "Invalid register offset")?
                };
                return Ok(Self {
                    endpoint: SocketAddr::new(
                        device.config.host.parse().map_err(|_| "Invalid peer IP")?,
                        device.config.port,
                    ),
                    unit: device.config.slave_id,
                    offset,
                    first,
                    count: point.len,
                    timeout: Duration::from_millis(u64::from(device.config.timeout_ms)),
                });
            }
        }
        Err("Selected input is not part of a configured FC03 point".into())
    }
    fn request(&self) -> Request {
        Request {
            transaction: 0x5052,
            unit: self.unit,
            function: Function::HoldingRegisters,
            address: self.offset,
            count: self.count * 2,
        }
    }
    fn fetch(&self) -> Result<Sample, String> {
        let values = procerion_modbus::read_once(self.endpoint, self.request(), self.timeout)
            .map_err(|error| error.to_string())?;
        Ok(Sample {
            values: decode(values, self.count)?,
            at: Instant::now(),
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Dint {
    low: u16,
    high: u16,
    value: i32,
}
fn decode(values: Values, count: u16) -> Result<Vec<Dint>, String> {
    let Values::Registers(words) = values else {
        return Err("Expected holding-register data".into());
    };
    if words.len() != usize::from(count) * 2 {
        return Err("Register count does not match the complete DINT block".into());
    }
    Ok(words
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| Dint {
            low: pair[0],
            high: pair[1],
            value: ((u32::from(pair[1]) << 16) | u32::from(pair[0])) as i32,
        })
        .collect())
}
#[derive(Clone)]
struct Sample {
    values: Vec<Dint>,
    at: Instant,
}
struct SampleRow {
    plc: String,
    binding: String,
    field: String,
    registers: String,
    value: String,
    low: String,
    high: String,
}
fn sample_rows(
    probe: &Probe,
    sample: &Sample,
    declarations: &crate::runtime_io_source::Declarations,
) -> Vec<SampleRow> {
    sample
        .values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let plc = format!("%ID{}", probe.first + index as u32);
            let register = u32::from(probe.offset) + index as u32 * 2;
            let binding = declarations
                .name(&plc)
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    if declarations.contains(&plc) {
                        "Ambiguous / wrong datatype".into()
                    } else {
                        "Missing declaration".into()
                    }
                });
            SampleRow {
                plc,
                binding,
                field: format!("Input {}", index + 1),
                registers: format!("{register}–{}", register + 1),
                value: value.value.to_string(),
                low: format!("{:04X}", value.low),
                high: format!("{:04X}", value.high),
            }
        })
        .collect()
}
struct BindingSummary {
    bound: usize,
    missing: usize,
    invalid: usize,
    issues: Vec<(String, String)>,
}
fn binding_summary(
    probe: &Probe,
    declarations: &crate::runtime_io_source::Declarations,
) -> BindingSummary {
    let mut summary = BindingSummary {
        bound: 0,
        missing: 0,
        invalid: 0,
        issues: Vec::new(),
    };
    for index in probe.first..probe.first + u32::from(probe.count) {
        let address = format!("%ID{index}");
        if declarations.get(&address).is_some() {
            summary.bound += 1;
        } else {
            if declarations.contains(&address) {
                summary.invalid += 1;
            } else {
                summary.missing += 1;
            }
            summary
                .issues
                .push((address.clone(), declarations.binding_help(&address)));
        }
    }
    summary
}
fn sample_tsv(probe: &Probe, sample: &Sample, rows: &[SampleRow]) -> String {
    let mut text = format!("Historical direct Modbus sample (not PLC Watch)\nEndpoint\t{}\nUnit\t{}\nSample age (s)\t{}\nField\tST variable\tPLC address\tRegisters (zero-based)\tSigned DINT\tLow word (hex)\tHigh word (hex)\n", probe.endpoint, probe.unit, sample.at.elapsed().as_secs());
    for row in rows {
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            row.field, row.binding, row.plc, row.registers, row.value, row.low, row.high
        ));
    }
    text
}
type Job = Arc<Mutex<Option<Result<Sample, String>>>>;
#[derive(Clone)]
struct View {
    owner: u64,
    request: EditRequest,
    job: Option<Job>,
}
impl View {
    fn current(&self, owner: u64, config: &Option<Config>, source: &str) -> bool {
        self.owner == owner
            && config.as_ref() == Some(&self.request.config)
            && source == self.request.source.as_ref()
    }
    fn busy(&self) -> bool {
        self.job
            .as_ref()
            .is_some_and(|job| job.lock().is_ok_and(|value| value.is_none()))
    }
    fn start(&mut self, ctx: &egui::Context, probe: Probe) {
        if self.busy() {
            return;
        }
        let result = Arc::new(Mutex::new(None));
        self.job = Some(result.clone());
        let repaint = ctx.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("dint-read-once".into())
            .spawn(move || {
                let value = probe.fetch();
                if let Ok(mut slot) = result.lock() {
                    *slot = Some(value);
                }
                repaint.request_repaint();
            })
        {
            if let Some(job) = &self.job {
                if let Ok(mut slot) = job.lock() {
                    *slot = Some(Err(error.to_string()));
                }
            }
        }
    }
}
fn id() -> egui::Id {
    egui::Id::unique("runtime-dint-read-once")
}
pub(super) fn queue(ctx: &egui::Context, owner: u64, request: EditRequest) {
    ctx.data_mut(|data| {
        data.insert_temp(
            id(),
            View {
                owner,
                request,
                job: None,
            },
        )
    });
    ctx.request_repaint();
}
pub enum Action {
    Source(crate::runtime_io_source::Request),
    Declare(super::DintDeclarationRequest),
}
pub(super) fn show(
    ui: &mut egui::Ui,
    owner: u64,
    config: &Option<Config>,
    source: &str,
) -> Option<Action> {
    let mut view = ui.ctx().data_mut(|data| data.get_temp::<View>(id()))?;
    if view.owner != owner {
        ui.ctx().data_mut(|data| data.remove::<View>(id()));
        return None;
    }
    let current = view.current(owner, config, source);
    let mut open = true;
    let mut reveal = None;
    let declarations = crate::runtime_io_source::lookup(ui.ctx(), source);
    egui::Window::new(crate::i18n::tr("Read DINT block · read-only")).id(id().with("window")).open(&mut open).default_width(700.).vscroll(true).show(ui.ctx(),|ui| {
        ui.weak(crate::i18n::tr("An explicit read from this computer. No writes, automatic polling, service startup or PLC upload. This is independent of the runtime's I/O exchange."));
        let probe=Probe::from_request(&view.request);
        match probe {
            Err(error)=>{ui.colored_label(crate::theme::warning(),error);}
            Ok(probe)=>{
                ui.label(crate::i18n::format("{} · Unit {} · FC03 · registers {}–{}", &[&probe.endpoint.to_string(), &probe.unit.to_string(), &probe.offset.to_string(), &(u32::from(probe.offset)+u32::from(probe.count)*2-1).to_string()]));
                ui.label(crate::i18n::format("%ID{}–%ID{} · {} DINT · low word first", &[&probe.first.to_string(), &(probe.first+u32::from(probe.count)-1).to_string(), &probe.count.to_string()]));
                ui.weak(crate::i18n::tr("127.0.0.1 refers to this computer for this test; a remote PLC may reach a different service. Successful reads do not verify the source's data quality or PLC consumption."));
                if !current {ui.colored_label(crate::theme::warning(),crate::i18n::tr("Runtime configuration or source changed. Close and select the connection again. Earlier results are hidden."));return;}
                let bindings=binding_summary(&probe,&declarations);
                ui.separator();
                ui.label(crate::i18n::tr("ST bindings · project configuration"));
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::i18n::format("{} bound / {} inputs", &[&bindings.bound.to_string(), &probe.count.to_string()]));
                    if ui.add_enabled(bindings.missing>0 && bindings.invalid==0 && !view.busy(),egui::Button::new(crate::i18n::tr("Declare missing inputs…"))).on_hover_text(crate::i18n::tr("Review declarations in Main or GVL without contacting the device. Existing declarations are preserved.")).clicked() {
                        if let Some(request)=view.request.config.declaration_request(source,&view.request.address,true) {reveal=Some(Action::Declare(request));}
                    }
                    if bindings.missing+bindings.invalid>0 {ui.colored_label(crate::theme::warning(),crate::i18n::format("{} missing, {} conflicting / wrong type", &[&bindings.missing.to_string(), &bindings.invalid.to_string()]));}
                });
                egui::CollapsingHeader::new(crate::i18n::tr("Declaration issues")).show(ui,|ui| {
                    for (address,help) in &bindings.issues {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("{address}: {help}"));
                            for candidate in declarations.candidates(address) {
                                let location=if candidate.diagnostic.object.is_some() {candidate.diagnostic.source.as_str()} else {"Main"};
                                let label=format!("Open {} : {} · {}:{}",candidate.name,candidate.datatype,location,candidate.diagnostic.line);
                                if ui.button(label).on_hover_text(crate::i18n::tr("Open this exact declaration to correct its type or address. No automatic changes.")).clicked() {
                                    reveal=Some(Action::Source(crate::runtime_io_source::Request {source:declarations.source.clone(),diagnostic:candidate.diagnostic.clone()}));
                                }
                            }
                            if !declarations.contains(address) && ui.add_enabled(!view.busy(),egui::Button::new(crate::i18n::tr("Declare…"))).clicked() {
                                if let Some(request)=view.request.config.declaration_request(source,address,false) {reveal=Some(Action::Declare(request));}
                            }
                        });
                    }
                    if bindings.issues.is_empty() {ui.label(crate::i18n::tr("All inputs have one matching DINT declaration."));}
                });
                ui.weak(crate::i18n::tr("Binding checks use the project source only. They do not confirm PLC deployment or live values."));
                ui.separator();
                if ui.add_enabled(!view.busy(),egui::Button::new(crate::i18n::tr("Read once"))).clicked() {view.start(ui.ctx(),probe.clone());}
                if view.busy() {ui.spinner();ui.label(crate::i18n::tr("Reading…"));ui.ctx().request_repaint_after(Duration::from_millis(100));}
                let result=view.job.as_ref().and_then(|job|job.lock().ok().and_then(|value|value.clone()));
                if let Some(result)=result {
                    match result {
                        Err(error)=>{ui.colored_label(crate::theme::error(),crate::i18n::format("Read failed: {}", &[&error.to_string()]));}
                        Ok(sample)=>{
                            crate::theme::note(ui, crate::i18n::format("Historical sample · {} s ago · no automatic refresh", &[&(sample.at.elapsed().as_secs()).to_string()]));
                            ui.ctx().request_repaint_after(Duration::from_secs(1));
                            let rows=sample_rows(&probe,&sample,&declarations);
                            if ui.button(crate::i18n::tr("Copy sample table")).on_hover_text(crate::i18n::tr("Copy tab-separated values, raw words and sample context for pasting into a spreadsheet.")).clicked() {ui.ctx().copy_text(sample_tsv(&probe,&sample,&rows));}
                            ui.weak(crate::i18n::tr("Double-click or right-click a uniquely bound row to open its ST declaration. Values are direct Modbus samples, not PLC Watch values."));
                            let widths=[0.22,0.26,0.16,0.16,0.20];
                            crate::theme::table_row(ui,&["Field","ST variable","PLC address","Registers","Signed DINT"],&widths,0,false,true);
                            egui::ScrollArea::vertical().id_salt("dint-read-values").max_height(300.).show(ui,|ui| {
                                for (i,row) in rows.iter().enumerate() {
                                    let response=crate::theme::table_row(ui,&[&row.field,&row.binding,&row.plc,&row.registers,&row.value],&widths,i,false,false).on_hover_text(declarations.binding_help(&row.plc));
                                    let declaration=declarations.get(&row.plc);
                                    let mut navigate=response.double_clicked() && declaration.is_some();
                                    procerion_ui::menu::context(&response, |ui| {
                                        for (label,text) in [("Copy value",&row.value),("Copy PLC address",&row.plc),("Copy binding details",&declarations.binding_help(&row.plc))] {
                                            if ui.button(label).clicked() {ui.ctx().copy_text(text.clone());procerion_ui::menu::close(ui);}
                                        }
                                        ui.separator();
                                        if ui.add_enabled(!declarations.contains(&row.plc),egui::Button::new(crate::i18n::tr("Declare this DINT…"))).on_disabled_hover_text(crate::i18n::tr("Only available for missing declarations; existing conflicts must be corrected in ST.")).clicked() {
                                            if let Some(request)=view.request.config.declaration_request(source,&row.plc,false) {reveal=Some(Action::Declare(request));}
                                            procerion_ui::menu::close(ui);
                                        }
                                        if ui.add_enabled(declaration.is_some(),egui::Button::new(crate::i18n::tr("Go to ST declaration"))).on_disabled_hover_text(crate::i18n::tr("Requires one unique DINT AT declaration in the current source.")).clicked() {navigate=true;procerion_ui::menu::close(ui);}
                                    });
                                    if navigate {if let Some(diagnostic)=declaration {reveal=Some(Action::Source(crate::runtime_io_source::Request {source:declarations.source.clone(),diagnostic:diagnostic.clone()}));}}
                                }
                            });
                            egui::CollapsingHeader::new(crate::i18n::tr("Raw register words")).show(ui,|ui| {
                                let widths=[0.24,0.24,0.26,0.26];
                                crate::theme::table_row(ui,&["PLC address","Registers","Low word (hex)","High word (hex)"],&widths,0,false,true);
                                egui::ScrollArea::vertical().id_salt("dint-raw-registers").max_height(180.).show(ui,|ui| {for (i,row) in rows.iter().enumerate() {crate::theme::table_row(ui,&[&row.plc,&row.registers,&row.low,&row.high],&widths,i,false,false);}});
                            });
                        }
                    }
                }
            }
        }
    });
    if reveal.is_some() {
        open = false;
    }
    // Context calls happen outside the data guard; never nest egui access here.
    ui.ctx().data_mut(|data| {
        if open {
            data.insert_temp(id(), view);
        } else {
            data.remove::<View>(id());
        }
    });
    reveal
}
#[cfg(test)]
mod tests {
    use super::*;
    fn config() -> Config {
        Config::import(
            include_str!("../tests/fixtures/modbus-source/modbus_master.json").into(),
        )
        .unwrap()
    }
    fn request(config: Config) -> EditRequest {
        EditRequest {
            config,
            source: Arc::from("source"),
            address: "%ID104".into(),
        }
    }
    #[test]
    fn sample_table_connects_signed_values_to_typed_st_bindings() {
        let probe = Probe::from_request(&request(config())).unwrap();
        let words: Vec<i32> = (0..11).map(|i| if i == 4 { -123456 } else { i }).collect();
        let sample = Sample {
            values: words
                .iter()
                .map(|value| Dint {
                    low: *value as u16,
                    high: ((*value as u32) >> 16) as u16,
                    value: *value,
                })
                .collect(),
            at: Instant::now(),
        };
        let ctx = egui::Context::default();
        let declarations = crate::runtime_io_source::lookup(
            &ctx,
            "VAR Price AT %ID104:DINT; Wrong AT %ID105:REAL; END_VAR",
        );
        let rows = sample_rows(&probe, &sample, &declarations);
        assert_eq!(rows[4].binding, "Price");
        assert_eq!(rows[4].plc, "%ID104");
        assert_eq!(rows[4].registers, "8–9");
        assert_eq!(rows[4].value, "-123456");
        assert_eq!(rows[4].field, "Input 5");
        assert_eq!(rows[5].binding, "Ambiguous / wrong datatype");
        assert_eq!(rows[0].binding, "Missing declaration");
    }
    #[test]
    fn exported_sample_keeps_context_signed_value_and_raw_words() {
        let probe = Probe::from_request(&request(config())).unwrap();
        let sample = Sample {
            values: decode(Values::Registers(vec![0x1dc0, 0xfffe]), 1).unwrap(),
            at: Instant::now(),
        };
        let ctx = egui::Context::default();
        let declarations =
            crate::runtime_io_source::lookup(&ctx, "VAR Price AT %ID100:DINT; END_VAR");
        let rows = sample_rows(&probe, &sample, &declarations);
        let text = sample_tsv(&probe, &sample, &rows);
        assert!(text.starts_with("Historical direct Modbus sample (not PLC Watch)\n"));
        assert!(text.contains("Endpoint\t127.0.0.1:15020\nUnit\t1\n"));
        assert!(text.contains("Input 1\tPrice\t%ID100\t0–1\t-123456\t1DC0\tFFFE\n"));
    }
    #[test]
    fn offline_binding_check_covers_entire_point_without_a_sample() {
        let probe = Probe::from_request(&request(config())).unwrap();
        let ctx = egui::Context::default();
        let declarations=crate::runtime_io_source::lookup(&ctx,"VAR A AT %ID100:DINT; B AT %ID101:REAL; C AT %ID102:DINT; Alias AT %ID102:DINT; Outside AT %ID111:DINT; END_VAR");
        let summary = binding_summary(&probe, &declarations);
        assert_eq!((summary.bound, summary.missing, summary.invalid), (1, 8, 2));
        assert_eq!(summary.issues.len(), 10);
        assert_eq!(summary.issues.first().unwrap().0, "%ID101");
        assert_eq!(summary.issues.last().unwrap().0, "%ID110");
        assert!(summary.issues[0].1.contains("expected DINT"));
    }
    #[test]
    fn signed_low_word_first_values_are_exact_and_malformed_counts_are_rejected() {
        let values = decode(
            Values::Registers(vec![0x1dc0, 0xfffe, 0xffff, 0x7fff, 0, 0x8000]),
            3,
        )
        .unwrap();
        assert_eq!(
            values.iter().map(|value| value.value).collect::<Vec<_>>(),
            [-123456, i32::MAX, i32::MIN]
        );
        assert!(decode(Values::Registers(vec![1, 2, 3]), 2).is_err());
        assert!(decode(Values::Bits(vec![true]), 1).is_err());
    }
    #[test]
    fn probe_reads_the_whole_selected_point_and_rejects_non_dint_inputs() {
        let mut request = request(config());
        let probe = Probe::from_request(&request).unwrap();
        assert_eq!((probe.offset, probe.first, probe.count), (0, 100, 11));
        assert_eq!(probe.request().count, 22);
        request.address = "%QX0.0".into();
        assert!(Probe::from_request(&request).is_err());
        request.address = "%ID111".into();
        assert!(Probe::from_request(&request).is_err());
    }
    #[test]
    fn opening_and_rendering_multiple_frames_is_passive_and_scoped() {
        let config = Some(config());
        let before = config.clone();
        let ctx = egui::Context::default();
        queue(&ctx, 42, request(config.clone().unwrap()));
        for _ in 0..4 {
            let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    show(ui, 42, &config, "source");
                });
            });
        }
        let view = ctx.data_mut(|data| data.get_temp::<View>(id())).unwrap();
        assert!(view.job.is_none());
        assert_eq!(config, before);
        assert!(!view.current(43, &config, "source"));
        assert!(!view.current(42, &None, "source"));
        assert!(!view.current(42, &config, "changed"));
    }
    #[test]
    fn background_read_stays_responsive_and_does_not_duplicate_pending_requests() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = listener.local_addr().unwrap();
        let (seen_tx, seen_rx) = std::sync::mpsc::sync_channel(1);
        let (release_tx, release_rx) = std::sync::mpsc::sync_channel(1);
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut query = [0; 12];
            stream.read_exact(&mut query).unwrap();
            seen_tx.send(()).unwrap();
            release_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            let mut frame = vec![query[0], query[1], 0, 0, 0, 47, query[6], 3, 44];
            frame.extend_from_slice(&[0; 44]);
            stream.write_all(&frame).unwrap();
        });
        let config = Some(config());
        let request = request(config.clone().unwrap());
        let mut probe = Probe::from_request(&request).unwrap();
        probe.endpoint = endpoint;
        let ctx = egui::Context::default();
        let mut view = View {
            owner: 42,
            request,
            job: None,
        };
        view.start(&ctx, probe.clone());
        seen_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(view.busy());
        let job = view.job.clone().unwrap();
        view.start(&ctx, probe);
        assert!(Arc::ptr_eq(view.job.as_ref().unwrap(), &job));
        ctx.data_mut(|data| data.insert_temp(id(), view));
        for _ in 0..3 {
            let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    show(ui, 42, &config, "source");
                });
            });
        }
        assert!(job.lock().unwrap().is_none());
        release_tx.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while job.lock().unwrap().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            job.lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .values
                .len(),
            11
        );
        server.join().unwrap();
    }
    #[test]
    fn modbus_exceptions_are_reported_as_failed_reads() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut query = [0; 12];
            stream.read_exact(&mut query).unwrap();
            stream
                .write_all(&[query[0], query[1], 0, 0, 0, 3, query[6], 0x83, 2])
                .unwrap();
        });
        let mut probe = Probe::from_request(&request(config())).unwrap();
        probe.endpoint = endpoint;
        assert!(probe
            .fetch()
            .err()
            .unwrap()
            .contains("Modbus exception 0x02"));
        server.join().unwrap();
    }
    #[test]
    fn local_tcp_read_uses_fc03_exact_count_and_signed_decode() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut query = [0; 12];
            stream.read_exact(&mut query).unwrap();
            assert_eq!(query[7], 3);
            assert_eq!(&query[8..12], &[0, 0, 0, 22]);
            let mut frame = vec![query[0], query[1], 0, 0, 0, 47, query[6], 3, 44];
            for i in 0..11 {
                let value = if i == 4 { -123456i32 } else { i };
                let bits = value as u32;
                frame.extend_from_slice(&(bits as u16).to_be_bytes());
                frame.extend_from_slice(&((bits >> 16) as u16).to_be_bytes());
            }
            stream.write_all(&frame).unwrap();
        });
        let mut probe = Probe::from_request(&request(config())).unwrap();
        probe.endpoint = endpoint;
        let sample = probe.fetch().unwrap();
        assert_eq!(sample.values.len(), 11);
        assert_eq!(sample.values[4].value, -123456);
        server.join().unwrap();
    }
}
