//! What is written to a machine's disks before it runs, in pieces that one order takes.
//!
//! A point has up to 3 MiB of a machine's disks beside their layers, and every save after it has
//! what they got since. All of that in one order was more than a message may be: the storage server
//! refused it as often as it was sent, and the machine never ran.

use crate::link::Written;

/// So many bytes go with one order: half of what a message may have.
const MOST: usize = 2 << 20;
/// What one that has hardly any bytes counts for, as a message names where it is.
const EACH: usize = 64;
/// A disk is written by whole sectors, and one of ours by whole blocks of the machine.
const BLOCK: usize = 4096;

/// The writes in their order, as rows of at most [`MOST`] bytes each.
pub(super) fn pieces(writes: Vec<Written>) -> Vec<Vec<Written>> {
    let (mut all, mut has) = (vec![Vec::new()], 0);
    for write in writes {
        let Written {
            mut at,
            data,
            zeros,
        } = write;
        let mut rest = data.as_slice();
        loop {
            if has + EACH + rest.len().min(BLOCK) > MOST {
                all.push(Vec::new());
                has = 0;
            }
            let room = (MOST - has - EACH) / BLOCK * BLOCK;
            let (now, later) = rest.split_at(rest.len().min(room));
            has += EACH + now.len();
            if let Some(last) = all.last_mut() {
                last.push(Written {
                    at,
                    data: now.to_vec(),
                    zeros,
                });
            }
            (at, rest) = (at + now.len() as u64, later);
            if rest.is_empty() {
                break;
            }
        }
    }
    all.retain(|piece| !piece.is_empty());
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(at: u64, data: Vec<u8>) -> Written {
        Written { at, data, zeros: 0 }
    }

    /// A disk of 32 MiB with these on it, in this order.
    fn disk<'a>(writes: impl IntoIterator<Item = &'a Written>) -> Vec<u8> {
        let mut disk = vec![7; 32 << 20];
        for write in writes {
            let at = usize::try_from(write.at).expect("it fits");
            disk[at..at + write.data.len()].copy_from_slice(&write.data);
            let zeros = usize::try_from(write.zeros).expect("it fits");
            disk[at + write.data.len()..][..zeros].fill(0);
        }
        disk
    }

    #[test]
    fn many_writes_go_in_rows_that_a_message_takes_and_make_the_same_disk() {
        let mut writes: Vec<Written> = (0..600u32)
            .map(|one| written(u64::from(one * 7919 % 1000) * 4096, vec![one as u8; 12288]))
            .collect();
        // One larger than a row, and zeros over what was written before.
        writes.push(written(
            3 << 20,
            (0..5 << 20).map(|one: u32| (one >> 9) as u8).collect(),
        ));
        writes.push(Written {
            at: 1 << 20,
            data: Vec::new(),
            zeros: 3 << 20,
        });
        writes.push(written(2 << 20, vec![9; 512]));
        let was = disk(&writes);
        let rows = pieces(writes);
        assert!(rows.len() > 5);
        for row in &rows {
            let bytes: usize = row.iter().map(|one| one.data.len() + EACH).sum();
            assert!(bytes <= MOST, "{bytes} bytes in a row");
            for one in row {
                assert!(one.at % 512 == 0 && one.data.len() % 512 == 0, "{one:?}");
            }
        }
        assert!(disk(rows.iter().flatten()) == was, "the same disk");
    }

    #[test]
    fn what_a_point_has_of_all_disks_is_one_message_however_many_they_are() {
        for disks in 0..40 {
            let all = super::super::most_beside(disks) * disks as u64;
            assert!(all <= 3 << 20, "{disks} disks have {all} bytes");
        }
    }

    #[test]
    fn few_writes_are_one_row_and_none_are_none() {
        let writes = vec![written(0, vec![1; 512]), written(8192, vec![2; 4096])];
        assert_eq!(pieces(writes.clone()), [writes]);
        assert!(pieces(Vec::new()).is_empty());
    }
}
