#![forbid(unsafe_code)]
mod fixture;
use osm::read_pbf;
use std::io::{BufReader, Cursor};

#[test]
fn selects_paths_and_resolves_both_node_encodings() {
    for compressed in [true, false] {
        let data = read_pbf(Cursor::new(fixture::snapshot(compressed))).unwrap();
        assert!(!data.nodes.contains_key(&4));
        assert_eq!(data.node_tags[&2]["foot"], "designated");
        let way = data.ways.first().unwrap();
        assert!(way.nodes.iter().all(|n| data.nodes.contains_key(n)));
        assert_eq!(way.tags["sac_scale"], "hiking");
        assert!(data.cycle_routes.contains(&way.id));
        assert!(!data.cycle_routes.contains(&50));
        assert_eq!(way.tags["cycleway:right"], "lane");
        assert_eq!(way.tags["oneway:bicycle"], "no");
        assert_eq!(way.tags["mtb:scale"], "0");
        assert!(data.nodes[&2].lat() > data.nodes[&3].lat());
        assert!(data.nodes[&3].lon() > data.nodes[&2].lon());
    }
}

#[test]
fn hostile_input() {
    for compressed in [true, false] {
        let mut bytes = fixture::snapshot(compressed);
        for i in 0..bytes.len() {
            assert!(read_pbf(Cursor::new(&bytes[..i])).is_err());
            bytes[i] ^= 255;
            let _ = read_pbf(Cursor::new(&bytes));
            bytes[i] ^= 255;
        }
    }
    for n in 0..512 {
        let garbage: Vec<_> = (0..n).map(|i| (i * 73 + n) as u8).collect();
        assert!(read_pbf(Cursor::new(garbage)).is_err());
    }
}

#[test]
fn local_snapshot() {
    let Some(path) = std::env::var_os("MAPCRAFT_TEST_PBF") else {
        eprintln!("Skipping real extract test because MAPCRAFT_TEST_PBF is unset");
        return;
    };
    let data = read_pbf(BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
    assert!(
        data.ways
            .iter()
            .any(|w| w.nodes.iter().all(|n| data.nodes.contains_key(n)))
    );
}
