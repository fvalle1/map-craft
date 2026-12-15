use crate::{ElevationSource, Graph, Leg, Profile, Stats, Status};
use geo::Coord;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointKind {
    Via,
    Shaping,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Routed,
    Straight,
}
#[derive(Clone, Copy, Debug)]
pub struct RoutePoint {
    pub position: Coord,
    pub kind: PointKind,
}
impl RoutePoint {
    pub fn via(position: Coord) -> Self {
        Self {
            position,
            kind: PointKind::Via,
        }
    }
    pub fn shaping(position: Coord) -> Self {
        Self {
            position,
            kind: PointKind::Shaping,
        }
    }
}

/// A plan borrows one immutable routing context. Unaffected legs retain their identity.
pub struct Plan<'a> {
    graph: &'a Graph,
    profile: &'a Profile,
    dem: &'a dyn ElevationSource,
    points: Vec<RoutePoint>,
    modes: Vec<Mode>,
    legs: Vec<Arc<Leg>>,
}
impl<'a> Plan<'a> {
    pub fn new(
        graph: &'a Graph,
        profile: &'a Profile,
        dem: &'a dyn ElevationSource,
    ) -> Result<Self, &'static str> {
        if !profile.valid() {
            return Err("invalid routing profile");
        }
        Ok(Self {
            graph,
            profile,
            dem,
            points: Vec::new(),
            modes: Vec::new(),
            legs: Vec::new(),
        })
    }
    pub fn legs(&self) -> &[Arc<Leg>] {
        &self.legs
    }
    pub fn modes(&self) -> &[Mode] {
        &self.modes
    }
    pub fn profile(&self) -> &Profile {
        self.profile
    }
    pub fn points(&self) -> &[RoutePoint] {
        &self.points
    }
    pub fn stats(&self) -> Stats {
        let mut stats = Stats::default();
        for leg in &self.legs {
            stats.add(leg.stats)
        }
        stats
    }
    /// Never join across a failed leg.
    pub fn geometry(&self) -> Option<Vec<Coord>> {
        let mut result = Vec::new();
        for leg in &self.legs {
            if matches!(leg.status, Status::Failed(_)) {
                return None;
            }
            result.extend_from_slice(&leg.geometry);
        }
        result.dedup();
        Some(result)
    }
    fn compute(&self, index: usize) -> Option<Arc<Leg>> {
        let a = self.points.get(index)?.position;
        let b = self.points.get(index.checked_add(1)?)?.position;
        Some(Arc::new(match self.modes.get(index)? {
            Mode::Routed => self.graph.route(a, b, self.profile, self.dem),
            Mode::Straight => {
                let join = |p, mode: Option<&Mode>| {
                    if mode == Some(&Mode::Routed)
                        && let Some(s) = self.graph.snap(p, self.profile)
                    {
                        return s;
                    }
                    p
                };
                Graph::straight(
                    join(a, index.checked_sub(1).and_then(|i| self.modes.get(i))),
                    join(b, self.modes.get(index + 1)),
                    self.profile,
                    self.dem,
                )
            }
        }))
    }
    fn update(&mut self, i: usize) {
        if let Some(leg) = self.compute(i)
            && let Some(slot) = self.legs.get_mut(i)
        {
            *slot = leg
        }
    }
    fn refresh_straight(&mut self, i: usize) {
        if self.modes.get(i) == Some(&Mode::Straight) {
            self.update(i)
        }
    }
    pub fn push(&mut self, point: RoutePoint, incoming: Mode) -> Result<(), &'static str> {
        if self
            .points
            .last()
            .is_some_and(|p| p.position == point.position)
        {
            return Err("consecutive duplicate route points");
        }
        self.points.push(point);
        if self.points.len() > 1 {
            let i = self.legs.len();
            self.modes.push(incoming);
            if let Some(leg) = self.compute(i) {
                self.legs.push(leg)
            }
            if incoming == Mode::Routed && i > 0 {
                self.refresh_straight(i - 1)
            }
        }
        Ok(())
    }
    pub fn pop(&mut self) -> Option<RoutePoint> {
        self.legs.pop();
        self.modes.pop();
        if let Some(i) = self.legs.len().checked_sub(1) {
            self.refresh_straight(i)
        }
        self.points.pop()
    }
    pub fn move_point(&mut self, index: usize, p: Coord) -> Result<(), &'static str> {
        if index >= self.points.len() {
            return Err("invalid point index");
        }
        if (index > 0 && self.points.get(index - 1).is_some_and(|v| v.position == p))
            || self.points.get(index + 1).is_some_and(|v| v.position == p)
        {
            return Err("consecutive duplicate route points");
        }
        self.points
            .get_mut(index)
            .ok_or("invalid point index")?
            .position = p;
        if index > 0 {
            self.update(index - 1)
        }
        self.update(index);
        Ok(())
    }
    pub fn insert_shaping(&mut self, leg: usize, p: Coord) -> Result<(), &'static str> {
        let mode = *self.modes.get(leg).ok_or("invalid leg index")?;
        if self
            .points
            .iter()
            .skip(leg)
            .take(2)
            .any(|v| v.position == p)
        {
            return Err("consecutive duplicate route points");
        }
        // Bending a Direct segment creates a via so recalculation keeps the bend.
        let point = if self.profile.activity == crate::Activity::Direct {
            RoutePoint::via(p)
        } else {
            RoutePoint::shaping(p)
        };
        self.points.insert(leg + 1, point);
        self.modes.insert(leg + 1, mode);
        self.update(leg);
        if let Some(new) = self.compute(leg + 1) {
            self.legs.insert(leg + 1, new)
        }
        Ok(())
    }
    pub fn set_mode(&mut self, i: usize, mode: Mode) -> Result<(), &'static str> {
        *self.modes.get_mut(i).ok_or("invalid leg index")? = mode;
        self.update(i);
        if i > 0 {
            self.refresh_straight(i - 1)
        }
        self.refresh_straight(i + 1);
        Ok(())
    }
}

