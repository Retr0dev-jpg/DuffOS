//! A volume without a single free block.

use super::raw::{BLOCK, EXTENTS, EXTENTS_HERE, FIRST_EXTENT, Raw, SIZE, extents_of, put_u32};

/// Gives a file every block that is free, those too that the driver keeps aside: this is how
/// full a volume can be that an older version has filled. Nobody reads what is in them.
pub fn fill_up(raw: &mut Raw, file: u32) {
    /// How many extents are in a node, and in an extent block.
    const IN_NODE: usize = 14;
    const IN_BLOCK: usize = 509;
    let map = raw.field(36);
    assert_eq!(raw.field(40), 1, "the volume is larger than one block of the map can say");
    let is_free = |number: &u32| raw.block(map)[16 + *number as usize / 8] >> (number % 8) & 1 == 0;
    let mut free: Vec<u32> = (raw.field(60)..raw.field(24) - 1).filter(is_free).collect();
    let old = extents_of(raw, file);
    assert!(old.1.is_empty());
    let mut blocks = Vec::new();
    let extents = loop {
        let mut extents = old.0.clone();
        for number in &free {
            match extents.last_mut() {
                Some((start, count)) if *start + *count == *number => *count += 1,
                _ => extents.push((*number, 1)),
            }
        }
        if extents.len().saturating_sub(IN_NODE).div_ceil(IN_BLOCK) <= blocks.len() {
            break extents;
        }
        blocks.push(free.pop().unwrap());
    };
    raw.change_block(map, |map| {
        for number in free.iter().chain(&blocks) {
            map[16 + *number as usize / 8] |= 1 << (number % 8);
        }
    });
    let put = |bytes: &mut [u8], extents: &[(u32, u32)]| {
        for (index, (start, count)) in extents.iter().enumerate() {
            put_u32(bytes, index * 8, *start);
            put_u32(bytes, index * 8 + 4, *count);
        }
    };
    let (here, more) = extents.split_at(extents.len().min(IN_NODE));
    for (index, extents) in more.chunks(IN_BLOCK).enumerate() {
        raw.change_block(blocks[index], |block| {
            block.fill(0);
            block[4..8].copy_from_slice(b"DEXT");
            put_u32(block, 8, file);
            put_u32(block, 12, index as u32);
            put_u32(block, 16, blocks.get(index + 1).copied().unwrap_or(0));
            put_u32(block, 20, extents.len() as u32);
            put(&mut block[24..], extents);
        });
    }
    let size = extents.iter().map(|(_, count)| *count as u64).sum::<u64>() * BLOCK as u64;
    raw.change_node(file, |node| {
        node[SIZE..SIZE + 8].copy_from_slice(&size.to_le_bytes());
        put_u32(node, 48, blocks.first().copied().unwrap_or(0));
        put_u32(node, EXTENTS, extents.len() as u32);
        node[EXTENTS_HERE] = here.len() as u8;
        put(&mut node[FIRST_EXTENT..], here);
    });
}
