//! One group's region in shared memory: a header and three slots, each guarded by a sequence
//! number (seqlock). One writer, any number of readers, and nobody ever waits.
//!
//! The byte layout is locked in `docs/SIGNALBUSS.md`. All shared words are accessed as
//! 32-bit atomics so the same code is sound on ARMv7 (PFC200) and on read-only mappings.
use crate::layout::{GroupLayout, Layout};
use crate::value::{Payload, PayloadMut};
use memmap2::{Mmap, MmapMut};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{fence, AtomicU32, Ordering};

pub const MAGIC: [u8; 8] = *b"PRCBUS\0\x01";
/// Region format this crate reads and writes.
pub const REGION_FORMAT: u32 = 1;
pub const HEADER_SIZE: usize = 128;
pub const SLOTS: usize = 3;
/// Bytes before the payload in each slot.
pub const SLOT_HEADER: usize = 64;
/// How often a reader retries before it keeps its previous sample.
pub const READ_ATTEMPTS: usize = 4;

const H_FORMAT: usize = 8;
const H_HEADER_SIZE: usize = 12;
const H_SLOTS: usize = 16;
const H_SLOT_SIZE: usize = 20;
const H_PAYLOAD_SIZE: usize = 24;
const H_RETIRED: usize = 28;
const H_ID: usize = 32;
const H_LATEST: usize = 64;
const S_SEQ: usize = 0;
const S_QUALITY: usize = 4;
const S_GENERATION: usize = 8;
const S_PUBLISHED: usize = 16;

/// The quality a writer publishes with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Published {
    Good = 1,
    /// The owner reports that the values are wrong, for example after a failed fetch.
    Bad = 2,
}

/// The quality a reader sees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// Never written since the region was created. Values are zero.
    Init = 0,
    Good = 1,
    Bad = 2,
    /// Older than the group's stale limit. Values are the last ones published.
    Stale = 3,
}

#[derive(Debug)]
pub enum BusError {
    Io(std::io::Error),
    Layout(String),
    /// The region was created for a different layout, format or size.
    Mismatch(String),
    /// Another writer holds the group.
    Busy(String),
    /// The region was replaced by a new layout. Open the group again.
    Retired,
}

impl std::fmt::Display for BusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Layout(error) | Self::Mismatch(error) | Self::Busy(error) => f.write_str(error),
            Self::Retired => f.write_str("the bus region was replaced; open the group again"),
        }
    }
}

impl std::error::Error for BusError {}

impl From<std::io::Error> for BusError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Bytes of one slot for a payload.
pub fn slot_size(payload_size: usize) -> usize {
    SLOT_HEADER + payload_size.div_ceil(64) * 64
}

/// Bytes of a whole region.
pub fn region_size(payload_size: usize) -> usize {
    HEADER_SIZE + SLOTS * slot_size(payload_size)
}

fn region_path(dir: &Path, group: &str) -> PathBuf {
    dir.join(format!("{group}.bus"))
}

fn lock_path(dir: &Path, group: &str) -> PathBuf {
    dir.join(format!("{group}.lock"))
}

/// Monotonic nanoseconds shared by all processes on the machine. On Linux this is
/// `CLOCK_MONOTONIC`. Elsewhere (development only) it is wall-clock time.
pub fn now_ns() -> u64 {
    #[cfg(unix)]
    {
        let mut time = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: `time` is a valid timespec for the call to fill in.
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) };
        time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64
    }
    #[cfg(not(unix))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64)
    }
}

/// A mapped region, read-only or writable.
struct Region<M> {
    map: M,
    slot_size: usize,
    payload_size: usize,
}

impl<M: std::ops::Deref<Target = [u8]>> Region<M> {
    fn word(&self, offset: usize) -> &AtomicU32 {
        debug_assert!(offset.is_multiple_of(4) && offset + 4 <= self.map.len());
        // SAFETY: the mapping is page-aligned, `offset` is 4-aligned and in bounds, and every
        // process accesses these bytes only through 32-bit atomics.
        unsafe { &*(self.map.as_ptr().add(offset) as *const AtomicU32) }
    }

    fn slot(&self, index: usize) -> usize {
        HEADER_SIZE + index * self.slot_size
    }

