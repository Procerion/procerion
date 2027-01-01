//! Reviewed removal of one FC03 point from project configuration; no device commands.
use super::{datasource::EditRequest, Config};
use eframe::egui;
#[derive(Clone)]
struct Review {
    owner: u64,
    request: EditRequest,
}
pub(super) struct Removal {
    pub after: Option<Config>,
    peer: String,
    first: u32,
    count: u16,
    removes_peer: bool,
}
pub(super) fn propose(config: &Config, address: &str) -> Result<Removal, String> {
    config.validate()?;
    let (_, kind, index) = super::point_location(address)?;
    if kind != 'D' {
        return Err("Select an FC03 DINT input to remove its configured block".into());
    }
    let mut devices = config.devices()?;
    let target = devices
        .iter()
        .enumerate()
        .find_map(|(d, device)| {
            device
                .config
                .io_points
                .iter()
                .enumerate()
                .find_map(|(p, point)| {
                    if point.fc != 3 || !super::point_location(&point.iec_location).is_ok_and(|(_,kind,_)|kind=='D') {
                        return None;
                    }
                    let (_, _, start) = super::point_location(&point.iec_location).ok()?;
                    (index >= start && index < start + u32::from(point.len))
                        .then_some((d, p, start, point.len))
                })
        })
        .ok_or("The selected DINT input is not part of a configured FC03 point")?;
    let (d, p, first, count) = target;
    let peer = devices[d].name.clone();
    devices[d].config.io_points.remove(p);
    let removes_peer = devices[d].config.io_points.is_empty();
    if removes_peer {
        devices.remove(d);
    }
    let after = if devices.is_empty() {
        None
    } else {
        let result = Config {
            enabled: config.enabled,
            json: serde_json::to_string_pretty(&devices).map_err(|error| error.to_string())?,
        };
        result.validate()?;
        Some(result)
    };
    Ok(Removal {
        after,
        peer,
        first,
        count,
        removes_peer,
    })
}
impl Review {
    fn candidate(
        &self,
        owner: u64,
        current: &Option<Config>,
        source: &str,
    ) -> Result<Option<Config>, String> {
        if self.owner != owner
            || current.as_ref() != Some(&self.request.config)
            || source != self.request.source.as_ref()
        {
            return Err(
                "Runtime, configuration or source changed. Close and select the DINT block again."
                    .into(),
            );
        }
        let after = propose(&self.request.config, &self.request.address)?.after;
        if let Some(config) = after.as_ref() {
            config.validate_source(source)?;
        }
        Ok(after)
    }
}
fn id() -> egui::Id {
    egui::Id::unique("remove-runtime-dint-block")
}
pub(super) fn queue(ctx: &egui::Context, owner: u64, request: EditRequest) {
    ctx.data_mut(|data| data.insert_temp(id(), Review { owner, request }));
    ctx.request_repaint();
}
pub(super) fn show(ui: &mut egui::Ui, owner: u64, current: &mut Option<Config>, source: &str) {
    let Some(review) = ui.ctx().data_mut(|data| data.get_temp::<Review>(id())) else {
        return;
    };
    if review.owner != owner {
        ui.ctx().data_mut(|data| data.remove::<Review>(id()));
        return;
    }
    let mut close = false;
    let response=egui::Modal::new(id().with("modal")).show(ui.ctx(),|ui| {
        ui.set_width(540.);ui.heading(crate::i18n::tr("Remove DINT block"));
        match propose(&review.request.config,&review.request.address) {
            Err(error)=>{ui.colored_label(crate::theme::warning(),error);}
            Ok(removal)=>{
                ui.label(crate::i18n::format("Peer: {}", &[&removal.peer.to_string()]));
                ui.monospace(format!("FC03 · %ID{}–%ID{} · {} DINT / {} registers",removal.first,removal.first+u32::from(removal.count)-1,removal.count,u32::from(removal.count)*2));
                ui.label(if removal.removes_peer {crate::i18n::tr("This is the peer's last I/O point; the peer will also be removed from the project configuration.")} else {"Other I/O points on this peer will be preserved."});
                if removal.after.is_none() {ui.label(crate::i18n::tr("No runtime Modbus configuration will remain in this project."));}
            }
        }
        ui.weak(crate::i18n::tr("ST declarations and other peers are preserved. The running PLC and data-source service are unchanged; this edits the next build configuration only."));
        ui.weak(crate::i18n::tr("Undo runtime I/O restores the complete configuration during this session."));
        let candidate=review.candidate(owner,current,source);
        if let Err(error)=&candidate {ui.colored_label(crate::theme::warning(),error);}
        crate::page::dialog_buttons(ui, |ui| {
            if crate::page::danger(ui, candidate.is_ok(), crate::i18n::tr("Remove block from project configuration")).clicked() {
                if let Ok(after)=candidate {*current=after;close=true;}
            }
            if ui.button(crate::i18n::tr("Cancel")).clicked() {close=true;}
        });
    });
    if close || response.should_close() {
        ui.ctx().data_mut(|data| data.remove::<Review>(id()));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn bridge() -> Config {
        Config::import(
            include_str!("../tests/fixtures/modbus-source/modbus_master.json").into(),
        )
        .unwrap()
    }
    #[test]
    fn removing_the_last_point_removes_the_empty_peer_and_configuration() {
        let config = bridge();
        let before = config.clone();
        let removal = propose(&config, "%ID104").unwrap();
        assert_eq!((removal.first, removal.count), (100, 11));
        assert!(removal.removes_peer);
        assert!(removal.after.is_none());
        assert_eq!(config, before);
        assert!(propose(&config, "%ID111").is_err());
        assert!(propose(&config, "%QX0.0").is_err());
    }
    #[test]
    fn removal_preserves_other_points_peers_and_enabled_state() {
        let mut devices = super::super::tests::config().devices().unwrap();
        let bridge = bridge().devices().unwrap().remove(0);
        devices[0]
            .config
            .io_points
            .push(bridge.config.io_points[0].clone());
        let mut other = bridge;
        other.config.io_points[0].iec_location = "%ID300".into();
        devices.push(other);
        let config = Config {
            enabled: true,
            json: serde_json::to_string(&devices).unwrap(),
        };
        let removal = propose(&config, "%ID105").unwrap();
        assert!(!removal.removes_peer);
        let after = removal.after.unwrap();
        assert!(after.enabled);
        let result = after.devices().unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].config.io_points.len(), 1);
        assert!(result[0].config.io_points[0] == devices[0].config.io_points[0]);
        assert!(result[1] == devices[1]);
    }
    #[test]
    fn removal_of_an_empty_peer_preserves_the_other_peer_and_checks_remaining_bindings() {
        let mut devices = bridge().devices().unwrap();
        devices.extend(super::super::tests::config().devices().unwrap());
        let config = Config {
            enabled: true,
            json: serde_json::to_string(&devices).unwrap(),
        };
        let removal = propose(&config, "%ID103").unwrap();
        assert!(removal.removes_peer);
        let after = removal.after.unwrap();
        assert!(after.enabled);
        let result = after.devices().unwrap();
        assert_eq!(result.len(), 1);
        assert!(result[0] == devices[1]);
        let mut review = Review {
            owner: 42,
            request: EditRequest {
                config: config.clone(),
                source: std::sync::Arc::from(""),
                address: "%ID103".into(),
            },
        };
        assert!(review.candidate(42, &Some(config.clone()), "").is_err());
        let source = "VAR A AT %QX0.0:BOOL; B AT %QX0.1:BOOL; END_VAR";
        review.request.source = std::sync::Arc::from(source);
        assert_eq!(
            review.candidate(42, &Some(config), source).unwrap(),
            Some(after)
        );
    }
    #[test]
    fn review_rejects_stale_context_and_is_passive_until_apply() {
        let config = bridge();
        let mut current = Some(config.clone());
        let request = EditRequest {
            config: config.clone(),
            source: std::sync::Arc::from("source"),
            address: "%ID104".into(),
        };
        let review = Review {
            owner: 42,
            request: request.clone(),
        };
        assert!(review.candidate(43, &current, "source").is_err());
        assert!(review.candidate(42, &None, "source").is_err());
        assert!(review.candidate(42, &current, "changed").is_err());
        assert!(review.candidate(42, &current, "source").unwrap().is_none());
        let ctx = egui::Context::default();
        queue(&ctx, 42, request);
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                show(ui, 42, &mut current, "source");
            });
        });
        assert_eq!(current, Some(config));
        assert!(ctx.data_mut(|data| data.get_temp::<Review>(id())).is_some());
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                show(ui, 43, &mut current, "source");
            });
        });
        assert!(ctx.data_mut(|data| data.get_temp::<Review>(id())).is_none());
    }
}
