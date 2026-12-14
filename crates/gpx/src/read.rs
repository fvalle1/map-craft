use crate::ext;
use crate::xml::{self, Element};
use crate::*;
use chrono::{DateTime, NaiveDateTime};

pub const NS_GPX10: &str = "http://www.topografix.com/GPX/1/0";
pub const NS_GPX11: &str = "http://www.topografix.com/GPX/1/1";

/// Parses a GPX 1.0 or 1.1 document.
pub fn parse(input: &[u8]) -> Result<Gpx, Error> {
    let root = xml::parse(input)?;
    if root.name != "gpx" {
        return Err(Error::NotGpx(format!(
            "the root element is <{}>",
            root.name
        )));
    }
    let gpx_ns = root.ns.clone();
    if let Some(ns) = &gpx_ns
        && ns != NS_GPX10
        && ns != NS_GPX11
    {
        return Err(Error::NotGpx(format!("unknown GPX namespace {ns}")));
    }
    let r = Reader { ns: gpx_ns };
    let mut gpx = Gpx {
        version: root.attr("version").unwrap_or("1.1").to_owned(),
        creator: root.attr("creator").map(str::to_owned),
        ..Default::default()
    };
    for e in root.elements() {
        match r.core(e) {
            Some("metadata") => gpx.metadata = r.metadata(e)?,
            // GPX 1.0 keeps metadata on the root.
            Some("name") => gpx.metadata.name = Some(e.text()),
            Some("desc") => gpx.metadata.desc = Some(e.text()),
            Some("time") => gpx.metadata.time = time(&e.text()),
            Some("url") => gpx.metadata.links.push(Link {
                href: e.text(),
                ..Default::default()
            }),
            Some("author") => {
                let mut a = r.el("author");
                a.push(r.el("name").with_text(&e.text()));
                gpx.metadata.other.push(a);
            }
            Some("email") => {
                if let Some((id, domain)) = e.text().split_once('@') {
                    if !gpx.metadata.other.iter().any(|o| o.name == "author") {
                        gpx.metadata.other.push(r.el("author"));
                    }
                    let mut m = r.el("email");
                    m.attrs = vec![("domain".into(), domain.into()), ("id".into(), id.into())];
                    if let Some(author) = gpx.metadata.other.iter_mut().find(|o| o.name == "author")
                    {
                        author.push(m);
                    }
                }
            }
            Some("keywords" | "bounds") => gpx.metadata.other.push(r.to11(e)),
            Some("urlname") => {
                if let Some(l) = gpx.metadata.links.last_mut() {
                    l.text = Some(e.text());
                }
            }
            Some("wpt") => gpx.waypoints.push(r.point(e, "waypoint")?),
            Some("rte") => gpx.routes.push(r.route(e)?),
            Some("trk") => gpx.tracks.push(r.track(e)?),
            Some("extensions") => gpx.extensions.extend(e.elements().cloned()),
            Some(_) => {}
            None => gpx.extensions.push(e.clone()),
        }
    }
    Ok(gpx)
}

fn time(s: &str) -> Option<i64> {
    let s = s.trim();
    DateTime::parse_from_rfc3339(s)
        .map(|t| t.timestamp_millis())
        .ok()
        .or_else(|| {
            // Some GPX 1.0 writers omit the zone; GPX times are UTC.
            NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
                .ok()
                .map(|t| t.and_utc().timestamp_millis())
        })
}

struct Reader {
    ns: Option<String>,
}