    /// Checks magic, format, sizes and group id against the layout.
    fn verify(map: M, layout: &GroupLayout) -> Result<Self, BusError> {
        let mismatch = |what: &str| {
            BusError::Mismatch(format!(
                "bus region for {} has a different {what}",
                layout.group.name
            ))
        };
        let expected = region_size(layout.payload_size);
        if map.len() != expected {
            return Err(mismatch("size"));
        }
        let region = Self {
            map,
            slot_size: slot_size(layout.payload_size),
            payload_size: layout.payload_size,
        };
        // Magic is written last when a region is created, so check it first.
        let magic = [
            region.word(0).load(Ordering::Acquire),
            region.word(4).load(Ordering::Relaxed),
        ];
        let mut bytes = [0u8; 8];
        bytes[..4].copy_from_slice(&magic[0].to_ne_bytes());
        bytes[4..].copy_from_slice(&magic[1].to_ne_bytes());
        if bytes != MAGIC {
            return Err(mismatch("magic (not a bus region, or not initialised)"));
        }
        let read = |offset| region.word(offset).load(Ordering::Relaxed);
        if read(H_FORMAT) != REGION_FORMAT {
            return Err(mismatch("format"));
        }
        if read(H_HEADER_SIZE) as usize != HEADER_SIZE
            || read(H_SLOTS) as usize != SLOTS
            || read(H_SLOT_SIZE) as usize != region.slot_size
            || read(H_PAYLOAD_SIZE) as usize != region.payload_size
        {
            return Err(mismatch("size"));
        }
        let mut id = [0u8; 32];
        for (i, chunk) in id.chunks_mut(4).enumerate() {
            chunk.copy_from_slice(&read(H_ID + i * 4).to_ne_bytes());
        }
        if id != layout.id {
            return Err(mismatch("layout (group id)"));
        }
        Ok(region)
    }

    fn retired(&self) -> bool {
        self.word(H_RETIRED).load(Ordering::Acquire) != 0
    }
}

/// Creates the regions for every group in the layout, or keeps those that already match.
/// A region with a different layout is replaced when its writer is gone; readers of the old
/// region get [`BusError::Retired`] and must open the group again.
pub fn create_all(dir: &Path, layout: &Layout) -> Result<(), BusError> {
    layout.validate().map_err(BusError::Layout)?;
    std::fs::create_dir_all(dir)?;
    for group in &layout.groups {
        create(dir, &group.compile().map_err(BusError::Layout)?)?;
    }
    Ok(())
}

/// Creates one group's region, or keeps it when it already matches the layout.
pub fn create(dir: &Path, layout: &GroupLayout) -> Result<(), BusError> {
    let path = region_path(dir, &layout.group.name);
    if let Ok(file) = OpenOptions::new().read(true).write(true).open(&path) {
        // SAFETY: regions are only resized by replacing the file, never in place.
        let map = unsafe { MmapMut::map_mut(&file)? };
        match Region::verify(map, layout) {
            Ok(_) => return Ok(()),
            Err(BusError::Mismatch(_)) => {
                let lock = writer_lock(dir, &layout.group.name)?;
                retire(&path)?;
                let result = write_new(dir, layout, &path);
                drop(lock);
                return result;
            }
            Err(other) => return Err(other),
        }
    }
    write_new(dir, layout, &path)
}

/// Marks an old region so its readers reopen. Old files that are not valid regions are left
/// to be replaced.
fn retire(path: &Path) -> Result<(), BusError> {
    let file = OpenOptions::new().read(true).write(true).open(path)?;
    if file.metadata()?.len() as usize >= HEADER_SIZE {
        // SAFETY: as in `create`.
        let map = unsafe { MmapMut::map_mut(&file)? };
        let region = Region {
            map,
            slot_size: 0,
            payload_size: 0,
        };
        region.word(H_RETIRED).store(1, Ordering::Release);
    }
    Ok(())
}

fn write_new(dir: &Path, layout: &GroupLayout, path: &Path) -> Result<(), BusError> {
    let size = region_size(layout.payload_size);
    let temporary = dir.join(format!(".{}.bus.new", layout.group.name));
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&temporary)?;
    file.set_len(size as u64)?;
    // SAFETY: the file was just created by us with this size.
    let map = unsafe { MmapMut::map_mut(&file)? };
    let region = Region {
        map,
        slot_size: slot_size(layout.payload_size),
        payload_size: layout.payload_size,
    };
    let put = |offset, value| region.word(offset).store(value, Ordering::Relaxed);
    put(H_FORMAT, REGION_FORMAT);
    put(H_HEADER_SIZE, HEADER_SIZE as u32);
    put(H_SLOTS, SLOTS as u32);
    put(H_SLOT_SIZE, region.slot_size as u32);
    put(H_PAYLOAD_SIZE, layout.payload_size as u32);
    for (i, chunk) in layout.id.chunks(4).enumerate() {
        put(H_ID + i * 4, u32::from_ne_bytes(chunk.try_into().unwrap()));
    }
    region.word(4).store(
        u32::from_ne_bytes(MAGIC[4..].try_into().unwrap()),
        Ordering::Relaxed,
    );
    region.word(0).store(
        u32::from_ne_bytes(MAGIC[..4].try_into().unwrap()),
        Ordering::Release,
    );
    region.map.flush()?;
    drop(region);
    drop(file);
    std::fs::rename(&temporary, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })?;
    Ok(())
}

