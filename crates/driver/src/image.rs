//! A bus's process image in a memory-mapped file, shared by the runtime and the bus driver.
//!
//! ```text
//! 0   magic "PRCIMG01"
//! 8   input bytes (u32)      12  output bytes (u32)
//! 16  input sequence (u32)   20  output sequence (u32)
//! 24  driver cycles (u32)    28  driver state (u32: 0 starting, 1 online, 2 lost, 3 error)
//! 32  inputs, padded to 4 bytes, then outputs, padded to 4 bytes
//! ```
//!
//! Each area has one writer: the driver writes the inputs, the runtime the outputs. A writer
//! makes the area's sequence number odd, copies, and makes it even again; a reader copies
//! between two equal, even readings and otherwise keeps what it had. Nobody waits. The data is
//! copied as 32-bit atomic words, so neither side ever reads memory the other is writing.
use memmap2::MmapMut;
use std::fs::OpenOptions;
use std::path::Path;
use std::sync::atomic::{fence, AtomicU32, Ordering};

const MAGIC: &[u8; 8] = b"PRCIMG01";
const H_INPUTS: usize = 8;
const H_OUTPUTS: usize = 12;
const H_IN_SEQ: usize = 16;
const H_OUT_SEQ: usize = 20;
const H_CYCLES: usize = 24;
const H_STATE: usize = 28;
const HEADER: usize = 32;
/// The largest area: 64 KiB each way.
pub const MAX_AREA: u32 = 65_536;
const READ_ATTEMPTS: usize = 8;

/// The driver's state as the image carries it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Starting = 0,
    Online = 1,
    Lost = 2,
    Error = 3,
}

impl State {
    fn from_word(word: u32) -> Self {
        match word {
            1 => Self::Online,
            2 => Self::Lost,
            3 => Self::Error,
            _ => Self::Starting,
        }
    }
    /// As the plugin API's `IoBus.state` names it (`starting` is not one of them).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Online => "online",
            Self::Lost => "lost",
            Self::Error => "error",
        }
    }
}

fn padded(bytes: u32) -> usize {
    (bytes as usize).div_ceil(4) * 4
}

/// One side's view of the image.
pub struct SharedImage {
    map: MmapMut,
    inputs: u32,
    outputs: u32,
}

impl SharedImage {
    /// Creates (or empties) the image for a bus. The runtime does this before it starts the
    /// driver.
    pub fn create(path: &Path, inputs: u32, outputs: u32) -> Result<Self, String> {
        if inputs > MAX_AREA || outputs > MAX_AREA {
            return Err(format!("process image larger than {MAX_AREA} bytes"));
        }
        let size = HEADER + padded(inputs) + padded(outputs);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        file.set_len(size as u64).map_err(|e| e.to_string())?;
        // SAFETY: the file is ours and sized above; the other side only uses it through this
        // type, which touches the shared part with atomics.
        let mut map = unsafe { MmapMut::map_mut(&file) }.map_err(|e| e.to_string())?;
        map[..8].copy_from_slice(MAGIC);
        map[H_INPUTS..H_INPUTS + 4].copy_from_slice(&inputs.to_ne_bytes());
        map[H_OUTPUTS..H_OUTPUTS + 4].copy_from_slice(&outputs.to_ne_bytes());
        Ok(Self { map, inputs, outputs })
    }

