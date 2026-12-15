// Original synthetic OSM snapshot. All positions, ids and tags are invented.
fn number(mut n: u64) -> Vec<u8> {
    let mut b = Vec::new();
    while n >= 128 {
        b.push(n as u8 | 128);
        n >>= 7;
    }
    b.push(n as u8);
    b
}
fn int(key: u64, n: u64) -> Vec<u8> {
    [number(key * 8), number(n)].concat()
}
fn bytes(key: u64, b: &[u8]) -> Vec<u8> {
    [int_raw(key, b.len()), b.to_vec()].concat()
}
fn int_raw(key: u64, len: usize) -> Vec<u8> {
    [number(key * 8 + 2), number(len as u64)].concat()
}
fn packed(key: u64, nums: &[u64]) -> Vec<u8> {
    bytes(
        key,
        &nums.iter().copied().flat_map(number).collect::<Vec<_>>(),
    )
}
fn frame(kind: &str, data: &[u8], compress: bool) -> Vec<u8> {
    let blob = if compress {
        [
            int(2, data.len() as u64),
            bytes(3, &miniz_oxide::deflate::compress_to_vec_zlib(data, 6)),
        ]
        .concat()
    } else {
        bytes(1, data)
    };
    let header = [bytes(1, kind.as_bytes()), int(3, blob.len() as u64)].concat();
    [(header.len() as u32).to_be_bytes().to_vec(), header, blob].concat()
}

pub fn snapshot(compress: bool) -> Vec<u8> {
    let header = frame(
        "OSMHeader",
        &[bytes(4, b"OsmSchema-V0.6"), bytes(4, b"DenseNodes")].concat(),
        false,
    );
    let strings = [
        "",
        "highway",
        "path",
        "sac_scale",
        "hiking",
        "bridge",
        "yes",
        "foot",
        "designated",
        "building",
        "route",
        "bicycle",
        "network",
        "rcn",
        "cycleway:right",
        "lane",
        "oneway",
        "oneway:bicycle",
        "no",
        "surface",
        "gravel",
        "smoothness",
        "good",
        "mtb:scale",
        "0",
    ];
    let table = strings
        .iter()
        .flat_map(|s| bytes(1, s.as_bytes()))
        .collect::<Vec<_>>();
    let dense = [
        packed(1, &[2, 2, 4]),
        packed(8, &[0, 20000, 19999]),
        packed(9, &[0, 20000, 0]),
        packed(10, &[0, 7, 8, 0, 0]),
    ]
    .concat();
    let plain = [int(1, 6), int(8, 0), int(9, 40000)].concat();
    let way = [
        int(1, 42),
        packed(2, &[1, 3, 5, 11, 14, 16, 17, 19, 21, 23]),
        packed(3, &[2, 4, 6, 6, 15, 6, 18, 20, 22, 24]),
        packed(8, &[2, 2, 2]),
    ]
    .concat();
    let building = [
        int(1, 43),
        packed(2, &[9]),
        packed(3, &[6]),
        packed(8, &[4, 4]),
    ]
    .concat();
    let relation = [
        int(1, 80),
        packed(2, &[10, 12]),
        packed(3, &[11, 13]),
        packed(8, &[0, 0]),
        packed(9, &[100, 15]),
        packed(10, &[0, 1]),
    ]
    .concat();
    let data = [
        bytes(1, &table),
        bytes(2, &bytes(2, &dense)),
        bytes(2, &bytes(1, &plain)),
        bytes(2, &[bytes(3, &way), bytes(3, &building)].concat()),
        bytes(2, &bytes(4, &relation)),
    ]
    .concat();
    [header, frame("OSMData", &data, compress)].concat()
}