impl<'a> Plan<'a> {
    /// Recompute all costs and snaps when the profile changes.
    pub fn recalculate(&mut self, profile: &'a Profile) -> Result<(), &'static str> {
        if !profile.valid() {
            return Err("invalid routing profile");
        }
        self.profile = profile;
        for i in 0..self.modes.len() {
            self.update(i)
        }
        Ok(())
    }

    /// The reverse trip can have a different fastest path.
    pub fn reverse(&mut self) {
        self.points.reverse();
        self.modes.reverse();
        for i in 0..self.modes.len() {
            self.update(i)
        }
    }

    /// Keep the split point in both plans. A boundary shaping point becomes a via.
    pub fn split_at(&mut self, index: usize) -> Result<Self, &'static str> {
        if index == 0 || index >= self.legs.len() {
            return Err("split requires an interior point");
        }
        let point = self.points.get_mut(index).ok_or("invalid point index")?;
        point.kind = PointKind::Via;
        let mut tail = Self::new(self.graph, self.profile, self.dem)?;
        tail.points.push(*point);
        tail.points.extend(self.points.split_off(index + 1));
        tail.modes = self.modes.split_off(index);
        tail.legs = self.legs.split_off(index);
        self.refresh_straight(index - 1);
        tail.refresh_straight(0);
        Ok(tail)
    }

    /// Append the other plan under the current profile, coalescing a shared endpoint.
    pub fn join(&mut self, other: &Plan, connector: Mode) -> Result<(), &'static str> {
        let Some(&first) = other.points.first() else {
            return Ok(());
        };
        if self
            .points
            .last()
            .is_none_or(|p| p.position != first.position)
        {
            self.push(first, connector)?;
        }
        for (&point, &mode) in other.points.iter().skip(1).zip(&other.modes) {
            self.push(point, mode)?;
        }
        Ok(())
    }

    /// Preserve explicit straight stretches. A mixed stretch requires a routing decision.
    pub fn remove_shaping(&mut self) -> Result<(), &'static str> {
        let mut out = Self::new(self.graph, self.profile, self.dem)?;
        let Some((first, rest)) = self.points.split_first() else {
            return Ok(());
        };
        out.push(RoutePoint::via(first.position), Mode::Routed)?;
        let mut pending = None;
        for (i, (point, &mode)) in rest.iter().zip(&self.modes).enumerate() {
            if pending.is_some_and(|m| m != mode) {
                return Err("cannot combine straight and routed legs");
            }
            if point.kind == PointKind::Via || i + 1 == rest.len() {
                out.push(RoutePoint::via(point.position), mode)?;
                pending = None;
            } else {
                pending = Some(mode);
            }
        }
        *self = out;
        Ok(())
    }

    /// Preview a track as a plan, keeping the endpoints and sampling by travelled distance.
    /// The via count is an upper bound because a track may have repeated positions.
    pub fn from_track(
        graph: &'a Graph,
        profile: &'a Profile,
        dem: &'a dyn ElevationSource,
        track: &[Coord],
        via_count: usize,
    ) -> Result<Self, &'static str> {
        if via_count < 2 || track.len() < 2 {
            return Err("at least two track points and two vias required");
        }
        let mut plan = Self::new(graph, profile, dem)?;
        let mut distance = 0.;
        let mut samples = Vec::new();
        for &p in track {
            if let Some(&(_, last)) = samples.last() {
                if p == last {
                    continue;
                }
                distance += p.distance(last);
            }
            samples.push((distance, p));
        }
        let count = via_count.min(samples.len());
        if count < 2 {
            return Err("track requires distinct positions");
        }
        let mut next = 0;
        for i in 0..count {
            let target = distance * (i as f64) / ((count - 1) as f64);
            let stop = samples.len() - (count - i);
            while next < stop
                && let (Some((a, _)), Some((b, _))) = (samples.get(next), samples.get(next + 1))
                && (b - target).abs() < (a - target).abs()
            {
                next += 1
            }
            let &(_, p) = samples.get(next).ok_or("invalid track position")?;
            plan.push(RoutePoint::via(p), Mode::Routed)?;
            next += 1;
        }
        Ok(plan)
    }
}
