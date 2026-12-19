//! Reviewed address drafts from reported digital widths; never physical-channel confirmation.
use crate::io_mapping::{Channel, DataType, Direction};
use procerion_modbus::wago::Discovery;

#[derive(Default)]
pub struct History {
    change: Option<(Vec<Channel>, Vec<Channel>)>,
    undone: bool,
}
impl History {
    fn apply(
        &mut self,
        scan: &Discovery,
        slot: u16,
        channels: &mut [Channel],
        direction: Direction,
    ) -> Result<usize, String> {
        let before = channels.to_vec();
        if direction == Direction::Input {
            apply(scan, slot, channels)?;
        } else {
            apply_area(scan, slot, channels, direction)?;
        }
        let changed = before
            .iter()
            .zip(channels.iter())
            .filter(|(old, new)| old != new)
            .count();
        if changed > 0 {
            self.change = Some((before, channels.to_vec()));
            self.undone = false;
        }
        Ok(changed)
    }
    fn can_undo(&self, channels: &[Channel]) -> bool {
        !self.undone
            && self
                .change
                .as_ref()
                .is_some_and(|(_, after)| after == channels)
    }
    fn undo(&mut self, channels: &mut [Channel]) -> Result<(), String> {
        if !self.can_undo(channels) {
            return Err(
                "Channel configuration changed after applying drafts. Later edits are kept.".into(),
            );
        }
        let (before, _) = self.change.as_ref().unwrap();
        channels.clone_from_slice(before);
        self.undone = true;
        Ok(())
    }
    fn can_redo(&self, channels: &[Channel]) -> bool {
        self.undone
            && self
                .change
                .as_ref()
                .is_some_and(|(before, _)| before == channels)
    }
    fn redo(&mut self, channels: &mut [Channel]) -> Result<(), String> {
        if !self.can_redo(channels) {
            return Err("Channel configuration changed after undo. Later edits are kept.".into());
        }
        let (_, after) = self.change.as_ref().unwrap();
        channels.clone_from_slice(after);
        self.undone = false;
        Ok(())
    }
    pub fn show_controls(
        &mut self,
        ui: &mut eframe::egui::Ui,
        channels: &mut [Channel],
    ) -> Option<String> {
        self.change.as_ref()?;
        let mut message = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.can_undo(channels),
                    eframe::egui::Button::new(crate::i18n::tr("Undo applied address drafts")),
                )
                .on_disabled_hover_text(
                    crate::i18n::tr("Requires the unchanged result of the last draft application."),
                )
                .clicked()
            {
                message = Some(match self.undo(channels) {
                    Ok(()) => "Previous address drafts restored.".into(),
                    Err(error) => error,
                });
            }
            if ui
                .add_enabled(
                    self.can_redo(channels),
                    eframe::egui::Button::new(crate::i18n::tr("Redo address drafts")),
                )
                .on_disabled_hover_text(
                    crate::i18n::tr("Requires the unchanged result of Undo. Later edits will not be overwritten."),
                )
                .clicked()
            {
                message = Some(match self.redo(channels) {
                    Ok(()) => {
                        "Address drafts reapplied. Physical verification is still required.".into()
                    }
                    Err(error) => error,
                });
            }
        });
        message
    }
}

