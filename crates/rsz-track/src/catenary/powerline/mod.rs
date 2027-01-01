// SPDX-License-Identifier: MPL-2.0
//! Power lines beside the railway: poles with lamps, and conductors which hang by their temperature. They carry no current of the
//! simulation.
//!
//! ```text
//! node <max> <min> <name> powerline conductor <code> diameter .. stress .. [colour r g b] point x y z [pole <name>] [anchor] ... endpowerline
//! node <max> <min> <name> powerpole x y z <yaw> family <kind> code <code> [fitting ..] [lamp ..]... endpowerpole
//! ```
//!
//! The sizes of the poles, arms and lamps are in the catalogue `data/powerline_catalog.txt` of an installation. A line says itself
//! what its conductor is like.

mod catalog;
mod lattice;
mod line;
mod pole;
mod span;

pub use catalog::{
    Arm, Catalog, Clamp, Conductor, Crossarm, Family, Lamp, Mount, PoleBody, Profile, Remark, Section, Tower,
    TowerPoint, TowerWindow,
};
pub use line::{Line, LinePoint, PowerLines, span_reach};
pub use pole::{Built, Cone, Fitting, LampSpec, Light, PoleError, PoleSpec, colour_of};
pub(super) use span::state_root;
pub use span::{SpanPoint, catenary_parameter, mid_sag, ruling_span, span_curve, stress_at};
