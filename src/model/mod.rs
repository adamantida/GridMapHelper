//! Доменные типы и лимиты формата (без egui и файлового I/O).

pub mod group;
pub mod ids;
pub mod layer_order;
pub mod limits;
pub mod location;
pub mod note;
pub mod path;
pub mod project;

pub use group::{
    Group, GroupColor, effective_group_hidden, effective_group_locked, group_ancestor_ids,
    group_descendant_ids, group_root_id,
};
pub use ids::{AnchorId, AssetId, GroupId, LocationId, NoteId, PathId, TabId};
pub use layer_order::{LayerKind, layer_sort_key};
pub use limits::*;
pub use location::{Anchor, Location};
pub use note::{Note, NoteAttachment, NoteTone, note_attachment_label};
pub use path::{
    Path, PathKind, PathRouting, PathShape, PathWaypoint, TimeUnit, parse_duration_hours,
    parse_duration_to_unit,
};
pub use project::{
    Project, Viewport, effective_location_hidden, effective_location_locked, effective_note_hidden,
    effective_note_locked, effective_path_hidden, effective_path_locked, visible_project,
};

/// skip_serializing_if для булевых флагов: false опускается в JSON.
pub(crate) fn is_false(value: &bool) -> bool {
    !*value
}

#[cfg(test)]
mod tests;