fn writer_lock(dir: &Path, group: &str) -> Result<File, BusError> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path(dir, group))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => Err(BusError::Busy(format!(
            "another process is writing group {group}"
        ))),
        Err(std::fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

/// The only process allowed to publish a group. The lock is released when the writer is
/// dropped or its process ends, also after a crash.
pub struct Writer {
    layout: GroupLayout,
    region: Region<MmapMut>,
    payload: Vec<u8>,
    generation: u64,
    _lock: File,
}

impl Writer {
    /// Opens a group for writing as `owner`. Fails if the layout names another owner, the
    /// region does not match, or another writer is active.
    pub fn open(dir: &Path, layout: &Layout, group: &str, owner: &str) -> Result<Self, BusError> {
        let layout = layout.group(group).map_err(BusError::Layout)?;
        if layout.group.owner != owner {
            return Err(BusError::Layout(format!(
                "group {} is owned by {}, not {owner}",
                layout.group.name, layout.group.owner
            )));
        }
        let lock = writer_lock(dir, &layout.group.name)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(region_path(dir, &layout.group.name))?;
        // SAFETY: as in `create`.
        let map = unsafe { MmapMut::map_mut(&file)? };
        let region = Region::verify(map, &layout)?;
        if region.retired() {
            return Err(BusError::Retired);
        }
        let mut writer = Self {
            payload: vec![0; layout.payload_size],
            layout,
            region,
            generation: 0,
            _lock: lock,
        };
        // Continue from the last complete publish, so a restarted writer keeps the values and
        // the generation count of its predecessor.
        if let Some(sample) = writer.read_latest() {
            writer.payload = sample.payload;
            writer.generation = sample.generation;
        }
        Ok(writer)
    }

    fn read_latest(&self) -> Option<Sample> {
        read_slot(&self.region, &self.layout, &mut Vec::new()).ok()
    }

    pub fn layout(&self) -> &GroupLayout {
        &self.layout
    }

    /// Publishes a new version. `update` starts from the last published values. If it fails,
    /// nothing is published. If the process dies inside `update`, readers keep seeing the
    /// previous version, and the next writer continues from it.
    pub fn publish<T>(
        &mut self,
        quality: Published,
        update: impl FnOnce(&mut PayloadMut) -> Result<T, String>,
    ) -> Result<T, String> {
        if self.region.retired() {
            return Err(BusError::Retired.to_string());
        }
        let latest = self.region.word(H_LATEST).load(Ordering::Relaxed) as usize % SLOTS;
        let slot = self.region.slot((latest + 1) % SLOTS);
        let seq = self.region.word(slot + S_SEQ);
        // An odd number means an earlier writer died here; step past it.
        let start = (seq.load(Ordering::Relaxed) + 1) & !1;
        seq.store(start + 1, Ordering::Relaxed);
        fence(Ordering::Release);
        let mut next = self.payload.clone();
        let result = update(&mut PayloadMut {
            layout: &self.layout,
            bytes: &mut next,
        });
        let value = match result {
            Ok(value) => value,
            Err(error) => {
                // Close the slot again. It holds no new data and `latest` does not point to it.
                seq.store(start + 2, Ordering::Release);
                return Err(error);
            }
        };
        let generation = self.generation + 1;
        let published = now_ns();
        let put = |offset: usize, value: u32| {
            self.region
                .word(slot + offset)
                .store(value, Ordering::Relaxed)
        };
        put(S_QUALITY, quality as u32);
        put(S_GENERATION, generation as u32);
        put(S_GENERATION + 4, (generation >> 32) as u32);
        put(S_PUBLISHED, published as u32);
        put(S_PUBLISHED + 4, (published >> 32) as u32);
        for (i, chunk) in next.chunks(4).enumerate() {
            put(
                SLOT_HEADER + i * 4,
                u32::from_ne_bytes(chunk.try_into().unwrap()),
            );
        }
        seq.store(start + 2, Ordering::Release);
        self.region
            .word(H_LATEST)
            .store(((latest + 1) % SLOTS) as u32, Ordering::Release);
        self.payload = next;
        self.generation = generation;
        Ok(value)
    }

    /// Publishes the current values again, so readers see the owner is alive.
    pub fn refresh(&mut self, quality: Published) -> Result<(), String> {
        self.publish(quality, |_| Ok(()))
    }
}

/// One consistent version of a group, as a reader sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    /// Number of publishes since the region was created. 0 means never written.
    pub generation: u64,
    /// When it was published, on [`now_ns`]'s clock.
    pub published_ns: u64,
    pub quality: Quality,
    /// Milliseconds since it was published, when it was read.
    pub age_ms: u64,
    /// False when the writer was busy on every attempt and this is the previous sample.
    pub fresh: bool,
    pub payload: Vec<u8>,
}

