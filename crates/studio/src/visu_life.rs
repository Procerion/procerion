//! LifeEdge (ROADMAP L1–L2): the edge around an HMI breathes while the PLC's program has
//! proven within a deadline that it runs, and stands still otherwise. The proof is the
//! program's scan count (plugin API v1.34): the runtime sends it, the gateway passes it on
//! with its age, and the client judges it here with its own clock, so a frozen gateway, a
//! stopped program or a broken connection can never look alive. `visu_preview.html` follows
//! the same rules (`lifeReceive`, `lifeState`).
use egui::{Color32, Painter, Rect, Stroke, StrokeKind};
use std::time::{Duration, Instant};

/// The first gateway that sends `life` to a client that asks for it; an older one closes the
/// connection on a message it does not know.
pub const LIFE_SINCE: [u32; 3] = [0, 999, 248];
/// How often the gateway sends `life` to a client that asked for it.
pub const LIFE_PERIOD: Duration = Duration::from_millis(250);
/// The shortest deadline: a scan count older than this, or no `life` for this long, is Still.
pub const MIN_LIMIT_MS: u64 = 2000;
/// One breath, in and out.
pub const BREATH: Duration = Duration::from_millis(4000);

/// Whether the gateway that sent `welcome` with this `server` sends `life`.
pub fn gateway_has_life(server: &str) -> bool {
    let Some(version) = server.split_whitespace().last() else {
        return false;
    };
    let parts: Vec<u32> = version
        .split('.')
        .map_while(|part| part.parse().ok())
        .collect();
    parts.len() == 3 && parts[..] >= LIFE_SINCE[..]
}

/// The deadline for a subscription sampled every `interval_ms`: three samples, at least
/// [`MIN_LIMIT_MS`].
pub fn limit_ms(interval_ms: u64) -> u64 {
    interval_ms.saturating_mul(3).max(MIN_LIMIT_MS)
}

/// What the edge shows.
#[derive(Clone, Debug, PartialEq)]
pub enum LifeState {
    /// The program has proven that it runs; `beats` counts the scan count's changes seen.
    Breathe { beats: u64 },
    /// No proof: why, for the operator.
    Still { reason: String },
}

impl LifeState {
    pub fn is_alive(&self) -> bool {
        matches!(self, Self::Breathe { .. })
    }
}

/// A client's judgement of the `life` messages it gets.
#[derive(Clone, Debug)]
pub struct LifeWatch {
    seq: Option<u64>,
    scans: Option<u64>,
    alive_until: Option<Instant>,
    beats: u64,
    reason: String,
}

impl Default for LifeWatch {
    fn default() -> Self {
        Self {
            seq: None,
            scans: None,
            alive_until: None,
            beats: 0,
            reason: procerion_i18n::tr("No sign of life from the gateway yet.").into(),
        }
    }
}

impl LifeWatch {
    /// A watch that never comes alive, with the reason, for a source without life (a
    /// snapshot file, a gateway before [`LIFE_SINCE`]).
    pub fn without(reason: &str) -> Self {
        Self {
            reason: reason.into(),
            ..Self::default()
        }
    }

    /// Takes one `life` message: the gateway's `seq` (one more each time), the program's
    /// scan count with its age, the deadline and the gateway's word when it has no count.
    pub fn receive(
        &mut self,
        now: Instant,
        seq: u64,
        scans: Option<u64>,
        age_ms: u64,
        limit_ms: u64,
        message: &str,
    ) {
        let in_order = self.seq.is_none_or(|last| seq == last.wrapping_add(1));
        self.seq = Some(seq);
        let limit_ms = limit_ms.max(MIN_LIMIT_MS);
        if !in_order {
            self.alive_until = None;
            self.reason = procerion_i18n::tr("The signs of life came out of order.").into();
            return;
        }
        let Some(count) = scans else {
            self.alive_until = None;
            self.reason = if message.is_empty() {
                procerion_i18n::tr("The PLC reports no scans.").into()
            } else {
                message.to_owned()
            };
            return;
        };
        if age_ms > limit_ms {
            self.alive_until = None;
            self.reason = procerion_i18n::format(
                "No new scans from the program for {} s.",
                &[&format!("{:.0}", age_ms as f64 / 1000.)],
            );
            return;
        }
        if self.scans != Some(count) {
            if self.scans.is_some() {
                self.beats += 1;
            }
            self.scans = Some(count);
        }
        self.alive_until = Some(now + Duration::from_millis(limit_ms - age_ms));
        self.reason = procerion_i18n::tr("No sign of life from the gateway for a while.").into();
    }

    /// The connection is gone.
    pub fn lost(&mut self, reason: &str) {
        self.seq = None;
        self.alive_until = None;
        self.reason = reason.into();
    }

    pub fn state(&self, now: Instant) -> LifeState {
        match self.alive_until {
            Some(until) if now < until => LifeState::Breathe { beats: self.beats },
            _ => LifeState::Still {
                reason: self.reason.clone(),
            },
        }
    }

