//! KNX gateway on the Procerion signal bus.
//!
//! The gateway is its own process (`procerion-knx-gateway`). It owns one input group on the
//! bus (owner `edge.knx` by default): telegrams from KNX (writes and responses) on configured
//! group addresses become signal values there. It reads one output group that another process
//! owns (usually the runtime): when a signal there changes, the gateway writes it to its group
//! address. The PLC program sees both groups as ordinary variables through the runtime's bus
//! bindings, and the scan loop never waits for KNX.
//!
//! Each point has a datapoint type (`9.001` …) that decides the bytes on KNX; the signal's IEC
//! type decides the value on the bus. [`to_bus`] and [`to_knx`] convert between them.
use procerion_bus::layout::{GroupLayout, Item, Scalar};
use procerion_bus::{Layout, Quality, Sample, Value as BusValue};
use procerion_knx::cemi::{self, Apci, Frame};
use procerion_knx::{Dpt, GroupAddress, Value as KnxValue};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub bus: BusPaths,
    /// The owner the gateway writes its input group as. Default `edge.knx`.
    #[serde(default = "default_owner")]
    pub owner: String,
    pub knx: KnxLink,
    /// The group the gateway owns (KNX → bus). Optional when there are no inputs.
    #[serde(default)]
    pub input_group: Option<String>,
    #[serde(default)]
    pub inputs: Vec<InputPoint>,
    /// A group another process owns (bus → KNX). Optional when there are no outputs.
    #[serde(default)]
    pub output_group: Option<String>,
    #[serde(default)]
    pub outputs: Vec<OutputPoint>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BusPaths {
    /// Directory with the group regions.
    pub dir: PathBuf,
    /// The bus layout JSON from Studio.
    pub layout: PathBuf,
}

