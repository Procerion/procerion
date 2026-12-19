//! Where each module's data lies in the K-bus process image, from the firmware's K-bus
//! information functions (`ldkc_KbusInfo_*` in `libdbuskbuscommon.so`). Declared here from
//! the public CODESYS library reference for these functions (CmpKBus, "kbus_information");
//! no WAGO header is used. Call after the K-bus is open.
const LIBRARIES: [&str; 3] = [
    "libdbuskbuscommon.so",
    "libdbuskbuscommon.so.0",
    "/usr/lib/libdbuskbuscommon.so",
];
/// Most modules on one K-bus.
pub const MAX_MODULES: usize = 255;

/// One module's place in the process image, in bits from the start of each area.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TerminalInfo {
    pub input_offset_bits: u16,
    pub output_offset_bits: u16,
    pub input_bits: u16,
    pub output_bits: u16,
    /// Bits 8–12: channel count; bit 13: process data format.
    pub additional: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub bus_bits: u16,
    pub modules: u16,
    pub error_code: u16,
    pub error_arg: u16,
    pub error_position: u16,
    pub analog_input_bits: u16,
    pub analog_output_bits: u16,
    pub digital_input_bits: u16,
    pub digital_output_bits: u16,
}

/// What kind of module, from the terminal list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A module with a number, for example 459 for 750-459 (or 753-459).
    Numbered(u16),
    /// A simple digital module, which only reports channels and direction.
    Digital {
        channels: u8,
        input: bool,
        output: bool,
    },
}

impl Kind {
    pub fn from_code(code: u16) -> Self {
        if code & 0x8000 == 0 {
            return Kind::Numbered(code);
        }
        let channels = [(11, 8), (10, 4), (9, 2), (8, 1)]
            .iter()
            .find(|(bit, _)| code & (1 << bit) != 0)
            .map_or(0, |&(_, n)| n);
        Kind::Digital {
            channels,
            input: code & 1 != 0,
            output: code & 2 != 0,
        }
    }

    /// For example `750-459` or `2DI/2DO`.
    pub fn label(&self) -> String {
        match *self {
            Kind::Numbered(n) => format!("750-{n}"),
            Kind::Digital {
                channels,
                input,
                output,
            } => match (input, output) {
                (true, true) => format!("{channels}DI/{channels}DO"),
                (true, false) => format!("{channels}DI"),
                (false, true) => format!("{channels}DO"),
                (false, false) => format!("{channels}ch"),
            },
        }
    }
}

/// One module: position 1 is the first module after the controller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub position: usize,
    pub kind: Kind,
    pub place: TerminalInfo,
}

impl Module {
    /// Like [`Kind::label`], but a digital module whose code does not give the channel count
    /// (16-channel modules report none) counts its bits instead.
    pub fn label(&self) -> String {
        match self.kind {
            Kind::Digital {
                channels: 0,
                input,
                output,
            } => Kind::Digital {
                channels: self.place.input_bits.max(self.place.output_bits).min(255) as u8,
                input,
                output,
            }
            .label(),
            kind => kind.label(),
        }
    }
}

/// The modules on the bus and the bus status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusInfo {
    pub status: Status,
    pub modules: Vec<Module>,
}

impl BusInfo {
    /// Bytes each area really uses: `(inputs, outputs)`.
    pub fn image_bytes(&self) -> (usize, usize) {
        let end = |offset: u16, bits: u16| (offset as usize + bits as usize).div_ceil(8);
        self.modules.iter().fold((0, 0), |(i, o), m| {
            (
                i.max(end(m.place.input_offset_bits, m.place.input_bits)),
                o.max(end(m.place.output_offset_bits, m.place.output_bits)),
            )
        })
    }
}

/// `%IX12.3`-style address of a bit offset, or `%IB12` / `%IW6` when byte-aligned data.
pub fn address(area: char, offset_bits: u16, bits: u16) -> String {
    let (byte, bit) = (offset_bits / 8, offset_bits % 8);
    if bits == 0 {
        "-".into()
    } else if bit != 0 || bits < 8 {
        format!("%{area}X{byte}.{bit} ({bits} bit)")
    } else if bits.is_multiple_of(16) && byte.is_multiple_of(2) {
        format!("%{area}W{} ({} words)", byte / 2, bits / 16)
    } else {
        format!("%{area}B{byte} ({} bytes)", bits / 8)
    }
}

type Create = unsafe extern "C" fn() -> i32;
type Destroy = unsafe extern "C" fn() -> i32;
type GetStatus = unsafe extern "C" fn(*mut Status) -> i32;
/// `(capacity, entries, count)`; capacity and count are 32-bit (UDINT).
type GetTerminalInfo = unsafe extern "C" fn(u32, *mut TerminalInfo, *mut u32) -> i32;
type GetTerminalList = unsafe extern "C" fn(u32, *mut u16, *mut u32) -> i32;

fn symbol<T: Copy>(library: &libloading::Library, name: &str) -> Result<T, String> {
    let mut bytes = name.as_bytes().to_vec();
    bytes.push(0);
    // SAFETY: the caller names the symbol's real signature.
    unsafe { library.get::<T>(&bytes) }
        .map(|s| *s)
        .map_err(|e| format!("{name}: {e}"))
}