    /// When the state changes by itself next (the deadline), to repaint then.
    pub fn deadline(&self) -> Option<Instant> {
        self.alive_until
    }
}

/// Brightness of a breath 0..1 at `elapsed` since the clock's start; with reduced motion a
/// steady 1 (the edge still differs from Still by its colour).
pub fn breath(elapsed: Duration, reduced_motion: bool) -> f32 {
    if reduced_motion {
        return 1.;
    }
    let phase = (elapsed.as_secs_f32() / BREATH.as_secs_f32()).fract();
    0.5 - 0.5 * (phase * std::f32::consts::TAU).cos()
}

/// Whether the operator asked for less motion: `PROCERION_REDUCED_MOTION` set to anything
/// but `0`/empty. The edge then stays steady green while the program runs.
pub fn reduced_motion() -> bool {
    std::env::var("PROCERION_REDUCED_MOTION").is_ok_and(|value| !value.is_empty() && value != "0")
}

pub const ALIVE: Color32 = Color32::from_rgb(0x2b, 0xb6, 0x73);
pub const STILL: Color32 = Color32::from_rgb(0x7a, 0x80, 0x88);

/// The edge's width for a board of this size: 4 px, more on large screens.
pub fn width(board: Rect) -> f32 {
    (board.width().min(board.height()) / 160.).clamp(3., 8.)
}

/// Paints the edge inside `board`: a breathing green line, or a still grey one.
pub fn paint(
    painter: &Painter,
    board: Rect,
    state: &LifeState,
    elapsed: Duration,
    reduced_motion: bool,
) {
    let width = width(board);
    let rect = board.shrink(width / 2.);
    match state {
        LifeState::Breathe { .. } => {
            let level = breath(elapsed, reduced_motion);
            let alpha = (90. + 165. * level) as u8;
            let color = Color32::from_rgba_unmultiplied(ALIVE.r(), ALIVE.g(), ALIVE.b(), alpha);
            painter.rect_stroke(rect, 6., Stroke::new(width, color), StrokeKind::Middle);
        }
        LifeState::Still { .. } => {
            painter.rect_stroke(rect, 6., Stroke::new(width, STILL), StrokeKind::Middle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edge_breathes_only_while_fresh_scans_arrive_in_order() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut watch = LifeWatch::default();
        assert!(!watch.state(start).is_alive());
        watch.receive(at(0), 1, Some(100), 50, 2000, "");
        assert_eq!(watch.state(at(100)), LifeState::Breathe { beats: 0 });
        watch.receive(at(250), 2, Some(140), 40, 2000, "");
        assert_eq!(watch.state(at(300)), LifeState::Breathe { beats: 1 });
        // Nothing more: Still once the deadline has passed (2000 − 40 ms after the last).
        assert!(watch.state(at(2200)).is_alive());
        assert!(!watch.state(at(2300)).is_alive());
        // The program stopped: the count stands, its age grows past the deadline.
        watch.receive(at(2500), 3, Some(140), 2100, 2000, "");
        let LifeState::Still { reason } = watch.state(at(2500)) else {
            panic!()
        };
        assert!(reason.contains("No new scans"), "{reason}");
        // Back, then a message lost on the way: out of order is Still.
        watch.receive(at(2750), 4, Some(150), 10, 2000, "");
        assert!(watch.state(at(2800)).is_alive());
        watch.receive(at(3000), 6, Some(160), 10, 2000, "");
        assert!(!watch.state(at(3000)).is_alive());
        watch.receive(at(3250), 7, Some(170), 10, 2000, "");
        assert!(watch.state(at(3300)).is_alive());
        // The gateway says the PLC gives no count.
        watch.receive(
            at(3500),
            8,
            None,
            0,
            2000,
            "The runtime does not report its scans.",
        );
        assert_eq!(
            watch.state(at(3500)),
            LifeState::Still {
                reason: "The runtime does not report its scans.".into()
            }
        );
        watch.lost("Gateway connection lost.");
        assert!(!watch.state(at(3500)).is_alive());
        // After a reconnect the gateway's numbering starts again.
        watch.receive(at(4000), 1, Some(5), 0, 2000, "");
        assert!(watch.state(at(4000)).is_alive());
    }

    #[test]
    fn only_new_gateways_send_life_and_the_deadline_has_a_floor() {
        assert!(gateway_has_life("procerion-hmi-gateway 0.999.248"));
        assert!(gateway_has_life("procerion-hmi-gateway 1.0.0"));
        assert!(!gateway_has_life("procerion-hmi-gateway 0.999.247"));
        assert!(!gateway_has_life("something"));
        assert_eq!(limit_ms(250), 2000);
        assert_eq!(limit_ms(1000), 3000);
        assert!(!LifeWatch::without("A snapshot file has no program.")
            .state(Instant::now())
            .is_alive());
    }

    #[test]
    fn a_breath_goes_in_and_out_and_stands_with_reduced_motion() {
        assert!(breath(Duration::ZERO, false) < 0.01);
        assert!(breath(BREATH / 2, false) > 0.99);
        assert_eq!(breath(BREATH / 2, true), 1.);
    }
}
