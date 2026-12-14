//! Smart-list rules: a conjunction of clauses, evaluated in Rust (never turned into SQL).

use crate::{Kind, Summary};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Rule {
    pub all: Vec<Clause>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "clause", rename_all = "snake_case")]
pub enum Clause {
    Kind {
        any_of: Vec<Kind>,
    },
    /// Creation time in Unix ms; either bound may be open.
    Created {
        from: Option<i64>,
        to: Option<i64>,
    },
    /// Item bounds intersect this box (degrees).
    Within {
        min_lat: f64,
        min_lon: f64,
        max_lat: f64,
        max_lon: f64,
    },
    /// Case-insensitive match in name or notes.
    Text {
        contains: String,
    },
    Activity {
        id: String,
    },
    Symbol {
        id: String,
    },
}

impl Rule {
    pub fn matches(&self, s: &Summary) -> bool {
        self.all.iter().all(|c| c.matches(s))
    }
}

impl Clause {
    fn matches(&self, s: &Summary) -> bool {
        match self {
            Clause::Kind { any_of } => any_of.contains(&s.kind),
            Clause::Created { from, to } => {
                from.is_none_or(|f| s.created_at >= f) && to.is_none_or(|t| s.created_at <= t)
            }
            Clause::Within {
                min_lat,
                min_lon,
                max_lat,
                max_lon,
            } => s.bounds.is_some_and(|b| {
                b.min().lat() <= *max_lat
                    && b.max().lat() >= *min_lat
                    && b.min().lon() <= *max_lon
                    && b.max().lon() >= *min_lon
            }),
            Clause::Text { contains } => {
                let needle = contains.to_lowercase();
                s.name.to_lowercase().contains(&needle) || s.notes.to_lowercase().contains(&needle)
            }
            Clause::Activity { id } => s.activity.as_deref() == Some(id),
            Clause::Symbol { id } => s.symbol.as_deref() == Some(id),
        }
    }
}