impl Sample {
    pub fn values<'a>(&'a self, layout: &'a GroupLayout) -> Payload<'a> {
        Payload {
            layout,
            bytes: &self.payload,
        }
    }
}

/// Copies the latest slot. Returns `Err(())` when the writer changed it during the copy on
/// every attempt.
fn read_slot<M: std::ops::Deref<Target = [u8]>>(
    region: &Region<M>,
    layout: &GroupLayout,
    scratch: &mut Vec<u8>,
) -> Result<Sample, ()> {
    scratch.resize(region.payload_size, 0);
    for _ in 0..READ_ATTEMPTS {
        let latest = region.word(H_LATEST).load(Ordering::Acquire) as usize % SLOTS;
        let slot = region.slot(latest);
        let seq = region.word(slot + S_SEQ);
        let before = seq.load(Ordering::Acquire);
        if before & 1 == 1 {
            std::hint::spin_loop();
            continue;
        }
        let get = |offset: usize| region.word(slot + offset).load(Ordering::Relaxed);
        let quality = get(S_QUALITY);
        let generation = u64::from(get(S_GENERATION)) | (u64::from(get(S_GENERATION + 4)) << 32);
        let published = u64::from(get(S_PUBLISHED)) | (u64::from(get(S_PUBLISHED + 4)) << 32);
        for (i, chunk) in scratch.chunks_mut(4).enumerate() {
            chunk.copy_from_slice(&get(SLOT_HEADER + i * 4).to_ne_bytes());
        }
        fence(Ordering::Acquire);
        if seq.load(Ordering::Relaxed) != before {
            std::hint::spin_loop();
            continue;
        }
        let age_ms = now_ns().saturating_sub(published) / 1_000_000;
        let quality = if generation == 0 {
            Quality::Init
        } else if age_ms > layout.group.stale_ms {
            Quality::Stale
        } else if quality == Published::Bad as u32 {
            Quality::Bad
        } else {
            Quality::Good
        };
        return Ok(Sample {
            generation,
            published_ns: published,
            quality,
            age_ms,
            fresh: true,
            payload: scratch.clone(),
        });
    }
    Err(())
}

/// Reads a group. Any number of readers may be open; they never block the writer.
pub struct Reader {
    layout: GroupLayout,
    region: Region<Mmap>,
    previous: Option<Sample>,
    scratch: Vec<u8>,
}

impl Reader {
    pub fn open(dir: &Path, layout: &Layout, group: &str) -> Result<Self, BusError> {
        let layout = layout.group(group).map_err(BusError::Layout)?;
        let file = File::open(region_path(dir, &layout.group.name))?;
        // SAFETY: as in `create`; the mapping is read-only.
        let map = unsafe { Mmap::map(&file)? };
        let region = Region::verify(map, &layout)?;
        if region.retired() {
            return Err(BusError::Retired);
        }
        Ok(Self {
            layout,
            region,
            previous: None,
            scratch: Vec::new(),
        })
    }

    pub fn layout(&self) -> &GroupLayout {
        &self.layout
    }

