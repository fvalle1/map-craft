use geo::{Coord, ElevationSource};
use std::io::{self, Error, ErrorKind};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Segment {
    Ground,
    Bridge,
    Tunnel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub point: Coord,
    pub distance_m: f64,
    pub elevation_m: Option<f64>,
}

/// Sample a WGS84 polyline at a regular spacing in metres, also retaining the
/// original vertices. Pass an empty slice for plain terrain, or one flag per
/// segment. Adjacent flags of the same structure type form a single span.
///
/// Empty input returns an empty profile. Invalid spacing, mismatched flags
/// and profiles exceeding two million samples return an invalid-input error.
pub fn sample_profile(
    source: &dyn ElevationSource,
    points: &[Coord],
    spacing_m: f64,
    segments: &[Segment],
) -> io::Result<Vec<Sample>> {
    const LIMIT: usize = 2_000_000;
    let invalid = |message| Error::new(ErrorKind::InvalidInput, message);
    if !spacing_m.is_finite() || spacing_m <= 0. {
        return Err(invalid("sample spacing must be finite and positive"));
    }
    if !segments.is_empty() && segments.len() != points.len().saturating_sub(1) {
        return Err(invalid("need one flag per segment"));
    }
    let Some((&first, rest)) = points.split_first() else {
        return Ok(Vec::new());
    };
    let sample = |point, distance_m| Sample {
        point,
        distance_m,
        elevation_m: source.elevation_m(point).filter(|z| z.is_finite()),
    };
    let mut profile = vec![sample(first, 0.)];
    let mut grid_index = 1usize;
    let mut distance = 0.;
    let mut span_start = 0;
    for (i, (&a, &b)) in points.iter().zip(rest).enumerate() {
        let previous = profile.len() - 1;
        let length = a.distance(b);
        let end = distance + length;
        if end / spacing_m > LIMIT as f64 {
            return Err(invalid("profile exceeds sample limit"));
        }
        let bearing = a.bearing(b);
        // Keep the vertex itself when rounding puts a regular sample exactly
        // at a segment boundary to within a few floating-point units.
        let tolerance = 8. * f64::EPSILON * end;
        while (grid_index as f64) * spacing_m < end {
            let at = grid_index as f64 * spacing_m;
            grid_index += 1;
            if at <= distance + tolerance || end - at <= tolerance {
                continue;
            }
            if profile.len() >= LIMIT {
                return Err(invalid("profile exceeds sample limit"));
            }
            let point = a
                .at_distance(bearing, at - distance)
                .ok_or_else(|| invalid("invalid sample position"))?;
            profile.push(sample(point, at));
        }
        if end > distance {
            if profile.len() >= LIMIT {
                return Err(invalid("profile exceeds sample limit"));
            }
            profile.push(sample(b, end));
        }
        distance = end;

        if let Some(&kind) = segments.get(i)
            && kind != Segment::Ground
        {
            if i == 0 || segments.get(i - 1) != Some(&kind) {
                // The span starts at the last vertex of the previous segment.
                // Inserted grid samples must be included from the first flagged edge.
                span_start = previous;
            }
            if segments.get(i + 1) != Some(&kind)
                && let Some(span) = profile.get_mut(span_start..)
            {
                level(span);
            }
        }
    }
    Ok(profile)
}

fn level(span: &mut [Sample]) {
    let Some((first, rest)) = span.split_first_mut() else {
        return;
    };
    let Some((last, interior)) = rest.split_last_mut() else {
        return;
    };
    let length = last.distance_m - first.distance_m;
    if length <= 0. {
        return;
    }
    let endpoints = first.elevation_m.zip(last.elevation_m);
    for s in interior {
        let t = (s.distance_m - first.distance_m) / length;
        s.elevation_m = endpoints.map(|(a, b)| a + (b - a) * t);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    pub ascent_m: f64,
    pub descent_m: f64,
}

impl Totals {
    fn add(&mut self, change: f64) {
        self.ascent_m += change.max(0.);
        self.descent_m += (-change).max(0.);
    }
}

/// Sum the changes between retained extrema. A reversal has to reach the
/// threshold to confirm an extremum. This preserves gradual climbs even
/// when every individual step is small. Never count across an elevation gap.
pub fn ascent_descent(samples: &[Sample], threshold_m: f64) -> io::Result<Totals> {
    if !threshold_m.is_finite() || threshold_m < 0. {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "noise threshold must be finite and nonnegative",
        ));
    }
    let mut totals = Totals::default();
    let height = |s: &Sample| s.elevation_m.filter(|z| z.is_finite());
    for run in samples.split(|s| height(s).is_none()) {
        let Some(start) = run.first().and_then(height) else {
            continue;
        };
        let (mut anchor, mut low, mut high, mut last) = (start, start, start, start);
        let mut rising = None;
        for z in run.iter().skip(1).filter_map(height) {
            low = low.min(z);
            high = high.max(z);
            last = z;
            if rising != Some(true) && z - low >= threshold_m && z > low {
                totals.add(low - anchor);
                anchor = low;
                high = z;
                rising = Some(true);
            } else if rising != Some(false) && high - z >= threshold_m && z < high {
                totals.add(high - anchor);
                anchor = high;
                low = z;
                rising = Some(false);
            }
        }
        totals.add(last - anchor);
    }
    Ok(totals)
}