pub fn propose(
    scan: &Discovery,
    slot: u16,
    channels: &[Channel],
) -> Result<Vec<(u16, u16)>, String> {
    propose_area(scan, slot, channels, Direction::Input)
}
fn propose_area(
    scan: &Discovery,
    slot: u16,
    channels: &[Channel],
    direction: Direction,
) -> Result<Vec<(u16, u16)>, String> {
    let input = direction == Direction::Input;
    let function = if input { 2 } else { 1 };
    if scan.errors != [0, 0] {
        return Err(
            "Resolve the reported I/O error and scan again before proposing addresses.".into(),
        );
    }
    let positions = if input {
        scan.digital_input_positions()
    } else {
        scan.digital_output_positions()
    }
    .ok_or("Rack descriptors and the selected digital image size are inconsistent.")?;
    let addresses: Vec<_> = positions
        .iter()
        .enumerate()
        .filter(|(_, position)| position.0 == usize::from(slot))
        .map(|(address, _)| address as u16 + if input { 0 } else { 512 })
        .collect();
    if addresses.is_empty() {
        return Err("No positions reported for this slot in the selected digital area.".into());
    }
    let inputs: Vec<_> = channels
        .iter()
        .filter(|channel| channel.direction == direction)
        .collect();
    if inputs.len() != addresses.len() {
        return Err("Project channel count for this direction differs from the reported slot width. Review channel definitions first.".into());
    }
    let mut ids = std::collections::BTreeSet::new();
    if channels.iter().any(|channel| !ids.insert(channel.id)) {
        return Err("Channel IDs are not unique.".into());
    }
    for input in &inputs {
        if input.address_confirmed {
            return Err(
                "This module has checked addresses for this direction. Existing checked addresses are kept."
                    .into(),
            );
        }
        if input.datatype != DataType::Bool || input.function != function || input.bit.is_some() {
            return Err("Only draft BOOL channels already using the corresponding read area (FC02 input / FC01 output) are eligible. Register areas are kept.".into());
        }
    }
    Ok(inputs
        .iter()
        .zip(addresses)
        .map(|(channel, address)| (channel.id, address))
        .collect())
}

pub fn apply(scan: &Discovery, slot: u16, channels: &mut [Channel]) -> Result<usize, String> {
    apply_area(scan, slot, channels, Direction::Input)
}
fn apply_area(
    scan: &Discovery,
    slot: u16,
    channels: &mut [Channel],
    direction: Direction,
) -> Result<usize, String> {
    let proposals = if direction == Direction::Input {
        propose(scan, slot, channels)?
    } else {
        propose_area(scan, slot, channels, direction)?
    };
    for (id, address) in &proposals {
        let channel = channels
            .iter_mut()
            .find(|channel| channel.id == *id)
            .unwrap();
        channel.address = *address;
        channel.address_confirmed = false;
    }
    Ok(proposals.len())
}

