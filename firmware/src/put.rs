//! A file for the card on its way in over USB. It arrives where files are read to, in the
//! big memory, and is only saved once all of it is there and undamaged.

use shokado_proto::{crc32, Path};

use crate::files::{FILE, FILE_MAX};
use crate::mmio::write;
use crate::screen;

const NO_DATA_TIMEOUT_MS: u32 = 3_000;

pub struct Put {
    len: usize,
    pub crc: u32,
    got: usize,
    last_data: u32,
    pub path: Path,
    /// A file that is there already may be replaced.
    pub replace: bool,
}

impl Put {
    pub fn begin(
        len: u32,
        crc: u32,
        path: Path,
        replace: bool,
        now: u32,
    ) -> Result<Self, &'static str> {
        if len == 0 || u64::from(len) > FILE_MAX {
            return Err("the file is empty or over 64 MB");
        }
        // Screen start also starts the memory the file arrives in.
        if !screen::started() {
            return Err("the big memory is off, start it with: screen");
        }
        // The memory checks what it holds against what was written, so write all of it
        // in whole words first.
        for at in (0..len).step_by(4) {
            write(FILE + at, 0);
        }
        Ok(Self {
            len: len as usize,
            crc,
            got: 0,
            last_data: now,
            path,
            replace,
        })
    }

    fn bytes(&self) -> &'static mut [u8] {
        // Safe: the memory runs, the size is limited, and it is only borrowed briefly.
        unsafe { core::slice::from_raw_parts_mut(FILE as *mut u8, self.len) }
    }

    /// Takes what it needs from `data` and returns how much that was.
    pub fn push(&mut self, data: &[u8], now: u32) -> usize {
        let n = data.len().min(self.len - self.got);
        self.bytes()[self.got..self.got + n].copy_from_slice(&data[..n]);
        self.got += n;
        self.last_data = now;
        n
    }

    pub fn complete(&self) -> bool {
        self.got == self.len
    }

    pub fn timed_out(&self, now: u32) -> bool {
        now.wrapping_sub(self.last_data) > NO_DATA_TIMEOUT_MS
    }

    /// The file, if it arrived undamaged.
    pub fn data(&self) -> Result<&'static [u8], &'static str> {
        let data = self.bytes();
        if !self.complete() || crc32(data) != self.crc {
            return Err("wrong checksum");
        }
        Ok(data)
    }
}