/// Reads the module table. The K-bus must be open (see [`crate::KBus::open`]).
pub fn read() -> Result<BusInfo, String> {
    let mut errors = Vec::new();
    let library = LIBRARIES
        .iter()
        // SAFETY: the firmware's own library, normally already loaded by the K-bus device.
        .find_map(|name| match unsafe { libloading::Library::new(name) } {
            Ok(library) => Some(library),
            Err(error) => {
                errors.push(format!("{name}: {error}"));
                None
            }
        })
        .ok_or_else(|| format!("cannot load the K-bus info: {}", errors.join("; ")))?;
    let create: Create = symbol(&library, "ldkc_KbusInfo_Create")?;
    let destroy: Destroy = symbol(&library, "ldkc_KbusInfo_Destroy")?;
    let get_status: GetStatus = symbol(&library, "ldkc_KbusInfo_GetStatus")?;
    let get_info: GetTerminalInfo = symbol(&library, "ldkc_KbusInfo_GetTerminalInfo")?;
    let get_list: GetTerminalList = symbol(&library, "ldkc_KbusInfo_GetTerminalList")?;
    // SAFETY: Create before and Destroy after the queries; buffers have MAX_MODULES entries
    // and capacities say so.
    unsafe {
        if create() != 0 {
            return Err("ldkc_KbusInfo_Create failed".into());
        }
        let result = (|| {
            let mut status = Status::default();
            if get_status(&mut status) != 0 {
                return Err("ldkc_KbusInfo_GetStatus failed".to_string());
            }
            let mut places = [TerminalInfo::default(); MAX_MODULES];
            let mut count = 0u32;
            if get_info(MAX_MODULES as u32, places.as_mut_ptr(), &mut count) != 0 {
                return Err("ldkc_KbusInfo_GetTerminalInfo failed".into());
            }
            let mut codes = [0u16; MAX_MODULES];
            let mut listed = 0u32;
            if get_list(MAX_MODULES as u32, codes.as_mut_ptr(), &mut listed) != 0 {
                return Err("ldkc_KbusInfo_GetTerminalList failed".into());
            }
            let count = (count.min(listed) as usize).min(MAX_MODULES);
            let modules = (0..count)
                .map(|i| Module {
                    position: i + 1,
                    kind: Kind::from_code(codes[i]),
                    place: places[i],
                })
                .collect();
            Ok(BusInfo { status, modules })
        })();
        destroy();
        result
    }
}

/// A table for the log: position, module, input and output addresses.
pub fn table(info: &BusInfo) -> String {
    let s = &info.status;
    let mut out = format!(
        "K-bus: {} modules, error code {} (argument {}, position {}); analog in/out {}/{} bits, digital in/out {}/{} bits\n",
        s.modules,
        s.error_code,
        s.error_arg,
        s.error_position,
        s.analog_input_bits,
        s.analog_output_bits,
        s.digital_input_bits,
        s.digital_output_bits
    );
    for m in &info.modules {
        out.push_str(&format!(
            "  {:2}  {:<10} in {:<24} out {}\n",
            m.position,
            m.label(),
            address('I', m.place.input_offset_bits, m.place.input_bits),
            address('Q', m.place.output_offset_bits, m.place.output_bits)
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_codes() {
        assert_eq!(Kind::from_code(459), Kind::Numbered(459));
        assert_eq!(Kind::from_code(459).label(), "750-459");
        assert_eq!(Kind::from_code(0x8000 | 1 << 9 | 3).label(), "2DI/2DO");
        assert_eq!(Kind::from_code(0x8000 | 1 << 10 | 1).label(), "4DI");
        assert_eq!(Kind::from_code(0x8000 | 1 << 11 | 2).label(), "8DO");
    }

    #[test]
    fn addresses_and_image_size() {
        assert_eq!(address('I', 0, 64), "%IW0 (4 words)");
        assert_eq!(address('Q', 26, 2), "%QX3.2 (2 bit)");
        assert_eq!(address('Q', 24, 8), "%QB3 (1 bytes)");
        assert_eq!(address('I', 0, 0), "-");
        let place = |i: u16, ib: u16, o: u16, ob: u16| TerminalInfo {
            input_offset_bits: i,
            input_bits: ib,
            output_offset_bits: o,
            output_bits: ob,
            additional: 0,
        };
        let info = BusInfo {
            status: Status::default(),
            modules: vec![
                Module {
                    position: 1,
                    kind: Kind::Numbered(459),
                    place: place(0, 64, 0, 0),
                },
                Module {
                    position: 2,
                    kind: Kind::from_code(0x8000 | 1 << 9 | 3),
                    place: place(64, 2, 0, 2),
                },
            ],
        };
        assert_eq!(info.image_bytes(), (9, 1));
        let sixteen = Module {
            position: 3,
            kind: Kind::from_code(0x8000 | 2),
            place: place(0, 0, 2, 16),
        };
        assert_eq!(sixteen.label(), "16DO");
        assert!(table(&info).contains("%IX8.0 (2 bit)"));
    }

    #[test]
    fn the_structs_are_plain_u16_arrays() {
        assert_eq!(std::mem::size_of::<TerminalInfo>(), 10);
        assert_eq!(std::mem::size_of::<Status>(), 18);
    }
}
