//! Original synthetic FIT messages, built in memory. All fields are little-endian.
fn crc(data: &[u8]) -> u16 {
    let mut c = 0u16;
    for b in data {
        c ^= u16::from(*b);
        for _ in 0..8 {
            c = (c >> 1) ^ if c & 1 == 1 { 0xa001 } else { 0 };
        }
    }
    c
}

fn define(bytes: &mut Vec<u8>, id: u8, global: u16, fields: &[[u8; 3]]) {
    bytes.extend([0x40 | id, 0, 0]);
    bytes.extend(global.to_le_bytes());
    bytes.push(fields.len() as u8);
    bytes.extend(fields.iter().flatten());
}

pub fn file(kind: u8) -> Vec<u8> {
    let mut d = Vec::new();
    define(&mut d, 0, 0, &[[0, 1, 0], [3, 4, 0x8c], [4, 4, 0x86]]);
    d.extend([0, kind]);
    d.extend(77u32.to_le_bytes());
    let start = 1_100_000_000u32;
    d.extend(start.to_le_bytes());
    if kind == 6 {
        define(&mut d, 4, 31, &[[5, 6, 7]]);
        d.extend(b"\x04Ridge\0");
    }
    if matches!(kind, 4 | 6) {
        define(
            &mut d,
            1,
            20,
            &[
                [253, 4, 0x86],
                [0, 4, 0x85],
                [1, 4, 0x85],
                [2, 2, 0x84],
                [3, 1, 2],
                [4, 1, 2],
                [7, 2, 0x84],
                [13, 1, 1],
            ],
        );
        define(&mut d, 2, 21, &[[0, 1, 0], [1, 1, 0]]);
        for i in 0..4u32 {
            if i == 2 && kind == 4 {
                d.extend([2, 0, 4, 2, 0, 0]);
            }
            d.push(1);
            d.extend((start + i * 60).to_le_bytes());
            d.extend((536870912 + i * 1024).to_le_bytes());
            d.extend(89478485i32.to_le_bytes());
            d.extend((3000 + 5 * i as u16).to_le_bytes());
            d.extend([125 + i as u8, 72]);
            d.extend(175u16.to_le_bytes());
            d.push(15);
        }
        if kind == 4 {
            define(&mut d, 3, 18, &[[5, 1, 0], [22, 2, 0x84], [9, 4, 0x86]]);
            d.extend([3, 17, 2, 0]);
            d.extend(20000u32.to_le_bytes());
        } else {
            define(
                &mut d,
                3,
                32,
                &[[2, 4, 0x85], [3, 4, 0x85], [5, 1, 0], [6, 5, 7]],
            );
            d.push(3);
            d.extend(536870912i32.to_le_bytes());
            d.extend(89478485i32.to_le_bytes());
            d.extend(b"\x03Well\0");
        }
    }
    let mut bytes = vec![14, 0x20, 0, 0];
    bytes.extend((d.len() as u32).to_le_bytes());
    bytes.extend(b".FIT");
    bytes.extend(crc(&bytes).to_le_bytes());
    bytes.extend(d);
    bytes.extend(crc(&bytes).to_le_bytes());
    bytes
}
