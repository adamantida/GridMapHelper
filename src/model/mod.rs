//! Доменные типы и лимиты формата (без egui и файлового I/O).

pub mod group;
pub mod ids;
pub mod limits;
pub mod location;
pub mod note;
pub mod path;
pub mod project;

pub use group::{Group, GroupColor};
pub use ids::{AnchorId, AssetId, GroupId, LocationId, NoteId, PathId, TabId};
pub use limits::*;
pub use location::{Anchor, Location};
pub use note::{Note, NoteAttachment, NoteTone};
pub use path::{Path, PathKind, PathRouting, PathShape, PathWaypoint, parse_duration_hours};
pub use project::{Project, Viewport};

#[cfg(test)]
mod tests;