    /// The latest consistent version. If the writer was busy on every attempt, the previous
    /// sample is returned with `fresh: false` and its age and quality updated. Never waits.
    pub fn read(&mut self) -> Result<Sample, BusError> {
        if self.region.retired() {
            return Err(BusError::Retired);
        }
        match read_slot(&self.region, &self.layout, &mut self.scratch) {
            Ok(sample) => {
                self.previous = Some(sample.clone());
                Ok(sample)
            }
            Err(()) => {
                let mut sample = self.previous.clone().unwrap_or(Sample {
                    generation: 0,
                    published_ns: 0,
                    quality: Quality::Init,
                    age_ms: 0,
                    fresh: false,
                    payload: vec![0; self.layout.payload_size],
                });
                sample.fresh = false;
                if sample.generation > 0 {
                    sample.age_ms = now_ns().saturating_sub(sample.published_ns) / 1_000_000;
                    if sample.age_ms > self.layout.group.stale_ms {
                        sample.quality = Quality::Stale;
                    }
                }
                Ok(sample)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::Value;

    fn layout() -> Layout {
        Layout::parse(
            r#"{"format":1,"groups":[{"name":"Weather","owner":"script.weather","period_ms":10,"stale_ms":40,
            "signals":[{"name":"Temp","type":"REAL"},{"name":"Station","type":"STRING","length":8}]}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn a_new_region_reads_as_init_with_zero_values() {
        let dir = tempfile::tempdir().unwrap();
        create_all(dir.path(), &layout()).unwrap();
        let mut reader = Reader::open(dir.path(), &layout(), "weather").unwrap();
        let sample = reader.read().unwrap();
        assert_eq!((sample.generation, sample.quality), (0, Quality::Init));
        let group = reader.layout().clone();
        assert_eq!(sample.values(&group).get("Temp").unwrap(), Value::Real(0.0));
        assert_eq!(
            sample.values(&group).get("Station").unwrap(),
            Value::Text(String::new())
        );
    }

    #[test]
    fn published_values_reach_readers_and_become_stale_without_refresh() {
        let dir = tempfile::tempdir().unwrap();
        create_all(dir.path(), &layout()).unwrap();
        let mut writer = Writer::open(dir.path(), &layout(), "Weather", "script.weather").unwrap();
        let mut reader = Reader::open(dir.path(), &layout(), "Weather").unwrap();
        writer
            .publish(Published::Good, |p| {
                p.set("Temp", Value::Real(-4.5))?;
                p.set("Station", Value::Text("Blindern".into()))
            })
            .unwrap();
        let sample = reader.read().unwrap();
        assert_eq!((sample.generation, sample.quality), (1, Quality::Good));
        assert!(sample.fresh);
        let group = reader.layout().clone();
        assert_eq!(
            sample.values(&group).get("Temp").unwrap(),
            Value::Real(-4.5)
        );
        writer.publish(Published::Bad, |_| Ok(())).unwrap();
        let sample = reader.read().unwrap();
        assert_eq!((sample.generation, sample.quality), (2, Quality::Bad));
        assert_eq!(
            sample.values(&group).get("Station").unwrap(),
            Value::Text("Blindern".into()),
            "a publish starts from the previous values"
        );
        std::thread::sleep(std::time::Duration::from_millis(60));
        assert_eq!(reader.read().unwrap().quality, Quality::Stale);
        writer.refresh(Published::Good).unwrap();
        assert_eq!(reader.read().unwrap().quality, Quality::Good);
    }

    #[test]
    fn a_failed_update_publishes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        create_all(dir.path(), &layout()).unwrap();
        let mut writer = Writer::open(dir.path(), &layout(), "Weather", "script.weather").unwrap();
        let mut reader = Reader::open(dir.path(), &layout(), "Weather").unwrap();
        writer
            .publish(Published::Good, |p| p.set("Temp", Value::Real(1.0)))
            .unwrap();
        let error = writer
            .publish(Published::Good, |p| {
                p.set("Temp", Value::Real(2.0))?;
                p.set("Station", Value::Text("far too long".into()))
            })
            .unwrap_err();
        assert!(error.contains("does not fit"));
        let sample = reader.read().unwrap();
        let group = reader.layout().clone();
        assert_eq!(sample.generation, 1);
        assert_eq!(sample.values(&group).get("Temp").unwrap(), Value::Real(1.0));
        // Every slot can still be written after the failed attempt.
        for i in 0..5 {
            writer
                .publish(Published::Good, |p| {
                    p.set("Temp", Value::Real(f64::from(i)))
                })
                .unwrap();
        }
        assert_eq!(reader.read().unwrap().generation, 6);
    }

    #[test]
    fn only_the_owner_and_only_one_writer_may_publish() {
        let dir = tempfile::tempdir().unwrap();
        create_all(dir.path(), &layout()).unwrap();
        assert!(matches!(
            Writer::open(dir.path(), &layout(), "Weather", "runtime"),
            Err(BusError::Layout(_))
        ));
        let first = Writer::open(dir.path(), &layout(), "Weather", "script.weather").unwrap();
        assert!(matches!(
            Writer::open(dir.path(), &layout(), "Weather", "script.weather"),
            Err(BusError::Busy(_))
        ));
        drop(first);
        Writer::open(dir.path(), &layout(), "Weather", "script.weather").unwrap();
    }

    #[test]
    fn a_reader_keeps_the_previous_sample_while_the_writer_is_mid_publish() {
        let dir = tempfile::tempdir().unwrap();
        create_all(dir.path(), &layout()).unwrap();
        let mut writer = Writer::open(dir.path(), &layout(), "Weather", "script.weather").unwrap();
        let mut reader = Reader::open(dir.path(), &layout(), "Weather").unwrap();
        writer
            .publish(Published::Good, |p| p.set("Temp", Value::Real(3.0)))
            .unwrap();
        assert!(reader.read().unwrap().fresh);
        // Simulate a writer caught in the middle of rewriting the slot readers point to.
        let latest = writer.region.word(H_LATEST).load(Ordering::Relaxed) as usize;
        let seq = writer.region.word(writer.region.slot(latest) + S_SEQ);
        seq.fetch_add(1, Ordering::Release);
        let sample = reader.read().unwrap();
        assert!(!sample.fresh);
        assert_eq!(sample.generation, 1);
        let group = reader.layout().clone();
        assert_eq!(sample.values(&group).get("Temp").unwrap(), Value::Real(3.0));
        seq.fetch_add(1, Ordering::Release);
        assert!(reader.read().unwrap().fresh);
    }

    #[test]
    fn regions_are_kept_when_they_match_and_replaced_when_the_layout_changes() {
        let dir = tempfile::tempdir().unwrap();
        create_all(dir.path(), &layout()).unwrap();
        {
            let mut writer =
                Writer::open(dir.path(), &layout(), "Weather", "script.weather").unwrap();
            writer
                .publish(Published::Good, |p| p.set("Temp", Value::Real(7.0)))
                .unwrap();
        }
        create_all(dir.path(), &layout()).unwrap();
        let mut reader = Reader::open(dir.path(), &layout(), "Weather").unwrap();
        assert_eq!(
            reader.read().unwrap().generation,
            1,
            "matching region is kept"
        );
        drop(reader);
        let changed = Layout::parse(
            r#"{"format":1,"groups":[{"name":"Weather","owner":"script.weather","period_ms":10,"stale_ms":40,
            "signals":[{"name":"Temp","type":"LREAL"}]}]}"#,
        )
        .unwrap();
        assert!(matches!(
            Reader::open(dir.path(), &changed, "Weather"),
            Err(BusError::Mismatch(_))
        ));
        create_all(dir.path(), &changed).unwrap();
        let mut reader = Reader::open(dir.path(), &changed, "Weather").unwrap();
        assert_eq!(reader.read().unwrap().quality, Quality::Init);
        assert!(Reader::open(dir.path(), &layout(), "Weather").is_err());
    }

