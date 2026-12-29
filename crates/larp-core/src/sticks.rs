// GIMZZY - modified build. SPDX-License-Identifier: GPL-3.0-or-later
//! How many RAM modules the PC has, from the firmware's own table (SMBIOS,
//! type 17). Parsing only: each caller reads the table itself. The launcher
//! takes this file by its path (`launcher/app/src/lib.rs`).

/// What the table says of the RAM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sticks {
    /// Slots that hold memory.
    pub count: usize,
    /// All of them are modules a player can take out (DIMM or SO-DIMM), not
    /// chips soldered to the board.
    pub removable: bool,
}

impl Sticks {
    /// One module in a slot: the memory runs on one channel.
    pub fn alone(self) -> bool {
        self.count == 1 && self.removable
    }
}

/// `table`: the structures, without the header Windows puts before them.
/// `None`: the table lists no memory.
pub fn sticks(table: &[u8]) -> Option<Sticks> {
    let (mut count, mut removable, mut at) = (0, true, 0);
    while let Some(&[kind, length]) = table.get(at..at + 2) {
        let length = usize::from(length);
        // 127 ends the table; a structure is never shorter than its header.
        if kind == 127 || length < 4 {
            break;
        }
        let Some(entry) = table.get(at..at + length) else { break };
        // A memory slot whose size is not 0: it holds a module. Its form is
        // 9 (DIMM) or 13 (SO-DIMM) when it can be taken out.
        if kind == 17 && length > 0x0E && entry[0x0C..0x0E] != [0, 0] {
            count += 1;
            removable &= matches!(entry[0x0E], 0x09 | 0x0D);
        }
        // The structure's strings follow it, ended by an empty one.
        let Some(end) = table[at + length..].windows(2).position(|w| w == [0, 0]) else { break };
        at += length + end + 2;
    }
    (count > 0).then_some(Sticks { count, removable })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIMM: u8 = 0x09;
    const SODIMM: u8 = 0x0D;
    const CHIPS: u8 = 0x0B;

    /// One structure with its strings.
    fn entry(kind: u8, body: &[u8], strings: &[&str]) -> Vec<u8> {
        let mut out = vec![kind, 4 + body.len() as u8, 0, 0];
        out.extend_from_slice(body);
        for s in strings {
            out.extend_from_slice(s.as_bytes());
            out.push(0);
        }
        if strings.is_empty() {
            out.push(0);
        }
        out.push(0);
        out
    }

    /// A slot: `mb` is 0 for an empty one.
    fn slot(mb: u16, form: u8) -> Vec<u8> {
        let mut body = [0u8; 17];
        body[0x0C - 4..0x0E - 4].copy_from_slice(&mb.to_le_bytes());
        body[0x0E - 4] = form;
        entry(17, &body, &["DIMM_A1", "BANK 0"])
    }

    fn table(parts: &[Vec<u8>]) -> Vec<u8> {
        let mut all = entry(0, &[1, 2], &["vendor", "version"]);
        parts.iter().for_each(|p| all.extend_from_slice(p));
        all.extend(entry(127, &[], &[]));
        all
    }

    #[test]
    fn a_single_module_is_alone() {
        let found = sticks(&table(&[slot(0, DIMM), slot(16384, DIMM), slot(0, DIMM), slot(0, DIMM)])).unwrap();
        assert_eq!(found, Sticks { count: 1, removable: true });
        assert!(found.alone());
        assert!(sticks(&table(&[slot(8192, SODIMM)])).unwrap().alone());
    }

    #[test]
    fn two_modules_are_not() {
        let found = sticks(&table(&[slot(16384, DIMM), slot(16384, DIMM)])).unwrap();
        assert_eq!(found, Sticks { count: 2, removable: true });
        assert!(!found.alone());
    }

    #[test]
    fn soldered_memory_is_never_called_a_single_stick() {
        assert!(!sticks(&table(&[slot(16384, CHIPS)])).unwrap().alone());
    }

    #[test]
    fn a_table_without_memory_or_cut_short_says_nothing() {
        assert_eq!(sticks(&table(&[])), None);
        assert_eq!(sticks(&table(&[slot(0, DIMM)])), None);
        assert_eq!(sticks(&[]), None);
        let whole = table(&[slot(16384, DIMM)]);
        for cut in 0..whole.len() {
            let _ = sticks(&whole[..cut]);
        }
    }
}
