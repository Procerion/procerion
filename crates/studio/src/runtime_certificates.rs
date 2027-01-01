//! The connected runtime's certificate store (runtime v0.71.0, plugin API v1.39): the control
//! port's certificate with its hosts and days left, renewal from the runtime's own CA, a signing
//! request and installation for a certificate from another CA, and the lists of certificates the
//! runtime trusts, has refused or takes as issuers. Keys stay on the PLC; only certificates and
//! signing requests come here.
use crate::i18n::{format, tr};
use eframe::egui;
use plc_runtime_client::certificate::{
    check_hosts, CertificateList, CertificateTarget, InstallRequest, PresentedCertificate,
    RenewRequest, Renewed, SigningRequest, StoredCertificate, CERTIFICATES_DELETE_METHOD,
    CERTIFICATES_INSTALL_METHOD, CERTIFICATES_LIST_METHOD, CERTIFICATES_REJECT_METHOD,
    CERTIFICATES_RENEW_METHOD, CERTIFICATES_REQUEST_METHOD, CERTIFICATES_TRUST_METHOD,
    EXPIRY_WARNING_DAYS, MAX_DAYS,
};
use plc_runtime_client::users::Level;
use serde_json::Value;

/// Whether an answer from the runtime belongs here.
pub fn answers(method: &str) -> bool {
    matches!(
        method,
        CERTIFICATES_LIST_METHOD
            | CERTIFICATES_RENEW_METHOD
            | CERTIFICATES_REQUEST_METHOD
            | CERTIFICATES_INSTALL_METHOD
            | CERTIFICATES_TRUST_METHOD
            | CERTIFICATES_REJECT_METHOD
            | CERTIFICATES_DELETE_METHOD
    )
}

/// Hosts written in one field, split at commas, spaces and new lines.
pub fn parse_hosts(text: &str) -> Vec<String> {
    text.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|h| !h.is_empty())
        .map(str::to_owned)
        .collect()
}

/// «om 12 dager», «i dag», «gikk ut for 3 dager siden».
pub fn days_text(days: i64) -> String {
    match days {
        d if d < 0 => format("gikk ut for {} dager siden", &[&(-d).to_string()]),
        0 => tr("går ut i dag").to_owned(),
        d => format("{} dager igjen", &[&d.to_string()]),
    }
}

fn days_color(days: i64) -> Option<egui::Color32> {
    if days < 0 {
        Some(crate::theme::error())
    } else if days <= EXPIRY_WARNING_DAYS {
        Some(crate::theme::warning())
    } else {
        None
    }
}

/// A warning for the connection summary when the control port's certificate ends soon.
pub fn expiry_warning(list: &CertificateList) -> Option<String> {
    let control = list.control.as_ref()?;
    let left = control
        .chain
        .iter()
        .map(|c| days_left_of(c, control.days_left))
        .min()?;
    (left <= EXPIRY_WARNING_DAYS)
        .then(|| format("PLS-ens sertifikat må fornyes: {}.", &[&days_text(left)]))
}

/// Days left of a certificate in the chain: the leaf's from the runtime, the others from today.
fn days_left_of(certificate: &PresentedCertificate, leaf: i64) -> i64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if certificate.ca {
        plc_runtime_client::certificate::days_until(&certificate.not_after, now).unwrap_or(leaf)
    } else {
        leaf
    }
}

struct Renewal {
    hosts: String,
    days: u32,
}

struct Install {
    pem: String,
}

#[derive(Default)]
pub struct CertificatesView {
    list: Option<Result<CertificateList, String>>,
    queued: Vec<(&'static str, Value)>,
    asked: bool,
    renewal: Option<Renewal>,
    request_hosts: Option<String>,
    install: Option<Install>,
    delete: Option<StoredCertificate>,
    message: Option<(bool, String)>,
    /// The CA a renewal or installation gave, for the panel to trust from now on.
    new_authority: Option<String>,
}

impl CertificatesView {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    #[cfg(test)]
    pub(crate) fn listed_for_test(&self) -> bool {
        self.list.is_some()
    }

    pub fn take_request(&mut self) -> Option<(&'static str, Value)> {
        (!self.queued.is_empty()).then(|| self.queued.remove(0))
    }

    /// The CA to trust after a renewal or installation gave another one.
    pub fn take_new_authority(&mut self) -> Option<String> {
        self.new_authority.take()
    }