    #[test]
    fn a_layout_change_is_refused_while_the_writer_is_active() {
        let dir = tempfile::tempdir().unwrap();
        create_all(dir.path(), &layout()).unwrap();
        let _writer = Writer::open(dir.path(), &layout(), "Weather", "script.weather").unwrap();
        let changed = Layout::parse(
            r#"{"format":1,"groups":[{"name":"Weather","owner":"script.weather","period_ms":10,"stale_ms":40,
            "signals":[{"name":"Temp","type":"LREAL"}]}]}"#,
        )
        .unwrap();
        assert!(matches!(
            create_all(dir.path(), &changed),
            Err(BusError::Busy(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn open_readers_learn_that_their_region_was_replaced() {
        let dir = tempfile::tempdir().unwrap();
        create_all(dir.path(), &layout()).unwrap();
        let mut old = Reader::open(dir.path(), &layout(), "Weather").unwrap();
        let changed = Layout::parse(
            r#"{"format":1,"groups":[{"name":"Weather","owner":"script.weather","period_ms":10,"stale_ms":40,
            "signals":[{"name":"Temp","type":"LREAL"}]}]}"#,
        )
        .unwrap();
        create_all(dir.path(), &changed).unwrap();
        assert!(matches!(old.read(), Err(BusError::Retired)));
    }
}
