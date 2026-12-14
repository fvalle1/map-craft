use crate::ext;
use crate::read::NS_GPX11;
use crate::xml::{self, Element, Namespaces};
use crate::*;
use chrono::{DateTime, SecondsFormat};

/// GPX 1.1 child order, from the schema's sequences.
const POINT_ORDER: &[&str] = &[
    "ele",
    "time",
    "magvar",
    "geoidheight",
    "name",
    "cmt",
    "desc",
    "src",
    "link",
    "sym",
    "type",
    "fix",
    "sat",
    "hdop",
    "vdop",
    "pdop",
    "ageofdgpsdata",
    "dgpsid",
    "extensions",
];
const LINE_ORDER: &[&str] = &[
    "name",
    "cmt",
    "desc",
    "src",
    "link",
    "number",
    "type",
    "extensions",
];
const METADATA_ORDER: &[&str] = &[
    "name",
    "desc",
    "author",
    "copyright",
    "link",
    "time",
    "keywords",
    "bounds",
    "extensions",
];

fn el(name: &str) -> Element {
    Element::new(Some(NS_GPX11), None, name)
}

/// Children of one element, put into schema order when finished.
struct Children(Vec<Element>);

impl Children {
    fn text(&mut self, name: &str, value: &Option<String>) {
        if let Some(v) = value {
            self.0.push(el(name).with_text(v));
        }
    }
    fn links(&mut self, links: &[Link]) {
        for l in links {
            let mut e = el("link");
            e.attrs.push(("href".into(), l.href.clone()));
            if let Some(t) = &l.text {
                e.push(el("text").with_text(t));
            }
            if let Some(t) = &l.mime {
                e.push(el("type").with_text(t));
            }
            self.0.push(e);
        }
    }
    fn time(&mut self, ms: Option<i64>) {
        if let Some(t) = ms.and_then(time_text) {
            self.0.push(el("time").with_text(&t));
        }
    }
    fn extensions(&mut self, exts: Vec<Element>) {
        if !exts.is_empty() {
            let mut e = el("extensions");
            for x in exts {
                e.push(x);
            }
            self.0.push(e);
        }
    }
    /// Sorts by `order` (stable, so repeated elements such as links keep their order).
    fn into(mut self, parent: &mut Element, order: &[&str]) {
        self.0.sort_by_key(|e| {
            order
                .iter()
                .position(|n| *n == e.name)
                .unwrap_or(order.len())
        });
        for e in self.0 {
            parent.push(e);
        }
    }
}

fn time_text(ms: i64) -> Option<String> {
    let t = DateTime::from_timestamp_millis(ms)?;
    let fmt = if ms % 1000 == 0 {
        SecondsFormat::Secs
    } else {
        SecondsFormat::Millis
    };
    Some(t.to_rfc3339_opts(fmt, true))
}

fn point(name: &str, p: &Point, exts: Vec<Element>) -> Element {
    let mut e = el(name);
    e.attrs.push(("lat".into(), p.at.lat().to_string()));
    e.attrs.push(("lon".into(), p.at.lon().to_string()));
    let mut c = Children(p.other.clone());
    if let Some(v) = p.ele {
        c.0.push(el("ele").with_text(&v.to_string()));
    }
    c.time(p.time);
    c.text("name", &p.name);
    c.text("cmt", &p.cmt);
    c.text("desc", &p.desc);
    c.text("src", &p.src);
    c.links(&p.links);
    c.text("sym", &p.sym);
    c.text("type", &p.kind);
    c.extensions(exts);
    c.into(&mut e, POINT_ORDER);
    e
}

fn line(name: &str, l: &Line, exts: Vec<Element>) -> Element {
    let mut e = el(name);
    let mut c = Children(Vec::new());
    c.text("name", &l.name);
    c.text("cmt", &l.cmt);
    c.text("desc", &l.desc);
    c.text("src", &l.src);
    c.links(&l.links);
    c.text("number", &l.number.map(|n| n.to_string()));
    c.text("type", &l.kind);
    c.extensions(exts);
    c.into(&mut e, LINE_ORDER);
    e
}

/// Writes GPX 1.1. Extensions are written as read, with colour, roles and route paths
/// updated from the typed fields.
pub fn to_string(gpx: &Gpx) -> String {
    let mut root = el("gpx");
    root.attrs.push((
        "creator".into(),
        gpx.creator.clone().unwrap_or_else(|| "MapCraft".into()),
    ));
    root.attrs.push(("version".into(), "1.1".into()));

    let m = &gpx.metadata;
    let mut c = Children(m.other.clone());
    c.text("name", &m.name);
    c.text("desc", &m.desc);
    c.links(&m.links);
    c.time(m.time);
    c.extensions(m.extensions.clone());
    if !c.0.is_empty() {
        let mut e = el("metadata");
        c.into(&mut e, METADATA_ORDER);
        root.push(e);
    }
    for w in &gpx.waypoints {
        root.push(point("wpt", w, w.extensions.clone()));
    }
    for r in &gpx.routes {
        let mut exts = r.line.extensions.clone();
        ext::write_color(&mut exts, r.line.color, true);
        let mut e = line("rte", &r.line, exts);
        for rp in &r.points {
            let mut pexts = rp.point.extensions.clone();
            ext::write_role(&mut pexts, rp.role);
            ext::write_path(&mut pexts, &rp.path);
            e.push(point("rtept", &rp.point, pexts));
        }
        root.push(e);
    }
    for t in &gpx.tracks {
        let mut exts = t.line.extensions.clone();
        ext::write_color(&mut exts, t.line.color, false);
        let mut e = line("trk", &t.line, exts);
        for s in &t.segments {
            let mut seg = el("trkseg");
            for tp in &s.points {
                seg.push(point("trkpt", &tp.point, tp.point.extensions.clone()));
            }
            let mut c = Children(Vec::new());
            c.extensions(s.extensions.clone());
            c.into(&mut seg, &[]);
            e.push(seg);
        }
        root.push(e);
    }
    let mut c = Children(Vec::new());
    c.extensions(gpx.extensions.clone());
    c.into(&mut root, &[]);

    let mut ns = Namespaces::default();
    ns.collect(&root);
    let mut body = String::new();
    xml::write(&mut body, &root, &ns, None, 0);
    let plain = format!("<gpx xmlns=\"{NS_GPX11}\"");
    let decl = format!("{plain}{}", ns.declarations());
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{}",
        body.replacen(&plain, &decl, 1)
    )
}