    /// The list from the last answer.
    pub fn list(&self) -> Option<&CertificateList> {
        self.list.as_ref().and_then(|l| l.as_ref().ok())
    }

    fn ask_list(&mut self) {
        if !self
            .queued
            .iter()
            .any(|(m, _)| *m == CERTIFICATES_LIST_METHOD)
        {
            self.queued
                .push((CERTIFICATES_LIST_METHOD, serde_json::json!({})));
        }
    }

    fn queue(&mut self, method: &'static str, params: impl serde::Serialize) {
        if let Ok(params) = serde_json::to_value(params) {
            self.queued.push((method, params));
        }
        self.message = None;
    }

    /// The list as if the runtime had answered, for previews.
    #[cfg(test)]
    pub(crate) fn fill_for_test(&mut self, list: Value) {
        self.receive(CERTIFICATES_LIST_METHOD, Ok(list));
        self.asked = true;
    }

    pub fn receive(&mut self, method: &str, result: Result<Value, String>) {
        if method == CERTIFICATES_LIST_METHOD {
            self.list =
                Some(result.and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string())));
            return;
        }
        self.message = Some(match result {
            Err(error) => (false, error),
            Ok(value) => match method {
                CERTIFICATES_RENEW_METHOD | CERTIFICATES_INSTALL_METHOD => {
                    match serde_json::from_value::<Renewed>(value) {
                        Ok(renewed) if renewed.new_authority => {
                            self.new_authority = Some(renewed.authority);
                            (true, tr("Sertifikatet er byttet, og PLS-en har en ny CA. Studio stoler nå på den nye CA-en i prosjektet; lagre prosjektet.").to_owned())
                        }
                        Ok(_) => (true, tr("Sertifikatet er byttet. Nye tilkoblinger får det nye; CA-en er den samme.").to_owned()),
                        Err(error) => (false, error.to_string()),
                    }
                }
                CERTIFICATES_REQUEST_METHOD => (true, tr("Signeringsforespørselen er laget. Send den til CA-en og installer sertifikatet du får tilbake.").to_owned()),
                CERTIFICATES_TRUST_METHOD => (true, tr("Sertifikatet er klarert.").to_owned()),
                CERTIFICATES_REJECT_METHOD => (true, tr("Sertifikatet er flyttet til de avviste.").to_owned()),
                _ => (true, tr("Sertifikatet er fjernet.").to_owned()),
            },
        });
        self.ask_list();
    }

    /// The card's content; `level` is the login's role.
    pub fn show(&mut self, ui: &mut egui::Ui, level: Option<Level>) {
        if !self.asked {
            self.asked = true;
            self.ask_list();
        }
        let admin = level == Some(Level::Admin);
        if let Some((ok, text)) = &self.message {
            let color = if *ok {
                crate::theme::success()
            } else {
                crate::theme::error()
            };
            ui.colored_label(color, text);
        }
        let list = match &self.list {
            None => {
                ui.weak(tr("Henter sertifikatene …"));
                return;
            }
            Some(Err(error)) => {
                ui.colored_label(crate::theme::error(), error);
                return;
            }
            Some(Ok(list)) => list.clone(),
        };
        self.control(ui, &list, admin);
        ui.add_space(6.);
        self.lists(ui, &list, admin);
        if !admin {
            ui.weak(tr("Bare en administrator endrer sertifikatene."));
        }
        self.windows(ui.ctx(), &list);
    }

    fn control(&mut self, ui: &mut egui::Ui, list: &CertificateList, admin: bool) {
        ui.strong(tr("Kontrollportens sertifikat"));
        let Some(control) = &list.control else {
            ui.weak(tr(
                "Kontrollporten kjører uten TLS (bare lokalt), så den har ikke noe sertifikat.",
            ));
            return;
        };
        egui::Grid::new("runtime-control-certificate")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label(egui::RichText::new(tr("For")).color(crate::theme::muted()));
                ui.label(control.hosts.join(", "));
                ui.end_row();
                if let Some(leaf) = control.chain.first() {
                    ui.label(egui::RichText::new(tr("Gyldig til")).color(crate::theme::muted()));
                    let text =
                        std::format!("{} ({})", leaf.not_after, days_text(control.days_left));
                    match days_color(control.days_left) {
                        Some(color) => ui.colored_label(color, text),
                        None => ui.label(text),
                    };
                    ui.end_row();
                    ui.label(egui::RichText::new(tr("Utstedt av")).color(crate::theme::muted()));
                    ui.label(&leaf.issuer);
                    ui.end_row();
                }
                if let Some(ca) = control.chain.get(1) {
                    ui.label(egui::RichText::new(tr("CA")).color(crate::theme::muted()));
                    let left = days_left_of(ca, control.days_left);
                    ui.label(std::format!("{} · {}", ca.not_after, days_text(left)))
                        .on_hover_text(std::format!("SHA-256 {}", ca.sha256));
                    ui.end_row();
                }
            });
        // Under the grid, where it wraps: in a grid cell it widened the card past a narrow pane.
        if control.own_authority {
            ui.weak(tr(
                "PLS-en har nøkkelen til CA-en og fornyer selv; Studio beholder tilliten.",
            ));
        } else {
            ui.weak(tr("PLS-en har ikke CA-nøkkelen. En fornyelse lager en ny CA, og Studio stoler på den etterpå."));
        }
        if let Some(request) = &list.request {
            ui.add_space(4.);
            ui.label(format(
                "Venter på sertifikat for {} fra en annen CA.",
                &[&request.hosts.join(", ")],
            ));
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Kopier forespørselen")).clicked() {
                    ui.ctx().copy_text(request.csr.clone());
                }
                if ui.button(tr("Lagre forespørselen …")).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("CSR", &["csr", "pem"])
                        .set_file_name("procerion-runtime.csr")
                        .save_file()
                    {
                        self.message = Some(match std::fs::write(&path, &request.csr) {
                            Ok(()) => (true, format("Lagret {}", &[&path.display().to_string()])),
                            Err(e) => (false, e.to_string()),
                        });
                    }
                }
                if admin && ui.button(tr("Installer sertifikatet …")).clicked() {
                    self.install = Some(Install { pem: String::new() });
                }
            });
        }
        if admin {
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Forny …")).clicked() {
                    self.renewal = Some(Renewal {
                        hosts: control.hosts.join(", "),
                        days: MAX_DAYS,
                    });
                }
                if ui
                    .button(tr("Sertifikat fra annen CA …"))
                    .on_hover_text(tr(
                        "Lager en signeringsforespørsel (CSR) på PLS-en. Nøkkelen blir på PLS-en.",
                    ))
                    .clicked()
                {
                    self.request_hosts = Some(control.hosts.join(", "));
                }
            });
        }
    }

    fn lists(&mut self, ui: &mut egui::Ui, list: &CertificateList, admin: bool) {
        let groups: [(&str, &[StoredCertificate], &str); 3] = [
            (tr("Klarerte"), &list.trusted, "trusted"),
            (tr("Avviste"), &list.rejected, "rejected"),
            (tr("Utstedere"), &list.issuers, "issuers"),
        ];
        egui::CollapsingHeader::new(format(
            "Klarerte og avviste sertifikater ({})",
            &[&(list.trusted.len() + list.rejected.len() + list.issuers.len()).to_string()],
        ))
        .id_salt("runtime-certificate-lists")
        .show(ui, |ui| {
            ui.weak(tr("Klienter og CA-er PLS-en stoler på, for eksempel OPC UA-klienter. En klient PLS-en avviste, havner under Avviste og kan klareres her."));
            for (title, certificates, key) in groups {
                ui.add_space(4.);
                ui.strong(std::format!("{title} ({})", certificates.len()));
                if certificates.is_empty() {
                    continue;
                }
                egui::Grid::new(("runtime-certificates", key)).striped(true).num_columns(3).show(ui, |ui| {
                    for stored in certificates {
                        let certificate = &stored.certificate;
                        ui.label(&certificate.subject).on_hover_text(std::format!(
                            "{} {}\nSHA-256 {}",
                            tr("Utstedt av"),
                            certificate.issuer,
                            certificate.sha256
                        ));
                        let text = std::format!("{} ({})", certificate.not_after, days_text(stored.days_left));
                        match days_color(stored.days_left) {
                            Some(color) => ui.colored_label(color, text),
                            None => ui.label(text),
                        };
                        ui.add_enabled_ui(admin, |ui| {
                            ui.horizontal(|ui| {
                                let target = CertificateTarget {
                                    sha256: Some(certificate.sha256.clone()),
                                    ..Default::default()
                                };
                                if key == "rejected" {
                                    if ui.button(tr("Klarer")).clicked() {
                                        self.queue(CERTIFICATES_TRUST_METHOD, &target);
                                    }
                                } else if ui.button(tr("Avvis")).clicked() {
                                    self.queue(CERTIFICATES_REJECT_METHOD, &target);
                                }
                                if ui.button(tr("Fjern …")).clicked() {
                                    self.delete = Some(stored.clone());
                                }
                            });
                        });
                        ui.end_row();
                    }
                });
            }
            if admin {
                ui.add_space(4.);
                ui.horizontal_wrapped(|ui| {
                    for (label, issuer) in [(tr("Klarer et sertifikat …"), false), (tr("Legg til utsteder (CA) …"), true)] {
                        if ui.button(label).clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter(tr("Sertifikat (PEM)"), &["pem", "crt", "cer"])
                                .pick_file()
                            {
                                match std::fs::read_to_string(&path) {
                                    Ok(pem) if pem.contains("BEGIN CERTIFICATE") => {
                                        self.queue(CERTIFICATES_TRUST_METHOD, CertificateTarget { pem: Some(pem), issuer, ..Default::default() });
                                    }
                                    Ok(_) => self.message = Some((false, tr("Filen er ikke et PEM-sertifikat.").to_owned())),
                                    Err(e) => self.message = Some((false, e.to_string())),
                                }
                            }
                        }
                    }
                });
            }
        });
    }

    fn windows(&mut self, ctx: &egui::Context, list: &CertificateList) {
        self.renewal_window(ctx);
        self.request_window(ctx);
        self.install_window(ctx, list);
        self.delete_window(ctx);
    }

    fn renewal_window(&mut self, ctx: &egui::Context) {
        let Some(renewal) = self.renewal.as_mut() else {
            return;
        };
        let mut open = true;
        let mut go = None;
        egui::Window::new(tr("Forny sertifikatet"))
            .id(egui::Id::unique("runtime-certificate-renew"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(tr("Navn og adresser Studio og andre kobler til PLS-en med, skilt med komma:"));
                ui.add(crate::theme::field(&mut renewal.hosts));
                ui.horizontal(|ui| {
                    ui.label(tr("Gyldig i"));
                    ui.add(egui::DragValue::new(&mut renewal.days).range(1..=MAX_DAYS));
                    ui.label(tr("dager"));
                });
                ui.weak(tr("PLS-en lager en ny nøkkel. Tilkoblinger som er åpne, beholder det gamle sertifikatet til de kobles til på nytt."));
                let request = RenewRequest { hosts: parse_hosts(&renewal.hosts), days: Some(renewal.days) };
                let problem = request.check().err();
                if let Some(problem) = &problem {
                    ui.colored_label(crate::theme::warning(), problem.as_str());
                }
                if ui.add_enabled(problem.is_none(), egui::Button::new(tr("Forny på PLS-en"))).clicked() {
                    go = Some(request);
                }
            });
        if let Some(request) = go {
            self.renewal = None;
            self.queue(CERTIFICATES_RENEW_METHOD, &request);
        } else if !open {
            self.renewal = None;
        }
    }

    fn request_window(&mut self, ctx: &egui::Context) {
        let Some(hosts) = self.request_hosts.as_mut() else {
            return;
        };
        let mut open = true;
        let mut go = None;
        egui::Window::new(tr("Sertifikat fra annen CA"))
            .id(egui::Id::unique("runtime-certificate-request"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(tr("PLS-en lager en ny nøkkel og en signeringsforespørsel (CSR) for disse navnene og adressene. Nøkkelen forlater aldri PLS-en; send forespørselen til CA-en og installer sertifikatet du får tilbake."));
                ui.add(crate::theme::field(hosts));
                let parsed = parse_hosts(hosts);
                let problem = check_hosts(&parsed).err();
                if let Some(problem) = &problem {
                    ui.colored_label(crate::theme::warning(), problem.as_str());
                }
                if ui.add_enabled(problem.is_none(), egui::Button::new(tr("Lag forespørselen"))).clicked() {
                    go = Some(parsed);
                }
            });
        if let Some(hosts) = go {
            self.request_hosts = None;
            self.queue(CERTIFICATES_REQUEST_METHOD, SigningRequest { hosts });
        } else if !open {
            self.request_hosts = None;
        }
    }

    fn install_window(&mut self, ctx: &egui::Context, list: &CertificateList) {
        let Some(install) = self.install.as_mut() else {
            return;
        };
        let mut open = true;
        let mut go = false;
        egui::Window::new(tr("Installer sertifikatet"))
            .id(egui::Id::unique("runtime-certificate-install"))
            .open(&mut open)
            .collapsible(false)
            .default_width(520.)
            .show(ctx, |ui| {
                if let Some(request) = &list.request {
                    ui.label(format("For forespørselen for {}.", &[&request.hosts.join(", ")]));
                }
                ui.label(tr("Lim inn sertifikatet fra CA-en (PEM), med CA-ene over det, eller velg filen:"));
                if ui.button(tr("Velg fil …")).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter(tr("Sertifikat (PEM)"), &["pem", "crt", "cer"])
                        .pick_file()
                    {
                        if let Ok(text) = std::fs::read_to_string(path) {
                            install.pem = text;
                        }
                    }
                }
                egui::ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(&mut install.pem).code_editor().desired_rows(8).desired_width(f32::INFINITY));
                });
                let ready = install.pem.contains("BEGIN CERTIFICATE");
                ui.weak(tr("Når CA-en er en annen enn den Studio stoler på nå, stoler Studio på den nye etterpå."));
                if ui.add_enabled(ready, egui::Button::new(tr("Installer på PLS-en"))).clicked() {
                    go = true;
                }
            });
        if go {
            let pem = self.install.take().map(|i| i.pem).unwrap_or_default();
            self.queue(CERTIFICATES_INSTALL_METHOD, InstallRequest { pem });
        } else if !open {
            self.install = None;
        }
    }

    fn delete_window(&mut self, ctx: &egui::Context) {
        let Some(stored) = self.delete.clone() else {
            return;
        };
        let mut open = true;
        let mut go = false;
        egui::Window::new(tr("Fjerne sertifikatet?"))
            .id(egui::Id::unique("runtime-certificate-delete"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format(
                    "{} fjernes fra PLS-ens lister. En klient med det blir avvist neste gang den kobler til.",
                    &[&stored.certificate.subject],
                ));
                if ui.button(tr("Fjern sertifikatet")).clicked() {
                    go = true;
                }
            });
        if go {
            self.delete = None;
            self.queue(
                CERTIFICATES_DELETE_METHOD,
                CertificateTarget {
                    sha256: Some(stored.certificate.sha256),
                    ..Default::default()
                },
            );
        } else if !open {
            self.delete = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plc_runtime_client::certificate::ControlCertificate;

    fn certificate(ca: bool, not_after: &str) -> PresentedCertificate {
        PresentedCertificate {
            pem: "-----BEGIN CERTIFICATE-----\n".into(),
            subject: "plc".into(),
            issuer: "ca".into(),
            not_before: "2026-01-01".into(),
            not_after: not_after.into(),
            ca,
            sha256: "AB".into(),
        }
    }

    #[test]
    fn hosts_are_split_and_a_renewal_with_a_new_ca_is_trusted() {
        assert_eq!(
            parse_hosts("192.168.10.90, plc.local\nplc"),
            ["192.168.10.90", "plc.local", "plc"]
        );
        let mut view = CertificatesView::default();
        let control = ControlCertificate {
            chain: vec![certificate(false, "2036-01-01")],
            hosts: vec!["plc".into()],
            days_left: 12,
            own_authority: true,
        };
        let renewed = Renewed {
            authority: "NEW CA".into(),
            new_authority: true,
            control: control.clone(),
        };
        view.receive(
            CERTIFICATES_RENEW_METHOD,
            Ok(serde_json::to_value(&renewed).unwrap()),
        );
        assert_eq!(view.take_new_authority().as_deref(), Some("NEW CA"));
        assert!(view.take_new_authority().is_none());
        assert_eq!(
            view.take_request().map(|r| r.0),
            Some(CERTIFICATES_LIST_METHOD)
        );
        // The same CA: nothing to trust anew.
        let same = Renewed {
            new_authority: false,
            ..renewed
        };
        view.receive(
            CERTIFICATES_RENEW_METHOD,
            Ok(serde_json::to_value(&same).unwrap()),
        );
        assert!(view.take_new_authority().is_none());

        let list = CertificateList {
            control: Some(control),
            request: None,
            trusted: vec![],
            rejected: vec![],
            issuers: vec![],
        };
        assert!(expiry_warning(&list).is_some());
        let mut later = list.clone();
        later.control.as_mut().unwrap().days_left = 400;
        assert!(expiry_warning(&later).is_none());
    }
}
