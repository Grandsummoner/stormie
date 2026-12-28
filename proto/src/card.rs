//! What an SD card says about itself, and which filesystem is on it.

pub const BLOCK: usize = 512;
pub type Block = [u8; BLOCK];

/// How many blocks the card has, from its CSD register, highest bits first. None for cards
/// up to 2 GB, which count differently.
pub fn block_count(csd: [u32; 4]) -> Option<u32> {
    let size = (csd[1] & 0x3F) << 16 | csd[2] >> 16;
    (csd[0] >> 30 == 1).then(|| (size + 1) * 1024)
}

/// The five letters of the card's name, from its CID register.
pub fn name(cid: [u32; 4]) -> [u8; 5] {
    let [second, third, fourth, fifth] = cid[1].to_be_bytes();
    [cid[0] as u8, second, third, fourth, fifth]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filesystem {
    ExFat,
    Fat32,
    Other,
}

impl Filesystem {
    pub fn name(self) -> &'static str {
        match self {
            Self::ExFat => "exFAT",
            Self::Fat32 => "FAT32",
            Self::Other => "unknown",
        }
    }
}

/// Is this the first block of a filesystem?
pub fn filesystem(block: &Block) -> Filesystem {
    if block[510..] != [0x55, 0xAA] {
        Filesystem::Other
    } else if block[3..11] == *b"EXFAT   " {
        Filesystem::ExFat
    } else if block[82..90] == *b"FAT32   " {
        Filesystem::Fat32
    } else {
        Filesystem::Other
    }
}

/// Where the first partition starts, if the card's first block is a partition table.
pub fn first_partition(block: &Block) -> Option<u32> {
    let entry = &block[446..462];
    let start = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]);
    // The first byte is 80 or 00, and type 0 means empty.
    let good = block[510..] == [0x55, 0xAA] && entry[0] & 0x7F == 0 && entry[4] != 0;
    (good && start != 0).then_some(start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers() {
        // A 32 GB card.
        let csd = [0x400E_0032, 0x5B59_0000, 0xEE7F_7F80, 0x0A40_4000];
        assert_eq!(block_count(csd), Some((0xEE7F + 1) * 1024));
        let large = [0x400E_0032, 0x5B59_0003, 0xB8AB_7F80, 0x0A40_4000];
        assert_eq!(block_count(large), Some((0x3_B8AB + 1) * 1024));
        assert_eq!(block_count([0x002E_0032, 0, 0, 0]), None);
        let cid = [0x0353_4453, 0x4433_3247, 0x8012_3456, 0x7800_C700];
        assert_eq!(&name(cid), b"SD32G");
    }

    #[test]
    fn filesystems() {
        let mut table = [0; BLOCK];
        assert_eq!(first_partition(&table), None);
        table[510..].copy_from_slice(&[0x55, 0xAA]);
        assert_eq!(first_partition(&table), None);
        table[446 + 4] = 0x0C;
        table[446 + 8..446 + 12].copy_from_slice(&2048u32.to_le_bytes());
        assert_eq!(first_partition(&table), Some(2048));
        assert_eq!(filesystem(&table), Filesystem::Other);

        let mut boot = [0; BLOCK];
        boot[82..90].copy_from_slice(b"FAT32   ");
        assert_eq!(filesystem(&boot), Filesystem::Other);
        boot[510..].copy_from_slice(&[0x55, 0xAA]);
        assert_eq!(filesystem(&boot), Filesystem::Fat32);
        boot[3..11].copy_from_slice(b"EXFAT   ");
        assert_eq!(filesystem(&boot), Filesystem::ExFat);
    }
}
