//! EtherCAT frames: an Ethernet frame with EtherType 0x88A4, a 2-byte EtherCAT header and one or
//! more datagrams. Each datagram is a command for the slaves the frame passes on its way
//! round the line; each slave that acts on it raises the datagram's working counter.
//! (IEC 61158-4-12 / the EtherCAT Technology Group's public introduction; no vendor code.)

pub const ETHERTYPE: u16 = 0x88a4;
/// Ethernet header: destination, source, EtherType.
const ETH_HEADER: usize = 14;
/// The shortest Ethernet frame without its checksum.
const MIN_FRAME: usize = 60;
/// Datagram header: command, index, address, length, interrupt.
const DG_HEADER: usize = 10;
/// The most data one frame carries.
pub const MAX_DATA: usize = 1486;

/// Datagram commands (the ones this master uses).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Command {
    /// Auto-increment physical read/write: the slave at a position on the line.
    Aprd = 1,
    Apwr = 2,
    /// Configured address physical read/write: the slave with a station address.
    Fprd = 4,
    Fpwr = 5,
    /// Broadcast read/write: every slave.
    Brd = 7,
    Bwr = 8,
    /// Logical read/write: the process image, through the slaves' FMMUs.
    Lrw = 12,
}

impl Command {
    pub fn from_byte(byte: u8) -> Option<Self> {
        Some(match byte {
            1 => Self::Aprd,
            2 => Self::Apwr,
            4 => Self::Fprd,
            5 => Self::Fpwr,
            7 => Self::Brd,
            8 => Self::Bwr,
            12 => Self::Lrw,
            _ => return None,
        })
    }
}

/// One datagram: for physical commands `address` is the slave part (ADP: position or station
/// address) in the low 16 bits and the register (ADO) in the high 16 bits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Datagram {
    pub command: Command,
    pub index: u8,
    pub address: u32,
    pub data: Vec<u8>,
    pub working_counter: u16,
}

impl Datagram {
    /// A physical command: slave `adp` (position as 0, -1, -2 … for auto-increment, or a
    /// station address), register `ado`.
    pub fn physical(command: Command, index: u8, adp: u16, ado: u16, data: Vec<u8>) -> Self {
        Self {
            command,
            index,
            address: u32::from(adp) | (u32::from(ado) << 16),
            data,
            working_counter: 0,
        }
    }
    pub fn adp(&self) -> u16 {
        self.address as u16
    }
    pub fn ado(&self) -> u16 {
        (self.address >> 16) as u16
    }
}

/// An Ethernet frame with these datagrams, from `source`, to every slave (broadcast).
pub fn encode(source: [u8; 6], datagrams: &[Datagram]) -> Result<Vec<u8>, String> {
    let payload: usize = datagrams.iter().map(|d| DG_HEADER + d.data.len() + 2).sum();
    if datagrams.is_empty() || payload > MAX_DATA + DG_HEADER + 2 || payload > 0x7ff {
        return Err("an EtherCAT frame holds 1 to a frame's worth of datagrams".into());
    }
    let mut frame = Vec::with_capacity((ETH_HEADER + 2 + payload).max(MIN_FRAME));
    frame.extend_from_slice(&[0xff; 6]);
    frame.extend_from_slice(&source);
    frame.extend_from_slice(&ETHERTYPE.to_be_bytes());
    // Length in bits 0–10, type 1 (EtherCAT commands) in bits 12–15.
    frame.extend_from_slice(&((payload as u16) | 0x1000).to_le_bytes());
    for (i, datagram) in datagrams.iter().enumerate() {
        let more = if i + 1 < datagrams.len() { 0x8000u16 } else { 0 };
        frame.push(datagram.command as u8);
        frame.push(datagram.index);
        frame.extend_from_slice(&datagram.address.to_le_bytes());
        frame.extend_from_slice(&((datagram.data.len() as u16) | more).to_le_bytes());
        frame.extend_from_slice(&0u16.to_le_bytes());
        frame.extend_from_slice(&datagram.data);
        frame.extend_from_slice(&datagram.working_counter.to_le_bytes());
    }
    frame.resize(frame.len().max(MIN_FRAME), 0);
    Ok(frame)
}

/// The datagrams in a received frame; `None` when it is not an EtherCAT frame.
pub fn decode(frame: &[u8]) -> Option<Vec<Datagram>> {
    if frame.len() < ETH_HEADER + 2 || u16::from_be_bytes([frame[12], frame[13]]) != ETHERTYPE {
        return None;
    }
    let header = u16::from_le_bytes([frame[14], frame[15]]);
    if header >> 12 != 1 {
        return None;
    }
    let end = ETH_HEADER + 2 + (header & 0x7ff) as usize;
    if end > frame.len() {
        return None;
    }
    let mut at = ETH_HEADER + 2;
    let mut datagrams = Vec::new();
    loop {
        if at + DG_HEADER > end {
            return None;
        }
        let command = Command::from_byte(frame[at])?;
        let index = frame[at + 1];
        let address = u32::from_le_bytes(frame[at + 2..at + 6].try_into().ok()?);
        let length = u16::from_le_bytes([frame[at + 6], frame[at + 7]]);
        let len = (length & 0x7ff) as usize;
        let data_at = at + DG_HEADER;
        if data_at + len + 2 > end {
            return None;
        }
        let data = frame[data_at..data_at + len].to_vec();
        let working_counter = u16::from_le_bytes([frame[data_at + len], frame[data_at + len + 1]]);
        datagrams.push(Datagram { command, index, address, data, working_counter });
        at = data_at + len + 2;
        if length & 0x8000 == 0 {
            return Some(datagrams);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_round_trips_with_several_datagrams() {
        let first = Datagram::physical(Command::Brd, 1, 0, 0x0000, vec![0, 0]);
        let mut second = Datagram::physical(Command::Fprd, 2, 0x1001, 0x0130, vec![0; 2]);
        second.working_counter = 1;
        let frame = encode([2, 0, 0, 0, 0, 1], &[first.clone(), second.clone()]).unwrap();
        assert_eq!(frame.len(), 60, "padded to the shortest Ethernet frame");
        assert_eq!(&frame[12..14], &[0x88, 0xa4]);
        // 2 datagrams of 10 + 2 + 2 bytes; type 1.
        assert_eq!(u16::from_le_bytes([frame[14], frame[15]]), 28 | 0x1000);
        let back = decode(&frame).unwrap();
        assert_eq!(back, vec![first, second]);
        assert_eq!(back[1].adp(), 0x1001);
        assert_eq!(back[1].ado(), 0x0130);
        // Not EtherCAT, or cut short: nothing.
        let mut other = frame.clone();
        other[13] = 0x00;
        assert!(decode(&other).is_none());
        assert!(decode(&frame[..20]).is_none());
        assert!(encode([0; 6], &[]).is_err());
    }
}
