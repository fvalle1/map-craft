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
        self.points.insert(leg + 1, RoutePoint::shaping(p));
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