pub fn show(
    ui: &mut eframe::egui::Ui,
    scan: &Discovery,
    slot: u16,
    channels: &mut [Channel],
    history: &mut History,
    direction: Direction,
) -> Option<String> {
    let mut message = None;
    let input = direction == Direction::Input;
    let area = if input {
        "FC02 input"
    } else {
        "FC01 output readback"
    };
    eframe::egui::CollapsingHeader::new(if input {crate::i18n::tr("Draft digital input addresses")} else {"Draft digital output readback addresses"}).default_open(true).show(ui,|ui| {
        ui.weak(crate::i18n::tr("Uses the project's channel order within this direction and the historical scan's reported bit positions. Review channel roles, including diagnostics. Physical terminal identity is not verified."));
        match if input {propose(scan,slot,channels)} else {propose_area(scan,slot,channels,direction)} {
            Err(error)=>{ui.weak(error);},
            Ok(proposals)=>{
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y=0.;
                    let columns=[0.50,0.25,0.25];
                    crate::theme::table_row(ui,&["Channel (project order)",&format!("Current {area} address"),&format!("Proposed {area} address")],&columns,0,false,true);
                    eframe::egui::ScrollArea::vertical().id_salt(("address-proposals",input)).max_height(180.).show(ui,|ui| {
                        for (row,(id,address)) in proposals.iter().enumerate() {
                            let channel=channels.iter().find(|channel|channel.id==*id).unwrap();
                            crate::theme::table_row(ui,&[&channel.name,&channel.address.to_string(),&address.to_string()],&columns,row,false,false);
                        }
                    });
                });
                if ui.button(if input {crate::i18n::tr("Apply draft input addresses")} else {"Apply draft output readback addresses"}).clicked() {
                    message=Some(match history.apply(scan,slot,channels,direction) {Ok(count)=>format!("Changed {count} address drafts. Physical verification is still required."),Err(error)=>error});
                }
            }
        }
    });
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lab_slot_seven_output_readback_uses_offset_after_prior_output_modules() {
        let scan = Discovery {
            firmware: [1, 6, 11],
            sizes: [0, 96, 12, 12],
            errors: [0, 0],
            modules: vec![
                0x8201, 0x8201, 0x8203, 0x8203, 0x8203, 0x8203, 0x8402, 466, 466, 466,
            ],
        };
        let channels: Vec<_> = (1..=4)
            .map(|id| {
                let mut channel = Channel::new(id);
                channel.direction = Direction::Output;
                channel.function = 1;
                channel
            })
            .collect();
        assert_eq!(
            propose_area(&scan, 7, &channels, Direction::Output).unwrap(),
            vec![(1, 520), (2, 521), (3, 522), (4, 523)]
        );
    }

    #[test]
    fn output_readback_drafts_start_at_512_and_preserve_inputs() {
        let mut scan = scan();
        scan.sizes[2] = 2;
        let mut channels = vec![Channel::new(1), Channel::new(2), Channel::new(3)];
        for channel in &mut channels[1..] {
            channel.direction = Direction::Output;
            channel.function = 1;
        }
        assert_eq!(
            propose_area(&scan, 3, &channels, Direction::Output).unwrap(),
            vec![(2, 512), (3, 513)]
        );
        let before = channels.clone();
        let mut history = History::default();
        history
            .apply(&scan, 3, &mut channels, Direction::Output)
            .unwrap();
        assert_eq!(channels[0], before[0]);
        assert_eq!(channels[1].function, 1);
        assert_eq!(channels[1].address, 512);
        assert!(!channels[1].address_confirmed);
        history.undo(&mut channels).unwrap();
        assert_eq!(channels, before);
        channels[1].address_confirmed = true;
        assert!(propose_area(&scan, 3, &channels, Direction::Output).is_err());
    }

    #[test]
    fn redo_restores_exact_applied_drafts_and_allows_undo_again() {
        let mut channels = vec![Channel::new(1), Channel::new(2)];
        let before = channels.clone();
        let mut history = History::default();
        history
            .apply(&scan(), 3, &mut channels, Direction::Input)
            .unwrap();
        let applied = channels.clone();
        assert!(!history.can_redo(&channels));
        history.undo(&mut channels).unwrap();
        assert_eq!(channels, before);
        assert!(history.can_redo(&channels));
        history.redo(&mut channels).unwrap();
        assert_eq!(channels, applied);
        assert!(history.can_undo(&channels));
        history.undo(&mut channels).unwrap();
        assert_eq!(channels, before);
    }
    #[test]
    fn redo_refuses_later_changes_and_new_apply_replaces_the_redo_branch() {
        let mut channels = vec![Channel::new(1), Channel::new(2)];
        let mut history = History::default();
        history
            .apply(&scan(), 3, &mut channels, Direction::Input)
            .unwrap();
        history.undo(&mut channels).unwrap();
        channels[0].name = "Edited".into();
        let edited = channels.clone();
        assert!(history.redo(&mut channels).is_err());
        assert_eq!(channels, edited);
        assert!(history
            .apply(&scan(), 9, &mut channels, Direction::Input)
            .is_err());
        assert!(!history.can_redo(&channels));
        history
            .apply(&scan(), 2, &mut channels, Direction::Input)
            .unwrap();
        assert!(!history.can_redo(&channels));
        assert_eq!(channels[0].address, 2);
        history.undo(&mut channels).unwrap();
        assert_eq!(channels, edited);
    }

    #[test]
    fn undo_restores_original_drafts_and_noop_apply_keeps_history() {
        let mut channels = vec![Channel::new(1), Channel::new(2)];
        let before = channels.clone();
        let mut history = History::default();
        assert_eq!(
            history
                .apply(&scan(), 3, &mut channels, Direction::Input)
                .unwrap(),
            2
        );
        assert_eq!(
            history
                .apply(&scan(), 3, &mut channels, Direction::Input)
                .unwrap(),
            0
        );
        assert!(history.can_undo(&channels));
        history.undo(&mut channels).unwrap();
        assert_eq!(channels, before);
        assert!(!history.can_undo(&channels));
    }
    #[test]
    fn undo_never_overwrites_later_edits_or_channel_removal() {
        for case in 0..5 {
            let mut channels = vec![Channel::new(1), Channel::new(2)];
            let mut history = History::default();
            history
                .apply(&scan(), 3, &mut channels, Direction::Input)
                .unwrap();
            match case {
                0 => channels[0].address = 99,
                1 => channels[0].name = "Renamed".into(),
                2 => channels[0].address_confirmed = true,
                3 => {
                    channels.pop();
                }
                _ => channels.swap(0, 1),
            }
            let edited = channels.clone();
            assert!(history.undo(&mut channels).is_err());
            assert_eq!(channels, edited);
        }
    }
    #[test]
    fn failed_apply_keeps_undo_for_last_successful_action() {
        let mut channels = vec![Channel::new(1), Channel::new(2)];
        let before = channels.clone();
        let mut history = History::default();
        history
            .apply(&scan(), 3, &mut channels, Direction::Input)
            .unwrap();
        assert!(history
            .apply(&scan(), 9, &mut channels, Direction::Input)
            .is_err());
        history.undo(&mut channels).unwrap();
        assert_eq!(channels, before);
    }

    fn scan() -> Discovery {
        Discovery {
            firmware: [1, 6, 11],
            sizes: [0, 0, 0, 6],
            errors: [0, 0],
            modules: vec![0x8201, 0x8201, 0x8203],
        }
    }
    #[test]
    fn uses_input_order_and_scan_offsets_preserving_output_channels() {
        let mut channels = vec![Channel::new(7), Channel::new(9), Channel::new(2)];
        channels[1].direction = Direction::Output;
        channels[1].function = 1;
        channels[1].address = 512;
        assert_eq!(
            propose(&scan(), 3, &channels).unwrap(),
            vec![(7, 4), (2, 5)]
        );
        assert_eq!(apply(&scan(), 3, &mut channels).unwrap(), 2);
        assert_eq!(
            channels
                .iter()
                .map(|channel| channel.address)
                .collect::<Vec<_>>(),
            vec![4, 512, 5]
        );
        assert!(channels.iter().all(|channel| !channel.address_confirmed));
    }
    #[test]
    fn refuses_partial_or_checked_or_register_mappings_without_mutation() {
        let baseline = vec![Channel::new(1), Channel::new(2)];
        for case in 0..5 {
            let mut channels = baseline.clone();
            match case {
                0 => {
                    channels.pop();
                }
                1 => channels[0].address_confirmed = true,
                2 => channels[0].datatype = DataType::Word,
                3 => {
                    channels[0].function = 4;
                    channels[0].bit = Some(1);
                }
                _ => channels[1].id = 1,
            }
            let before = channels.clone();
            assert!(apply(&scan(), 1, &mut channels).is_err());
            assert_eq!(channels, before);
        }
    }
    #[test]
    fn rejects_bad_scan_or_missing_slot() {
        let channels = vec![Channel::new(1), Channel::new(2)];
        assert!(propose(&scan(), 4, &channels).is_err());
        let mut scan = scan();
        scan.sizes[3] = 4;
        assert!(propose(&scan, 1, &channels).is_err());
        scan.sizes[3] = 6;
        scan.errors = [1, 0];
        assert!(propose(&scan, 1, &channels).is_err());
    }
}
