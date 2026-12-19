//! The process image: the runtime's copy of inputs, outputs and markers, exchanged with the
//! program's located variables once per scan.
use crate::program::{Area, Located, Width};

/// Largest byte address plus an LWORD.
pub const AREA_BYTES: usize = u16::MAX as usize + 1 + 8;

pub struct ProcessImage {
    pub inputs: Vec<u8>,
    pub outputs: Vec<u8>,
    pub memory: Vec<u8>,
}

impl Default for ProcessImage {
    fn default() -> Self {
        Self {
            inputs: vec![0; AREA_BYTES],
            outputs: vec![0; AREA_BYTES],
            memory: vec![0; AREA_BYTES],
        }
    }
}

impl ProcessImage {
    fn area(&mut self, area: Area) -> &mut [u8] {
        match area {
            Area::Input => &mut self.inputs,
            Area::Output => &mut self.outputs,
            Area::Memory => &mut self.memory,
        }
    }

    /// Before a task: inputs and markers go from the image to the program.
    ///
    /// # Safety
    /// Every `pointer` must be valid for `width.bytes()` bytes and not used concurrently.
    pub unsafe fn to_program(&mut self, located: &[Located]) {
        self.copy_in(located.iter());
    }

    /// As [`Self::to_program`] for some of the located variables.
    ///
    /// # Safety
    /// As for [`Self::to_program`].
    pub unsafe fn copy_in<'a>(&mut self, located: impl Iterator<Item = &'a Located>) {
        for var in located.filter(|v| v.area != Area::Output) {
            let image = self.area(var.area);
            let at = var.offset();
            if var.width == Width::Bit {
                *var.pointer = (image[at] >> var.bit) & 1;
            } else {
                std::ptr::copy_nonoverlapping(image[at..].as_ptr(), var.pointer, var.width.bytes());
            }
        }
    }

    /// Outputs from the image into the program, for outputs a Modbus client wrote
    /// (runtime v0.22.0): otherwise the program would put its own value back after its run.
    ///
    /// # Safety
    /// As for [`Self::to_program`].
    pub unsafe fn outputs_in<'a>(&mut self, located: impl Iterator<Item = &'a Located>) {
        for var in located.filter(|v| v.area == Area::Output) {
            let image = &self.outputs;
            let at = var.offset();
            if var.width == Width::Bit {
                *var.pointer = (image[at] >> var.bit) & 1;
            } else {
                std::ptr::copy_nonoverlapping(image[at..].as_ptr(), var.pointer, var.width.bytes());
            }
        }
    }

    /// After a task: outputs and markers go from the program to the image.
    ///
    /// # Safety
    /// As for [`Self::to_program`].
    pub unsafe fn from_program(&mut self, located: &[Located]) {
        self.copy_out(located.iter());
    }

    /// As [`Self::from_program`] for some of the located variables.
    ///
    /// # Safety
    /// As for [`Self::to_program`].
    pub unsafe fn copy_out<'a>(&mut self, located: impl Iterator<Item = &'a Located>) {
        for var in located.filter(|v| v.area != Area::Input) {
            let image = self.area(var.area);
            let at = var.offset();
            if var.width == Width::Bit {
                let mask = 1u8 << var.bit;
                if *var.pointer != 0 {
                    image[at] |= mask;
                } else {
                    image[at] &= !mask;
                }
            } else {
                std::ptr::copy_nonoverlapping(
                    var.pointer,
                    image[at..].as_mut_ptr(),
                    var.width.bytes(),
                );
            }
        }
    }
}

/// The raw value of a located variable in the program, to see whether a task changed it.
///
/// # Safety
/// As for [`ProcessImage::to_program`].
pub unsafe fn value(var: &Located) -> u64 {
    let mut bytes = [0u8; 8];
    std::ptr::copy_nonoverlapping(var.pointer, bytes.as_mut_ptr(), var.width.bytes());
    u64::from_le_bytes(bytes)
}

/// Reads a bit from an area, for example input `%IX2.5` is `bit(&inputs, 2, 5)`.
pub fn bit(area: &[u8], byte: usize, bit: u8) -> bool {
    area[byte] >> bit & 1 == 1
}

/// Sets a bit in an area.
pub fn set_bit(area: &mut [u8], byte: usize, bit: u8, value: bool) {
    if value {
        area[byte] |= 1 << bit;
    } else {
        area[byte] &= !(1 << bit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_and_words_move_between_image_and_program() {
        let mut storage = Box::new([0u8; 4]);
        let located = [
            Located {
                area: Area::Input,
                width: Width::Bit,
                byte: 1,
                bit: 3,
                pointer: storage[0..].as_mut_ptr(),
            },
            Located {
                area: Area::Output,
                width: Width::Bit,
                byte: 0,
                bit: 7,
                pointer: storage[1..].as_mut_ptr(),
            },
            Located {
                area: Area::Memory,
                width: Width::Word,
                byte: 4,
                bit: 0,
                pointer: storage[2..].as_mut_ptr(),
            },
        ];
        let mut image = ProcessImage::default();
        set_bit(&mut image.inputs, 1, 3, true);
        // %MW4 is bytes 8 and 9.
        image.memory[8..10].copy_from_slice(&0x1234u16.to_le_bytes());
        // Like the runtime, touch the program's storage only through the located pointers.
        unsafe {
            image.to_program(&located);
            assert_eq!(*located[0].pointer, 1);
            let word = located[2].pointer;
            assert_eq!(u16::from_le_bytes([*word, *word.add(1)]), 0x1234);
            *located[1].pointer = 1;
            word.copy_from_nonoverlapping(0x5678u16.to_le_bytes().as_ptr(), 2);
        }
        image.outputs[0] = 0b0000_0001;
        unsafe { image.from_program(&located) };
        assert_eq!(
            image.outputs[0], 0b1000_0001,
            "other bits in the byte are kept"
        );
        assert_eq!(&image.memory[8..10], &0x5678u16.to_le_bytes());
        unsafe {
            *located[1].pointer = 0;
            image.from_program(&located);
        }
        assert_eq!(image.outputs[0], 0b0000_0001);
        assert!(!bit(&image.outputs, 0, 7));
    }
}
