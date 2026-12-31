//! The record of the sends' restarts (wire.rs in proto), in the memory of D3, which a restart
//! doesn't clear. It isn't cached (protection.rs). After a power-on it holds anything, so it
//! counts only with its mark.

use shokado_proto::wire::Record;

use crate::chip::{read, write};

const AT: u32 = 0x3800_0000;
/// Change it to forget what an earlier program left.
const MARK: u32 = 0x5345_0001;
/// The words after the mark, as [`Record`] has them. start.rs writes the fault and its place.
const WORDS: u32 = AT + 4;

pub fn load() -> Record {
    if read(AT) != MARK {
        save(&Record::default());
        write(AT, MARK);
    }
    let word = |n: u32| read(WORDS + n * 4);
    Record {
        strikes: word(0),
        step: word(1),
        died_at: word(2),
        fault: word(3),
        at: word(4),
    }
}

pub fn save(record: &Record) {
    let words = [
        record.strikes,
        record.step,
        record.died_at,
        record.fault,
        record.at,
    ];
    for (n, word) in words.into_iter().enumerate() {
        write(WORDS + n as u32 * 4, word);
    }
}