/// `{"tunnel": "192.168.1.50"}` (port 3671 unless given) or `{"routing": "0.0.0.0"}` (the
/// interface to join 224.0.23.12 on).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum KnxLink {
    Tunnel(String),
    Routing(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputPoint {
    pub signal: String,
    pub address: String,
    pub dpt: String,
    /// Send GroupValueRead when the KNX connection comes up, so the value is known at once.
    #[serde(default)]
    pub read_at_start: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputPoint {
    pub signal: String,
    pub address: String,
    pub dpt: String,
    /// Answer GroupValueRead on the address with the last value written.
    #[serde(default)]
    pub answer_reads: bool,
    /// Write the value again every this many seconds, also unchanged.
    #[serde(default)]
    pub repeat_s: Option<f64>,
}

fn default_owner() -> String {
    "edge.knx".into()
}

impl Config {
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// A KNX value as the bus value for `scalar`.
pub fn to_bus(value: &KnxValue, scalar: Scalar) -> Result<BusValue, String> {
    let out_of_range = || format!("{value} does not fit in {}", scalar.name());
    Ok(match scalar {
        Scalar::Bool => match value {
            KnxValue::Bool(b) => BusValue::Bool(*b),
            KnxValue::Int(i) => BusValue::Bool(*i != 0),
            KnxValue::Float(f) => BusValue::Bool(*f != 0.0),
            _ => return Err(out_of_range()),
        },
        Scalar::Real | Scalar::Lreal => BusValue::Real(value.as_f64().ok_or_else(out_of_range)?),
        Scalar::String(length) => match value {
            KnxValue::Text(t) if t.len() <= length as usize => BusValue::Text(t.clone()),
            _ => return Err(out_of_range()),
        },
        Scalar::Time => return Err(out_of_range()),
        Scalar::Sint | Scalar::Int | Scalar::Dint | Scalar::Lint => {
            let v = match value {
                KnxValue::Float(f) if f.is_finite() => f.round() as i64,
                KnxValue::Bytes(_) | KnxValue::Text(_) => return Err(out_of_range()),
                other => other.as_f64().ok_or_else(out_of_range)? as i64,
            };
            let mut probe = vec![0; scalar.size()];
            procerion_bus::value::encode(scalar, &BusValue::Int(v), &mut probe)
                .map_err(|_| out_of_range())?;
            BusValue::Int(v)
        }
        _ => {
            // Unsigned and bit strings; raw bytes are read big endian.
            let v = match value {
                KnxValue::Bytes(bytes) if bytes.len() <= 8 => {
                    bytes.iter().fold(0u64, |acc, b| acc << 8 | u64::from(*b))
                }
                KnxValue::Bool(b) => u64::from(*b),
                KnxValue::Int(i) if *i >= 0 => *i as u64,
                KnxValue::Float(f) if f.is_finite() && *f >= 0.0 => f.round() as u64,
                _ => return Err(out_of_range()),
            };
            let mut probe = vec![0; scalar.size()];
            procerion_bus::value::encode(scalar, &BusValue::UInt(v), &mut probe)
                .map_err(|_| out_of_range())?;
            BusValue::UInt(v)
        }
    })
}

/// A bus value as the KNX value for `dpt`.
pub fn to_knx(value: &BusValue, dpt: Dpt) -> Result<KnxValue, String> {
    Ok(match (dpt, value) {
        (Dpt::Bool, BusValue::Bool(b)) => KnxValue::Bool(*b),
        (Dpt::Bool, BusValue::Int(i)) => KnxValue::Bool(*i != 0),
        (Dpt::Bool, BusValue::UInt(u)) => KnxValue::Bool(*u != 0),
        (Dpt::Bool, BusValue::Real(r)) => KnxValue::Bool(*r != 0.0),
        (Dpt::Text14, BusValue::Text(t)) => KnxValue::Text(t.clone()),
        (Dpt::Raw(n), BusValue::UInt(u)) => {
            let n = usize::from(n);
            if n < 8 && *u >> (8 * n) != 0 {
                return Err(format!("{u} does not fit in {n} bytes"));
            }
            KnxValue::Bytes(u.to_be_bytes()[8 - n.min(8)..].to_vec())
        }
        (_, BusValue::Bool(b)) => KnxValue::Int(i64::from(*b)),
        (_, BusValue::Int(i)) => KnxValue::Int(*i),
        (_, BusValue::UInt(u)) => {
            KnxValue::Int(i64::try_from(*u).map_err(|_| format!("{u} is too large"))?)
        }
        (_, BusValue::Real(r)) => KnxValue::Float(*r),
        (_, other) => return Err(format!("{other:?} cannot be sent as {dpt:?}")),
    })
}

struct Point {
    signal: String,
    address: GroupAddress,
    dpt: Dpt,
    scalar: Scalar,
}

struct Input {
    point: Point,
    read_at_start: bool,
}

struct Output {
    point: Point,
    answer_reads: bool,
    repeat: Option<Duration>,
    /// The value last written to KNX, and when.
    sent: Option<(BusValue, Instant)>,
}

/// The gateway without I/O: give it telegrams and samples, take values and telegrams.
pub struct Gateway {
    inputs: Vec<Input>,
    outputs: Vec<Output>,
    pub input_group: Option<String>,
    pub output_group: Option<String>,
    pub owner: String,
}

fn scalar_of(layout: &GroupLayout, signal: &str) -> Result<Scalar, String> {
    match layout.item(signal) {
        Some(Item::Scalar(field)) => Ok(field.scalar),
        Some(Item::Table(_)) => Err(format!(
            "signal {signal} in group {} is a table",
            layout.group.name
        )),
        None => Err(format!(
            "group {} has no signal {signal}",
            layout.group.name
        )),
    }
}

fn point(layout: &GroupLayout, signal: &str, address: &str, dpt: &str) -> Result<Point, String> {
    let context = |e: String| format!("{signal} ({address}): {e}");
    let scalar = scalar_of(layout, signal)?;
    let dpt: Dpt = dpt.parse().map_err(context)?;
    let fits = match dpt {
        Dpt::Text14 => matches!(scalar, Scalar::String(_)),
        Dpt::Raw(n) => {
            matches!(
                scalar,
                Scalar::Usint
                    | Scalar::Uint
                    | Scalar::Udint
                    | Scalar::Ulint
                    | Scalar::Byte
                    | Scalar::Word
                    | Scalar::Dword
                    | Scalar::Lword
            ) && scalar.size() >= usize::from(n)
        }
        _ => !matches!(scalar, Scalar::String(_) | Scalar::Time),
    };
    if !fits {
        return Err(context(format!(
            "datapoint type {dpt:?} does not fit the signal type {}",
            scalar.name()
        )));
    }
    Ok(Point {
        signal: signal.to_string(),
        address: address.parse().map_err(context)?,
        dpt,
        scalar,
    })
}

impl Gateway {
    pub fn new(config: &Config, layout: &Layout) -> Result<Self, String> {
        let mut inputs = Vec::new();
        if !config.inputs.is_empty() {
            let name = config
                .input_group
                .as_deref()
                .ok_or("inputs need input_group")?;
            let group = layout.group(name)?;
            if group.group.owner != config.owner {
                return Err(format!(
                    "input group {name} is owned by {}, not {}",
                    group.group.owner, config.owner
                ));
            }
            for p in &config.inputs {
                inputs.push(Input {
                    point: point(&group, &p.signal, &p.address, &p.dpt)?,
                    read_at_start: p.read_at_start,
                });
            }
        }
        let mut outputs = Vec::new();
        if !config.outputs.is_empty() {
            let name = config
                .output_group
                .as_deref()
                .ok_or("outputs need output_group")?;
            let group = layout.group(name)?;
            if group.group.owner == config.owner {
                return Err(format!(
                    "output group {name} is owned by the gateway itself ({})",
                    config.owner
                ));
            }
            for p in &config.outputs {
                if p.repeat_s.is_some_and(|s| !(s.is_finite() && s >= 0.1)) {
                    return Err(format!("{}: repeat_s must be at least 0.1", p.signal));
                }
                outputs.push(Output {
                    point: point(&group, &p.signal, &p.address, &p.dpt)?,
                    answer_reads: p.answer_reads,
                    repeat: p.repeat_s.map(Duration::from_secs_f64),
                    sent: None,
                });
            }
        }
        Ok(Self {
            inputs,
            outputs,
            input_group: config.input_group.clone(),
            output_group: config.output_group.clone(),
            owner: config.owner.clone(),
        })
    }

    /// GroupValueRead for the inputs marked `read_at_start`, one per address.
    pub fn start_reads(&self) -> Vec<Frame> {
        let mut addresses: Vec<GroupAddress> = self
            .inputs
            .iter()
            .filter(|i| i.read_at_start)
            .map(|i| i.point.address)
            .collect();
        addresses.sort();
        addresses.dedup();
        addresses
            .into_iter()
            .map(|ga| {
                Frame::group(
                    cemi::L_DATA_REQ,
                    ga,
                    Apci::GroupValueRead,
                    cemi::Payload::Small(0),
                )
            })
            .collect()
    }

    /// A telegram from KNX: the input values it sets, the replies to send, and errors for
    /// values that could not be decoded.
    pub fn telegram(&mut self, frame: &Frame) -> Telegram {
        let mut result = Telegram::default();
        let Some(ga) = frame.group_address() else {
            return result;
        };
        match frame.apci {
            Apci::GroupValueWrite | Apci::GroupValueResponse => {
                for input in self.inputs.iter().filter(|i| i.point.address == ga) {
                    let p = &input.point;
                    match p
                        .dpt
                        .decode(&frame.payload)
                        .and_then(|v| to_bus(&v, p.scalar))
                    {
                        Ok(value) => result.values.push((p.signal.clone(), value)),
                        Err(e) => result.errors.push(format!("{ga} → {}: {e}", p.signal)),
                    }
                }
            }
            Apci::GroupValueRead => {
                for output in self.outputs.iter().filter(|o| o.point.address == ga) {
                    if !output.answer_reads {
                        continue;
                    }
                    if let Some((value, _)) = &output.sent {
                        if let Ok(payload) = to_knx(value, output.point.dpt)
                            .and_then(|v| output.point.dpt.encode(&v))
                        {
                            result.replies.push(Frame::group(
                                cemi::L_DATA_REQ,
                                ga,
                                Apci::GroupValueResponse,
                                payload,
                            ));
                        }
                    }
                }
            }
            Apci::Other(_) => {}
        }
        result
    }

    /// The output group's latest sample: writes for the signals that changed (or are due for
    /// a repeat). Nothing while the group is not good (never written, bad or stale).
    pub fn outputs(&mut self, layout: &GroupLayout, sample: &Sample, now: Instant) -> Telegram {
        let mut result = Telegram::default();
        if sample.quality != Quality::Good {
            return result;
        }
        let values = sample.values(layout);
        for output in &mut self.outputs {
            let p = &output.point;
            let value = match values.get(&p.signal) {
                Ok(v) => v,
                Err(e) => {
                    result.errors.push(format!("{}: {e}", p.signal));
                    continue;
                }
            };
            let due = match &output.sent {
                None => true,
                Some((last, at)) => {
                    *last != value || output.repeat.is_some_and(|r| now.duration_since(*at) >= r)
                }
            };
            if !due {
                continue;
            }
            match to_knx(&value, p.dpt).and_then(|v| p.dpt.encode(&v)) {
                Ok(payload) => {
                    result.replies.push(Frame::group(
                        cemi::L_DATA_REQ,
                        p.address,
                        Apci::GroupValueWrite,
                        payload,
                    ));
                    output.sent = Some((value, now));
                }
                Err(e) => {
                    result
                        .errors
                        .push(format!("{} → {}: {e}", p.signal, p.address));
                    // Do not retry the same value every cycle.
                    output.sent = Some((value, now));
                }
            }
        }
        result
    }

    /// Forget what was written, so every output is written again (after a reconnect).
    pub fn resend_outputs(&mut self) {
        for output in &mut self.outputs {
            output.sent = None;
        }
    }

    pub fn has_inputs(&self) -> bool {
        !self.inputs.is_empty()
    }

    pub fn has_outputs(&self) -> bool {
        !self.outputs.is_empty()
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Telegram {
    /// Input signals to publish.
    pub values: Vec<(String, BusValue)>,
    /// Telegrams to send to KNX.
    pub replies: Vec<Frame>,
    pub errors: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use procerion_knx::cemi::Payload;

    #[test]
    fn knx_values_become_bus_values_of_the_signal_type() {
        assert_eq!(
            to_bus(&KnxValue::Float(21.5), Scalar::Real).unwrap(),
            BusValue::Real(21.5)
        );
        assert_eq!(
            to_bus(&KnxValue::Bool(true), Scalar::Bool).unwrap(),
            BusValue::Bool(true)
        );
        assert_eq!(
            to_bus(&KnxValue::Float(49.8), Scalar::Int).unwrap(),
            BusValue::Int(50)
        );
        assert_eq!(
            to_bus(&KnxValue::Bytes(vec![0x12, 0x34, 0x56]), Scalar::Udint).unwrap(),
            BusValue::UInt(0x123456)
        );
        assert!(to_bus(&KnxValue::Int(300), Scalar::Sint).is_err());
        assert!(to_bus(&KnxValue::Int(-1), Scalar::Uint).is_err());
        assert!(to_bus(&KnxValue::Text("x".into()), Scalar::Real).is_err());
    }

    #[test]
    fn bus_values_become_knx_values_of_the_datapoint_type() {
        assert_eq!(
            to_knx(&BusValue::Bool(true), Dpt::Bool).unwrap(),
            KnxValue::Bool(true)
        );
        assert_eq!(
            to_knx(&BusValue::Real(21.0), Dpt::Float16).unwrap(),
            KnxValue::Float(21.0)
        );
        assert_eq!(
            to_knx(&BusValue::UInt(0x0A0B0C), Dpt::Raw(3)).unwrap(),
            KnxValue::Bytes(vec![0x0A, 0x0B, 0x0C])
        );
        assert!(to_knx(&BusValue::UInt(0x01000000), Dpt::Raw(3)).is_err());
        let payload = Dpt::Percent
            .encode(&to_knx(&BusValue::Int(100), Dpt::Percent).unwrap())
            .unwrap();
        assert_eq!(payload, Payload::Bytes(vec![255]));
    }
}
