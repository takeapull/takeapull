//! The families of the open library, zone by zone. Each zone's module holds
//! one table of rows for each of its shapes; `parts.rs` turns a row into a
//! workout.

use super::parts::Family;
use super::zwo::Spec;
use super::{an, en, rc, sp, sw, th, tp, vo};

/// Every zone's families.
const ZONES: &[&[Family]] = &[
    rc::FAMILIES,
    en::FAMILIES,
    tp::FAMILIES,
    sw::FAMILIES,
    th::FAMILIES,
    vo::FAMILIES,
    an::FAMILIES,
    sp::FAMILIES,
];

/// Every workout of the library, zone by zone and family by family.
pub fn library() -> Vec<Spec> {
    ZONES
        .iter()
        .flat_map(|zone| zone.iter())
        .flat_map(Family::specs)
        .collect()
}
