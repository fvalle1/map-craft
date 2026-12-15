#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Streaming FIT reader. Only complete messages before damage are retained.
use chrono::{DateTime, Local};
use fitparser::{
    FitDataRecord, Value,
    de::{FitObject, FitStreamProcessor},
    profile::MesgNum,
};
use geo::Coord;

pub const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_MESSAGES: usize = 500_000;

#[derive(Debug, thiserror::Error, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    #[error("invalid FIT header")]
    Header,
    #[error("FIT import limit exceeded")]
    Limit,
    #[error("FIT checksum mismatch")]
    Checksum,
    #[error("truncated FIT data")]
    Truncated,
    #[error("invalid FIT message")]
    Message,
    #[error("missing FIT file type")]
    MissingType,
}

#[derive(Default, Debug)]
pub struct Record {
    pub at: Option<Coord>,
    pub time: Option<i64>,
    pub elevation: Option<f64>,
    pub heart_rate: Option<f64>,
    pub cadence: Option<f64>,
    pub temperature: Option<f64>,
    pub power: Option<f64>,
    pub new_segment: bool,
}

#[derive(Default, Debug)]
pub struct Session {
    pub sport: String,
    pub sub_sport: String,
    pub start: Option<i64>,
    pub distance: Option<f64>,
    pub moving: Option<f64>,
    pub ascent: Option<f64>,
    pub descent: Option<f64>,
}

#[derive(Debug)]
pub struct CoursePoint {
    pub at: Option<Coord>,
    pub time: Option<i64>,
    pub name: String,
    pub kind: String,
}

#[derive(Default, Debug)]
pub struct FitFile {
    pub kind: String,
    pub serial: String,
    pub created: Option<i64>,
    pub records: Vec<Record>,
    pub sessions: Vec<Session>,
    pub course: String,
    pub course_points: Vec<CoursePoint>,
    pub damage: Option<Error>,
}

impl FitFile {
    pub fn damage_report(&self) -> Option<String> {
        let damage = self.damage?;
        let time = self
            .records
            .iter()
            .rev()
            .find_map(|r| r.time)
            .and_then(DateTime::from_timestamp_millis)
            .map(|t| format!(" at {} UTC", t.format("%H:%M:%S")))
            .unwrap_or_default();
        Some(format!(
            "Damaged{time} ({damage}). Kept {} complete records.",
            self.records.len()
        ))
    }
    pub fn local_start(&self) -> Option<String> {
        self.sessions
            .iter()
            .find_map(|s| s.start)
            .or_else(|| self.records.iter().find_map(|r| r.time))
            .or(self.created)
            .and_then(DateTime::from_timestamp_millis)
            .map(|t| t.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
    }
}

#[derive(Default)]
struct Timer {
    stopped: bool,
    split: bool,
}

fn message(file: &mut FitFile, timer: &mut Timer, data: FitDataRecord) {
    let get = |key: &str| {
        data.fields()
            .iter()
            .find(|f| f.name() == key)
            .map(|f| f.value())
            .filter(|v| !matches!(v, Value::Invalid | Value::Array(_)))
    };
    let name = |key: &str| get(key).map(ToString::to_string).unwrap_or_default();
    let number = |key: &str| {
        let v: f64 = get(key)?.clone().try_into().ok()?;
        v.is_finite().then_some(v)
    };
    let time = |key: &str| match get(key) {
        Some(Value::Timestamp(t)) => Some(t.timestamp_millis()),
        _ => None,
    };
    let position = || {
        let degrees = 180.0 / 2_f64.powi(31);
        Coord::new(
            number("position_lat")? * degrees,
            number("position_long")? * degrees,
        )
    };
    match data.kind() {
        MesgNum::FileId => {
            file.kind = name("type");
            file.serial = name("serial_number");
            file.created = time("time_created");
        }
        MesgNum::Event if name("event") == "timer" => match name("event_type").as_str() {
            "stop" | "stop_all" | "stop_disable" | "stop_disable_all" => timer.stopped = true,
            "start" if timer.stopped => {
                timer.stopped = false;
                timer.split = true;
            }
            _ => {}
        },
        MesgNum::Record => {
            let at = position();
            let new_segment = at.is_some() && std::mem::take(&mut timer.split);
            file.records.push(Record {
                at,
                time: time("timestamp"),
                new_segment,
                elevation: number("enhanced_altitude").or_else(|| number("altitude")),
                heart_rate: number("heart_rate"),
                cadence: number("cadence"),
                power: number("power"),
                temperature: number("temperature"),
            });
        }
        MesgNum::Session => file.sessions.push(Session {
            sport: name("sport"),
            sub_sport: name("sub_sport"),
            start: time("start_time"),
            distance: number("total_distance"),
            moving: number("total_moving_time").or_else(|| number("total_timer_time")),
            ascent: number("total_ascent"),
            descent: number("total_descent"),
        }),
        MesgNum::Course => file.course = name("name"),
        MesgNum::CoursePoint => file.course_points.push(CoursePoint {
            at: position(),
            time: time("timestamp"),
            name: name("name"),
            kind: name("type"),
        }),
        _ => {}
    }
}

fn decode(input: &[u8], file: &mut FitFile, salvage_header: bool) -> Result<(), Error> {
    let mut parser = FitStreamProcessor::new();
    if salvage_header {
        parser.add_option(fitparser::de::DecodeOption::SkipHeaderCrcValidation);
    }
    let mut timer = Timer::default();
    let mut bytes = input;
    for _ in 0..MAX_MESSAGES {
        if bytes.is_empty() {
            return Err(Error::Truncated);
        }
        let (rest, object) = parser.deserialize_next(bytes).map_err(|e| match *e {
            fitparser::ErrorKind::InvalidCrc(_) => Error::Checksum,
            fitparser::ErrorKind::UnexpectedEof(_) => Error::Truncated,
            _ => Error::Message,
        })?;
        if rest.len() >= bytes.len() {
            return Err(Error::Message);
        }
        match object {
            FitObject::Crc(_) => {
                return if rest.is_empty() {
                    Ok(())
                } else {
                    Err(Error::Message)
                };
            }
            FitObject::DataMessage(raw) => {
                let data = parser.decode_message(raw).map_err(|_| Error::Message)?;
                message(file, &mut timer, data);
            }
            _ => {}
        }
        bytes = rest;
    }
    Err(Error::Limit)
}

pub fn read(bytes: &[u8]) -> Result<FitFile, Error> {
    if bytes.len() > MAX_BYTES {
        return Err(Error::Limit);
    }
    if !matches!(bytes.first(), Some(12 | 14)) || bytes.get(8..12) != Some(b".FIT") {
        return Err(Error::Header);
    }
    let mut file = FitFile::default();
    // Contain unexpected failures in the external profile decoder as well as
    // normal decode errors. Only fully mapped messages are visible to callers.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let result = decode(bytes, &mut file, false);
        if result == Err(Error::Checksum) && file.kind.is_empty() {
            // A faulty header CRC can precede intact records. Keep the damage
            // flag even if the body and its own checksum are valid.
            file = FitFile::default();
            decode(bytes, &mut file, true)?;
        }
        result
    }))
    .unwrap_or(Err(Error::Message));
    if file.kind.is_empty() {
        return Err(result.err().unwrap_or(Error::MissingType));
    }
    file.damage = result.err();
    Ok(file)
}
