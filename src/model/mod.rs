//! Доменные типы и лимиты формата (без egui и файлового I/O).

pub mod group;
pub mod ids;
pub mod layer_order;
pub mod limits;
pub mod location;
pub mod note;
pub mod path;
pub mod project;

pub use group::{Group, GroupColor};
pub use ids::{AnchorId, AssetId, GroupId, LocationId, NoteId, PathId, TabId};
pub use layer_order::{LayerKind, layer_sort_key};
pub use limits::*;
pub use location::{Anchor, Location};
pub use note::{Note, NoteAttachment, NoteTone};
pub use path::{
    Path, PathKind, PathRouting, PathShape, PathWaypoint, TimeUnit, parse_duration_hours,
    parse_duration_to_unit,
};
pub use project::{Project, Viewport};

#[cfg(test)]
mod tests;