impl Reader {
    /// The local name of a GPX element, or `None` for a foreign (extension) element.
    fn core<'a>(&self, e: &'a Element) -> Option<&'a str> {
        (e.ns == self.ns).then_some(e.name.as_str())
    }

    fn metadata(&self, m: &Element) -> Result<Metadata, Error> {
        let mut out = Metadata::default();
        for e in m.elements() {
            match self.core(e) {
                Some("name") => out.name = Some(e.text()),
                Some("desc") => out.desc = Some(e.text()),
                Some("time") => out.time = time(&e.text()),
                Some("link") => out.links.push(self.link(e)),
                Some("extensions") => out.extensions.extend(e.elements().cloned()),
                Some(_) => out.other.push(self.to11(e)),
                None => out.extensions.push(e.clone()),
            }
        }
        Ok(out)
    }

    /// An element in the GPX 1.1 namespace (no prefix).
    fn el(&self, name: &str) -> Element {
        Element::new(Some(NS_GPX11), None, name)
    }

    /// A copy of a GPX element moved into the 1.1 namespace, children included.
    fn to11(&self, e: &Element) -> Element {
        let mut out = e.clone();
        if out.ns == self.ns {
            out.ns = Some(NS_GPX11.to_owned());
            out.prefix = None;
        }
        out.children = e
            .children
            .iter()
            .map(|c| match c {
                xml::Node::Element(c) => xml::Node::Element(self.to11(c)),
                t => t.clone(),
            })
            .collect();
        out
    }

    fn link(&self, e: &Element) -> Link {
        let child = |n: &str| {
            e.elements()
                .find(|c| self.core(c) == Some(n))
                .map(Element::text)
        };
        Link {
            href: e.attr("href").unwrap_or_default().to_owned(),
            text: child("text"),
            mime: child("type"),
        }
    }

    fn point(&self, p: &Element, what: &'static str) -> Result<Point, Error> {
        let num = |name: &str| -> Result<f64, Error> {
            let raw = p.attr(name).ok_or(Error::Invalid {
                what,
                detail: format!("missing {name}"),
            })?;
            raw.trim().parse::<f64>().map_err(|_| Error::Invalid {
                what,
                detail: format!("{name}=\"{raw}\""),
            })
        };
        let (lat, lon) = (num("lat")?, num("lon")?);
        let at = Coord::new(lat, lon).ok_or(Error::Invalid {
            what,
            detail: format!("position {lat}, {lon} is out of range"),
        })?;
        let mut out = Point::new(at);
        for e in p.elements() {
            match self.core(e) {
                Some("ele") => out.ele = e.text().parse::<f64>().ok().filter(|v| v.is_finite()),
                Some("time") => out.time = time(&e.text()),
                Some("name") => out.name = Some(e.text()),
                Some("cmt") => out.cmt = Some(e.text()),
                Some("desc") => out.desc = Some(e.text()),
                Some("src") => out.src = Some(e.text()),
                Some("sym") => out.sym = Some(e.text()),
                Some("type") => out.kind = Some(e.text()),
                Some("link") => out.links.push(self.link(e)),
                Some("url") => out.links.push(Link {
                    href: e.text(),
                    ..Default::default()
                }),
                Some("urlname") => {
                    if let Some(l) = out.links.last_mut() {
                        l.text = Some(e.text());
                    }
                }
                Some("extensions") => out.extensions.extend(e.elements().cloned()),
                // GPX 1.0 only; GPX 1.1 has no place for them.
                Some(n @ ("course" | "speed")) => out
                    .extensions
                    .push(Element::new(Some(ext::NS_MC), Some("mc"), n).with_text(&e.text())),
                Some(_) => out.other.push(self.to11(e)),
                None => out.extensions.push(e.clone()),
            }
        }
        Ok(out)
    }

    fn line(&self, e: &Element, out: &mut Line) -> bool {
        match self.core(e) {
            Some("name") => out.name = Some(e.text()),
            Some("cmt") => out.cmt = Some(e.text()),
            Some("desc") => out.desc = Some(e.text()),
            Some("src") => out.src = Some(e.text()),
            Some("number") => out.number = e.text().parse().ok(),
            Some("type") => out.kind = Some(e.text()),
            Some("link") => out.links.push(self.link(e)),
            Some("url") => out.links.push(Link {
                href: e.text(),
                ..Default::default()
            }),
            Some("urlname") => {
                if let Some(l) = out.links.last_mut() {
                    l.text = Some(e.text());
                }
            }
            Some("extensions") => out.extensions.extend(e.elements().cloned()),
            Some(_) => return false,
            None => out.extensions.push(e.clone()),
        }
        true
    }

    fn route(&self, r: &Element) -> Result<Route, Error> {
        let mut out = Route::default();
        for e in r.elements() {
            if self.core(e) == Some("rtept") {
                let point = self.point(e, "route point")?;
                out.points.push(RoutePoint {
                    role: ext::read_role(&point.extensions),
                    path: ext::read_path(&point.extensions),
                    point,
                });
            } else {
                self.line(e, &mut out.line);
            }
        }
        out.line.color = ext::read_color(&out.line.extensions, true);
        Ok(out)
    }

    fn track(&self, t: &Element) -> Result<Track, Error> {
        let mut out = Track::default();
        for e in t.elements() {
            if self.core(e) == Some("trkseg") {
                let mut seg = Segment::default();
                for p in e.elements() {
                    match self.core(p) {
                        Some("trkpt") => {
                            let point = self.point(p, "track point")?;
                            seg.points.push(TrackPoint {
                                sensors: ext::read_sensors(&point.extensions),
                                point,
                            });
                        }
                        Some("extensions") => seg.extensions.extend(p.elements().cloned()),
                        Some(_) => {}
                        None => seg.extensions.push(p.clone()),
                    }
                }
                out.segments.push(seg);
            } else {
                self.line(e, &mut out.line);
            }
        }
        out.line.color = ext::read_color(&out.line.extensions, false);
        Ok(out)
    }
}