    /// Opens an image the runtime created. The driver does this when it is started.
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        // SAFETY: as in `create`.
        let map = unsafe { MmapMut::map_mut(&file) }.map_err(|e| e.to_string())?;
        if map.len() < HEADER || &map[..8] != MAGIC {
            return Err(format!("{} is not a process image", path.display()));
        }
        let word = |at: usize| u32::from_ne_bytes(map[at..at + 4].try_into().unwrap());
        let (inputs, outputs) = (word(H_INPUTS), word(H_OUTPUTS));
        if inputs > MAX_AREA
            || outputs > MAX_AREA
            || map.len() < HEADER + padded(inputs) + padded(outputs)
        {
            return Err(format!("{} has a broken header", path.display()));
        }
        Ok(Self { map, inputs, outputs })
    }

    pub fn inputs(&self) -> u32 {
        self.inputs
    }
    pub fn outputs(&self) -> u32 {
        self.outputs
    }

    fn word(&self, offset: usize) -> &AtomicU32 {
        debug_assert!(offset.is_multiple_of(4) && offset + 4 <= self.map.len());
        // SAFETY: the map is page aligned, `offset` is a multiple of 4 inside it, and every
        // access to the shared words goes through atomics.
        unsafe { &*(self.map.as_ptr().add(offset) as *const AtomicU32) }
    }

    fn write_area(&self, seq_at: usize, start: usize, data: &[u8]) {
        let seq = self.word(seq_at);
        // Odd while writing; an odd number left by a writer that died is stepped past.
        let begin = (seq.load(Ordering::Relaxed) + 1) & !1;
        seq.store(begin + 1, Ordering::Relaxed);
        fence(Ordering::Release);
        for (i, chunk) in data.chunks(4).enumerate() {
            let mut word = [0u8; 4];
            word[..chunk.len()].copy_from_slice(chunk);
            self.word(start + i * 4).store(u32::from_ne_bytes(word), Ordering::Relaxed);
        }
        seq.store(begin + 2, Ordering::Release);
    }

    /// Copies an area into `out`; false (and `out` unchanged) when the writer was busy on
    /// every attempt.
    fn read_area(&self, seq_at: usize, start: usize, out: &mut [u8]) -> bool {
        let seq = self.word(seq_at);
        let mut scratch = vec![0u8; out.len()];
        for _ in 0..READ_ATTEMPTS {
            let before = seq.load(Ordering::Acquire);
            if before & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            for (i, chunk) in scratch.chunks_mut(4).enumerate() {
                let word = self.word(start + i * 4).load(Ordering::Relaxed).to_ne_bytes();
                chunk.copy_from_slice(&word[..chunk.len()]);
            }
            fence(Ordering::Acquire);
            if seq.load(Ordering::Relaxed) == before {
                out.copy_from_slice(&scratch);
                return true;
            }
        }
        false
    }

    /// The driver: publishes the inputs it read from the bus (at most the input area).
    pub fn write_inputs(&self, data: &[u8]) {
        let data = &data[..data.len().min(self.inputs as usize)];
        self.write_area(H_IN_SEQ, HEADER, data);
    }
    /// The runtime: copies the inputs (the first `out.len()` bytes of the area).
    pub fn read_inputs(&self, out: &mut [u8]) -> bool {
        let len = out.len().min(self.inputs as usize);
        self.read_area(H_IN_SEQ, HEADER, &mut out[..len])
    }
    /// The runtime: publishes the outputs (at most the output area).
    pub fn write_outputs(&self, data: &[u8]) {
        let data = &data[..data.len().min(self.outputs as usize)];
        self.write_area(H_OUT_SEQ, HEADER + padded(self.inputs), data);
    }
    /// The driver: copies the outputs to send on the bus.
    pub fn read_outputs(&self, out: &mut [u8]) -> bool {
        let len = out.len().min(self.outputs as usize);
        self.read_area(H_OUT_SEQ, HEADER + padded(self.inputs), &mut out[..len])
    }

    /// The driver: one bus cycle done, and its state.
    pub fn cycle(&self, state: State) {
        self.word(H_STATE).store(state as u32, Ordering::Relaxed);
        self.word(H_CYCLES).fetch_add(1, Ordering::Release);
    }
    /// The runtime: the driver's cycles so far (a number that stops means a driver that hangs).
    pub fn cycles(&self) -> u32 {
        self.word(H_CYCLES).load(Ordering::Acquire)
    }
    pub fn state(&self) -> State {
        State::from_word(self.word(H_STATE).load(Ordering::Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inputs_and_outputs_cross_between_the_two_sides() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ethercat.img");
        let runtime = SharedImage::create(&path, 6, 3).unwrap();
        let driver = SharedImage::open(&path).unwrap();
        assert_eq!((driver.inputs(), driver.outputs()), (6, 3));
        assert_eq!(runtime.state(), State::Starting);

        driver.write_inputs(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let mut inputs = [0u8; 6];
        assert!(runtime.read_inputs(&mut inputs));
        assert_eq!(inputs, [1, 2, 3, 4, 5, 6], "only the input area");
        runtime.write_outputs(&[9, 8, 7]);
        let mut outputs = [0u8; 3];
        assert!(driver.read_outputs(&mut outputs));
        assert_eq!(outputs, [9, 8, 7]);
        // The areas do not overlap.
        assert!(runtime.read_inputs(&mut inputs));
        assert_eq!(inputs, [1, 2, 3, 4, 5, 6]);

        driver.cycle(State::Online);
        driver.cycle(State::Online);
        assert_eq!((runtime.cycles(), runtime.state()), (2, State::Online));
        driver.cycle(State::Lost);
        assert_eq!(runtime.state().as_str(), "lost");

        // Opening anything else fails, and so does an area beyond the limit.
        std::fs::write(dir.path().join("other"), b"not an image at all, really not").unwrap();
        assert!(SharedImage::open(&dir.path().join("other")).is_err());
        assert!(SharedImage::create(&dir.path().join("big"), MAX_AREA + 1, 0).is_err());
    }

    #[test]
    fn a_reader_never_sees_half_a_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("race.img");
        let runtime = SharedImage::create(&path, 64, 0).unwrap();
        let driver = SharedImage::open(&path).unwrap();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let writer = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let mut n = 0u8;
                while !stop.load(Ordering::Relaxed) {
                    driver.write_inputs(&[n; 64]);
                    n = n.wrapping_add(1);
                }
            })
        };
        let mut seen = 0;
        for _ in 0..20_000 {
            let mut data = [0u8; 64];
            if runtime.read_inputs(&mut data) {
                assert!(data.iter().all(|&b| b == data[0]), "torn read: {data:?}");
                seen += 1;
            }
        }
        stop.store(true, Ordering::Relaxed);
        writer.join().unwrap();
        assert!(seen > 0);
    }
}
