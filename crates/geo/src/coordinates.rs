//! WGS84 positions entered in Find. Ambiguous multi-part angles need
//! either a comma or a hemisphere suffix separating the two axes.
use crate::Coord;

impl Coord {
    pub fn parse_position(input: &str) -> Option<Self> {
        let input = input.trim().to_ascii_uppercase();
        let (lat, lon) = if let Some(pair) = input.split_once(',') {
            pair
        } else if input.starts_with(['N', 'S']) {
            input.split_at_checked(input.find(['E', 'W'])?)?
        } else if let Some(i) = input.find(['N', 'S']) {
            input.split_at_checked(i + 1)?
        } else {
            let mut fields = input.split_whitespace();
            let pair = (fields.next()?, fields.next()?);
            if fields.next().is_some() {
                return None;
            }
            pair
        };
        Self::new(angle(lat, 'N', 'S')?, angle(lon, 'E', 'W')?)
    }
}

fn angle(input: &str, positive: char, negative: char) -> Option<f64> {
    let token = input.trim();
    let hemisphere =
        token.ends_with([positive, negative]) || token.starts_with([positive, negative]);
    let raw = token
        .strip_suffix([positive, negative])
        .or_else(|| token.strip_prefix([positive, negative]))
        .unwrap_or(token)
        .trim();
    if hemisphere && raw.starts_with(['-', '+']) {
        return None;
    }
    let mut normalized = String::new();
    let mut next = 0;
    for ch in raw.chars() {
        let marker = match ch {
            '°' => 1,
            '′' | '\'' => 2,
            '″' | '"' => 3,
            _ => {
                normalized.push(ch);
                continue;
            }
        };
        if marker <= next || normalized.split_whitespace().count() != marker {
            return None;
        }
        next = marker;
        normalized.push(' ');
    }
    let mut parts = normalized.split_whitespace();
    let degrees = parts.next()?.parse::<f64>().ok()?;
    let mut n = degrees.abs();
    if let Some(minutes) = parts.next() {
        let m = minutes.parse::<f64>().ok()?;
        if degrees.fract() != 0. || !(0. ..60.).contains(&m) {
            return None;
        }
        n += m / 60.;
        if let Some(seconds) = parts.next() {
            let s = seconds.parse::<f64>().ok()?;
            if m.fract() != 0. || !(0. ..60.).contains(&s) || parts.next().is_some() {
                return None;
            }
            n += s / 3600.;
        }
    }
    Some(
        if token.ends_with(negative) || token.starts_with(negative) || degrees.is_sign_negative() {
            -n
        } else {
            n
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decimal_minutes_and_seconds_locate_the_same_point() {
        for input in [
            "-44.5 7.25",
            "44°30′S, 7°15′E",
            "44°30′00″ S 007°15′00″ E",
            "-44 30, 7 15",
            "44.5s,7.25e",
            "S44°30′ E7°15′",
        ] {
            assert_eq!(
                Coord::parse_position(input),
                Coord::new(-44.5, 7.25),
                "{input}"
            );
        }
        for bad in [
            "",
            "91,0",
            "44,181",
            "44°60′N,0",
            "12 30 60,15",
            "44,7,9",
            "-44S,7E",
            "NaN,0",
            "7W,4N",
            "44 7 2",
            "44°N,7N",
            "44°°N, 7°E",
            "44′, 7″",
        ] {
            assert!(Coord::parse_position(bad).is_none(), "{bad}");
        }
    }
}
