//! Модульные тесты Task 8: история, вкладки, выделение, команды, слои, привязка, drag и inline.

use std::collections::HashSet;
use std::io::Cursor;
use std::path::PathBuf;

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use crate::app::TabId;
use crate::app::*;
use crate::assets::{AssetStatus, AssetStore, ImageAsset, encode_data_url};
use crate::geometry::*;
use crate::model::*;
use crate::persistence::{FileFormat, ProjectFile, validate_project_file};

fn loc_id(id: &str) -> LocationId {
    LocationId::from(id)
}

fn pin(id: &str) -> AnchorId {
    AnchorId::from(id)
}

fn path_id(id: &str) -> PathId {
    PathId::from(id)
}

fn note_id(id: &str) -> NoteId {
    NoteId::from(id)
}

fn group_id(id: &str) -> GroupId {
    GroupId::from(id)
}

fn sample_project() -> Project {
    Project {
        title: "Земли Семи Ветров".to_owned(),
        locations: vec![
            Location {
                id: loc_id("loc-a"),
                title: "Старый перевал".to_owned(),
                description: "Горный тракт.".to_owned(),
                image: AssetId::from("asset-a"),
                x: 0.0,
                y: 0.0,
                width: 300.0,
                aspect: 1.5,
                anchors: vec![
                    Anchor {
                        id: pin("pin-a"),
                        name: "Северные ворота".to_owned(),
                        u: 0.2,
                        v: 0.2,
                        size: None,
                    },
                    Anchor {
                        id: pin("pin-b"),
                        name: "Смотровая".to_owned(),
                        u: 0.9,
                        v: 0.5,
                        size: None,
                    },
                ],
                z_index: 0,
                group_id: None,
                hidden: false,
                locked: false,
            },
            Location {
                id: loc_id("loc-b"),
                title: "Северная гавань".to_owned(),
                description: "Вольный порт.".to_owned(),
                image: AssetId::from("asset-b"),
                x: 500.0,
                y: 0.0,
                width: 200.0,
                aspect: 1.0,
                anchors: vec![Anchor {
                    id: pin("pin-c"),
                    name: "Рыночная площадь".to_owned(),
                    u: 0.5,
                    v: 0.5,
                    size: None,
                }],
                z_index: 0,
                group_id: None,
                hidden: false,
                locked: false,
            },
        ],
        paths: vec![Path {
            id: path_id("way-1"),
            from: pin("pin-a"),
            to: pin("pin-c"),
            name: "Соляной тракт".to_owned(),
            duration: "3 дня".to_owned(),
            travel_hours: 72.0,
            kind: PathKind::Road,
            shape: PathShape::Curved,
            routing: PathRouting::Over,
            bidirectional: false,
            bend: DEFAULT_BEND,
            waypoints: Vec::new(),
            description: "Караванная дорога.".to_owned(),
            z_index: DEFAULT_PATH_Z,
            hidden: false,
            locked: false,
        }],
        notes: vec![
            Note {
                id: note_id("note-1"),
                x: 30.0,
                y: 20.0,
                width: NOTE_DEFAULT_WIDTH,
                height: None,
                tone: NoteTone::Parchment,
                title: "Слух из таверны".to_owned(),
                text: "Текст заметки.".to_owned(),
                z_index: 0,
                group_id: None,
                attachment: None,
                hidden: false,
                locked: false,
            },
            Note {
                id: note_id("note-2"),
                x: 400.0,
                y: 300.0,
                width: NOTE_DEFAULT_WIDTH,
                height: None,
                tone: NoteTone::Ink,
                title: "Свободная заметка".to_owned(),
                text: "Текст.".to_owned(),
                z_index: 0,
                group_id: None,
                attachment: None,
                hidden: false,
                locked: false,
            },
        ],
        groups: Vec::new(),
    }
}

fn tab() -> AtlasTab {
    AtlasTab::with_project(TabId::new(1), sample_project())
}

fn location_opt<'a>(tab: &'a AtlasTab, id: &str) -> Option<&'a Location> {
    tab.project.locations.iter().find(|l| l.id == loc_id(id))
}

fn path_opt<'a>(tab: &'a AtlasTab, id: &str) -> Option<&'a Path> {
    tab.project.paths.iter().find(|p| p.id == path_id(id))
}

fn note_opt<'a>(tab: &'a AtlasTab, id: &str) -> Option<&'a Note> {
    tab.project.notes.iter().find(|n| n.id == note_id(id))
}

fn group_opt<'a>(tab: &'a AtlasTab, id: &str) -> Option<&'a Group> {
    tab.project.groups.iter().find(|g| g.id == group_id(id))
}

fn find_location<'a>(tab: &'a AtlasTab, id: &str) -> &'a Location {
    location_opt(tab, id).expect("location must exist")
}

fn find_path<'a>(tab: &'a AtlasTab, id: &str) -> &'a Path {
    path_opt(tab, id).expect("path must exist")
}

fn find_note<'a>(tab: &'a AtlasTab, id: &str) -> &'a Note {
    note_opt(tab, id).expect("note must exist")
}

fn find_group<'a>(tab: &'a AtlasTab, id: &str) -> &'a Group {
    group_opt(tab, id).expect("group must exist")
}

fn world(tab: &AtlasTab, anchor: &str) -> [f32; 2] {
    anchor_world_pos_by_id(&tab.project, &pin(anchor)).expect("anchor must exist")
}

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() <= 1e-3,
        "expected {expected}, got {actual}"
    );
}

fn assert_point_close(actual: [f32; 2], expected: [f32; 2]) {
    assert_close(actual[0], expected[0]);
    assert_close(actual[1], expected[1]);
}

/// Представление Location-привязки для существующих проверок полей `u, v, location_id`.
#[derive(Debug, Clone)]
struct LocationAttachmentView {
    location_id: LocationId,
    u: f32,
    v: f32,
}

fn location_attachment_view(attachment: &NoteAttachment) -> LocationAttachmentView {
    match attachment {
        NoteAttachment::Location { location_id, u, v } => LocationAttachmentView {
            location_id: location_id.clone(),
            u: *u,
            v: *v,
        },
        other => panic!("expected Location attachment, got {other:?}"),
    }
}

fn test_png_data_url() -> String {
    let image = RgbaImage::from_pixel(2, 2, Rgba([200, 40, 40, 255]));
    let mut cursor = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut cursor, ImageFormat::Png)
        .expect("test PNG must encode");
    encode_data_url("image/png", cursor.get_ref())
}

fn demo_asset(id: &str) -> ImageAsset {
    ImageAsset {
        id: AssetId::from(id),
        content_hash: "hash".to_owned(),
        original_data_url: test_png_data_url(),
        avif_data_url: None,
        width: 2,
        height: 2,
        thumbnail: None,
        status: AssetStatus::Pending,
    }
}

fn assert_project_valid(project: &Project) {
    let mut assets = AssetStore::default();
    for location in &project.locations {
        if !assets.contains_key(&location.image) {
            let asset = demo_asset(location.image.as_str());
            assets.insert(location.image.clone(), asset);
        }
    }
    let file = ProjectFile::from_domain(project, &assets, None);
    let file = file.expect("project DTO must build");
    validate_project_file(&file).expect("valid project");
}

fn max_locations_project() -> Project {
    let mut locations = Vec::with_capacity(MAX_LOCATIONS);
    for index in 0..MAX_LOCATIONS {
        locations.push(Location {
            id: LocationId::from(format!("loc-max-{index}")),
            title: "Локация".to_owned(),
            description: String::new(),
            image: AssetId::from("asset-test"),
            x: 0.0,
            y: 0.0,
            width: 100.0,
            aspect: 1.0,
            anchors: Vec::new(),
            z_index: DEFAULT_BLOCK_Z,
            group_id: None,
            hidden: false,
            locked: false,
        });
    }
    Project {
        title: "Лимит локаций".to_owned(),
        locations,
        paths: Vec::new(),
        notes: Vec::new(),
        groups: Vec::new(),
    }
}

fn max_notes_project() -> Project {
    let mut notes = Vec::with_capacity(MAX_NOTES);
    for index in 0..MAX_NOTES {
        notes.push(Note {
            id: NoteId::from(format!("note-max-{index}")),
            x: 0.0,
            y: 0.0,
            width: NOTE_DEFAULT_WIDTH,
            height: None,
            tone: NoteTone::Parchment,
            title: "Заметка".to_owned(),
            text: String::new(),
            z_index: DEFAULT_BLOCK_Z,
            group_id: None,
            attachment: None,
            hidden: false,
            locked: false,
        });
    }
    Project {
        title: "Лимит заметок".to_owned(),
        locations: Vec::new(),
        paths: Vec::new(),
        notes,
        groups: Vec::new(),
    }
}

fn max_anchors_and_paths_project() -> Project {
    let mut anchors = Vec::with_capacity(MAX_ANCHORS_PER_LOCATION);
    for index in 0..MAX_ANCHORS_PER_LOCATION {
        anchors.push(Anchor {
            id: AnchorId::from(format!("pin-max-{index}")),
            name: format!("Точка {}", index + 1),
            u: index as f32 / MAX_ANCHORS_PER_LOCATION as f32,
            v: 0.5,
            size: None,
        });
    }
    let location = Location {
        id: LocationId::from("loc-max"),
        title: "Локация с лимитами".to_owned(),
        description: String::new(),
        image: AssetId::from("asset-test"),
        x: 0.0,
        y: 0.0,
        width: 300.0,
        aspect: 1.5,
        anchors,
        z_index: DEFAULT_BLOCK_Z,
        group_id: None,
        hidden: false,
        locked: false,
    };
    let mut paths = Vec::with_capacity(MAX_PATHS);
    'outer: for from in 0..MAX_ANCHORS_PER_LOCATION {
        for to in (from + 1)..MAX_ANCHORS_PER_LOCATION {
            if paths.len() >= MAX_PATHS {
                break 'outer;
            }
            let index = paths.len();
            paths.push(Path {
                id: PathId::from(format!("way-max-{index}")),
                from: AnchorId::from(format!("pin-max-{from}")),
                to: AnchorId::from(format!("pin-max-{to}")),
                name: "Путь".to_owned(),
                duration: String::new(),
                travel_hours: 1.0,
                kind: PathKind::Road,
                shape: PathShape::Curved,
                routing: PathRouting::Over,
                bidirectional: false,
                bend: 0.0,
                waypoints: Vec::new(),
                description: String::new(),
                z_index: DEFAULT_PATH_Z,
                hidden: false,
                locked: false,
            });
        }
    }
    Project {
        title: "Лимит путей".to_owned(),
        locations: vec![location],
        paths,
        notes: Vec::new(),
        groups: Vec::new(),
    }
}

fn max_groups_project() -> Project {
    let mut project = sample_project();
    let mut groups = Vec::with_capacity(MAX_GROUPS);
    for index in 0..MAX_GROUPS {
        groups.push(Group {
            id: GroupId::from(format!("grp-max-{index}")),
            name: format!("Группа {index}"),
            color: GROUP_COLOR_CYCLE[index % GROUP_COLOR_CYCLE.len()],
            parent_id: None,
            hidden: false,
            locked: false,
        });
    }
    project.groups = groups;
    project
}

#[test]
fn history_records_undoes_redoes_and_clears_redo() {
    let mut history = History::new();
    assert!(!history.can_undo());
    assert!(!history.can_redo());
    let mut current = sample_project();
    assert!(!history.undo(&mut current));
    assert!(!history.redo(&mut current));

    let p0 = current.clone();
    current.title = "Версия 1".to_owned();
    assert!(
        !history.record(p0.clone(), &p0),
        "no change must not record"
    );
    assert_eq!(history.undo_len(), 0);
    assert!(history.record(p0.clone(), &current));
    assert_eq!(history.undo_len(), 1);
    assert!(history.can_undo());
    assert!(!history.can_redo());

    let p1 = current.clone();
    assert!(history.undo(&mut current));
    assert_eq!(current.title, p0.title);
    assert!(history.can_redo());
    assert_eq!(history.redo_len(), 1);
    assert!(history.redo(&mut current));
    assert_eq!(current.title, p1.title);
    assert_eq!(history.undo_len(), 1);
    assert_eq!(history.redo_len(), 0);

    assert!(history.undo(&mut current));
    let before_new = current.clone();
    current.title = "Версия 2".to_owned();
    assert!(history.record(before_new, &current));
    assert!(!history.can_redo(), "a new record must clear redo");
    assert_eq!(history.redo_len(), 0);
    assert_eq!(history.undo_len(), 1);
}

#[test]
fn history_limit_80_drops_the_oldest_snapshot() {
    assert_eq!(HISTORY_LIMIT, 80);
    let mut history = History::new();
    let mut current = sample_project();
    for index in 1..=HISTORY_LIMIT + 5 {
        let before = current.clone();
        current.title = format!("Версия {index}");
        assert!(history.record(before, &current));
    }
    assert_eq!(history.undo_len(), HISTORY_LIMIT);
    for _ in 0..HISTORY_LIMIT {
        assert!(history.undo(&mut current));
    }
    assert_eq!(current.title, "Версия 5");
    assert!(!history.can_undo());
    assert!(!history.undo(&mut current));
    assert_eq!(history.redo_len(), HISTORY_LIMIT);
}

#[test]
fn history_transactions_commit_cancel_and_ignore_nested_records() {
    let mut history = History::new();
    let p0 = sample_project();
    let mut current = p0.clone();

    history.begin_transaction(&p0);
    assert!(history.in_transaction());
    assert_eq!(history.transaction_snapshot(), Some(&p0));
    current.title = "A".to_owned();
    assert!(history.record(p0.clone(), &current));
    assert_eq!(
        history.undo_len(),
        0,
        "record inside a transaction adds no entry"
    );
    assert!(history.transaction_changed(&current));
    assert!(!history.undo(&mut current));
    assert!(!history.redo(&mut current));

    history.begin_transaction(&current);
    assert_eq!(
        history.transaction_snapshot(),
        Some(&p0),
        "a nested begin must keep the original snapshot"
    );
    current.title = "B".to_owned();
    assert!(history.commit_transaction(&current));
    assert!(!history.in_transaction());
    assert_eq!(history.undo_len(), 1);
    assert!(history.undo(&mut current));
    assert_eq!(current.title, p0.title);
    assert!(history.redo(&mut current));
    assert_eq!(current.title, "B");

    history.begin_transaction(&current);
    current.title = "C".to_owned();
    assert!(history.cancel_transaction(&mut current));
    assert_eq!(current.title, "B");
    assert_eq!(history.undo_len(), 1);
    assert!(!history.in_transaction());
    assert!(!history.cancel_transaction(&mut current));
    assert!(!history.commit_transaction(&current));
    assert_eq!(history.undo_len(), 1);
}

#[test]
fn history_clear_discards_snapshots_and_open_transaction() {
    let mut history = History::new();
    let mut current = sample_project();
    let p0 = current.clone();
    current.title = "A".to_owned();
    assert!(history.record(p0, &current));
    assert!(history.undo(&mut current));
    assert!(history.can_redo());

    history.begin_transaction(&current);
    current.title = "B".to_owned();
    assert!(history.record(sample_project(), &current));
    assert!(history.in_transaction());
    assert_eq!(history.undo_len(), 0);
    history.clear();
    assert!(!history.in_transaction());
    assert!(!history.can_undo());
    assert!(!history.can_redo());
    assert_eq!(history.undo_len(), 0);
    assert_eq!(history.redo_len(), 0);
    assert!(history.transaction_snapshot().is_none());

    let before = current.clone();
    assert!(!history.cancel_transaction(&mut current));
    assert_eq!(current, before);
    assert!(!history.commit_transaction(&current));
    assert!(!history.undo(&mut current));
    assert!(!history.redo(&mut current));
    assert_eq!(current, before);
}

#[test]
fn tab_new_with_project_titles_and_save_state() {
    let mut empty = AtlasTab::new(TabId::new(7));
    assert_eq!(empty.tab_id, TabId::new(7));
    assert_eq!(empty.project.title, NEW_TAB_TITLE);
    assert_eq!(empty.display_title(), NEW_TAB_TITLE);
    assert_eq!(empty.save_state(), SaveState::Draft);
    assert!(!empty.dirty());
    assert!(empty.assets.is_empty());
    assert_eq!(empty.camera, Camera::default());
    assert_eq!(empty.tool, Tool::Select);
    assert_eq!(empty.selection, Selection::None);
    assert_eq!(empty.current_path, None);
    assert_eq!(empty.saved_snapshot, None);
    empty.project.title = "   ".to_owned();
    assert_eq!(empty.display_title(), UNTITLED_PROJECT);

    let mut tab = self::tab();
    assert_eq!(tab.display_title(), "Земли Семи Ветров");
    assert_eq!(tab.save_state(), SaveState::Draft);
    assert!(!tab.dirty());
    add_note(&mut tab, 1.0, 2.0).expect("note must be added");
    assert!(tab.dirty(), "an edited draft with history is dirty");
    assert_eq!(tab.save_state(), SaveState::Draft);
    assert!(tab.undo());
    assert!(!tab.dirty(), "undoing back to the initial draft is clean");

    tab.history.begin_transaction(&tab.project);
    tab.project.title = "Черновик".to_owned();
    assert!(
        tab.dirty(),
        "uncommitted transaction changes make the draft dirty"
    );
    assert_eq!(tab.save_state(), SaveState::Draft);
    tab.history.cancel_transaction(&mut tab.project);
    assert!(!tab.dirty());

    tab.mark_saved();
    assert_eq!(tab.save_state(), SaveState::Saved);
    assert!(!tab.dirty());
    assert_eq!(
        tab.saved_snapshot.as_ref().map(|p| p.title.clone()),
        Some(tab.project.title.clone())
    );
    tab.project.title = "Изменено".to_owned();
    assert_eq!(tab.save_state(), SaveState::Dirty);
    assert!(tab.dirty());
    let path = PathBuf::from("atlas.gridmap");
    tab.mark_saved_to(path.clone());
    assert_eq!(tab.current_path, Some(path));
    assert_eq!(tab.save_state(), SaveState::Saved);
    assert!(!tab.dirty());
}

#[test]
fn tab_undo_and_redo_reset_transient_state_and_prune_references() {
    let mut tab = self::tab();
    let way_2 = add_path(&mut tab, &pin("pin-b"), &pin("pin-c")).expect("second path");
    tab.history.clear();
    tab.tool = Tool::Road;
    tab.selection = Selection::Path(way_2.clone());
    tab.set_route_highlight([path_id("way-1"), way_2.clone()]);
    tab.drag = Some(DragSession {
        kind: DragKind::Move,
        dx: 1.0,
        dy: 2.0,
        moved: true,
        start_height: 0.0,
        start_u: 0.0,
        start_v: 0.0,
        start_size: 0.0,
    });
    tab.inline_edit = Some(InlineEdit {
        target: InlineTarget::PathName(path_id("way-1")),
        original: "Соляной тракт".to_owned(),
        text: "Черновик".to_owned(),
    });

    let before = tab.project.clone();
    tab.project.paths.retain(|p| p.id != way_2);
    assert!(tab.history.record(before, &tab.project));
    assert!(tab.undo());
    assert!(tab.drag.is_none());
    assert!(tab.inline_edit.is_none());
    assert_eq!(tab.tool, Tool::Road, "undo must not reset the active tool");
    assert_eq!(tab.selection, Selection::Path(way_2.clone()));
    assert!(path_opt(&tab, way_2.as_str()).is_some());
    let highlight = tab.route_highlight.as_ref().expect("highlight must stay");
    assert!(highlight.contains(&way_2));
    assert!(highlight.contains(&path_id("way-1")));

    tab.tool = Tool::Road;
    tab.drag = Some(DragSession {
        kind: DragKind::Move,
        dx: 0.0,
        dy: 0.0,
        moved: false,
        start_height: 0.0,
        start_u: 0.0,
        start_v: 0.0,
        start_size: 0.0,
    });
    tab.inline_edit = Some(InlineEdit {
        target: InlineTarget::NoteTitle(note_id("note-1")),
        original: "Слух из таверны".to_owned(),
        text: "Слух".to_owned(),
    });
    assert!(tab.redo());
    assert!(tab.drag.is_none());
    assert!(tab.inline_edit.is_none());
    assert_eq!(tab.tool, Tool::Road, "redo must not reset the active tool");
    assert_eq!(tab.selection, Selection::None);
    assert!(path_opt(&tab, way_2.as_str()).is_none());
    assert_eq!(tab.route_highlight, Some(HashSet::from([path_id("way-1")])));
}

#[test]
fn tab_selection_normalization_collapses_multi_and_prunes_missing() {
    let mut tab = self::tab();
    tab.selection = Selection::Location(loc_id("missing"));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::None);

    tab.selection = Selection::Anchor(pin("missing"));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::None);
    tab.selection = Selection::Anchor(pin("pin-a"));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::Anchor(pin("pin-a")));

    tab.selection = Selection::Path(path_id("missing"));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::None);
    tab.selection = Selection::Note(note_id("missing"));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::None);
    tab.selection = Selection::Group(group_id("missing"));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::None);

    tab.selection = Selection::Multi(HashSet::from([BlockRef::Location(loc_id("loc-a"))]));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::Location(loc_id("loc-a")));

    tab.selection = Selection::Multi(HashSet::from([BlockRef::Note(note_id("note-2"))]));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::Note(note_id("note-2")));

    tab.selection = Selection::Multi(HashSet::from([
        BlockRef::Location(loc_id("loc-a")),
        BlockRef::Location(loc_id("missing")),
    ]));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::Location(loc_id("loc-a")));

    tab.selection = Selection::Multi(HashSet::from([BlockRef::Location(loc_id("missing"))]));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::None);

    tab.selection = Selection::Multi(HashSet::from([
        BlockRef::Location(loc_id("loc-a")),
        BlockRef::Note(note_id("note-2")),
    ]));
    tab.normalize_selection();
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-2")),
        ]))
    );
}

#[test]
fn tab_clicks_respect_groups_modifiers_and_single_selection_rules() {
    let mut tab = self::tab();
    tab.click_block(BlockRef::Location(loc_id("loc-a")), SelectModifiers::NONE);
    assert_eq!(tab.selection, Selection::Location(loc_id("loc-a")));
    tab.click_block(BlockRef::Note(note_id("note-2")), SelectModifiers::NONE);
    assert_eq!(tab.selection, Selection::Note(note_id("note-2")));

    tab.click_block(BlockRef::Location(loc_id("missing")), SelectModifiers::NONE);
    assert_eq!(tab.selection, Selection::Note(note_id("note-2")));

    // Additive clicks build a Multi selection and toggle blocks.
    tab.click_block(BlockRef::Location(loc_id("loc-a")), SelectModifiers::SHIFT);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-2")),
        ]))
    );
    tab.click_block(BlockRef::Location(loc_id("loc-a")), SelectModifiers::CTRL);
    assert_eq!(tab.selection, Selection::Note(note_id("note-2")));

    // A group member click selects the whole group unless Alt is held.
    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ],
    )
    .expect("group must be created");
    tab.clear_selection();
    assert_eq!(tab.selection, Selection::None);
    tab.click_block(BlockRef::Location(loc_id("loc-a")), SelectModifiers::NONE);
    assert_eq!(tab.selection, Selection::Group(group.clone()));
    tab.click_block(BlockRef::Note(note_id("note-1")), SelectModifiers::ALT);
    assert_eq!(tab.selection, Selection::Note(note_id("note-1")));
    tab.click_block(BlockRef::Location(loc_id("loc-a")), SelectModifiers::SHIFT);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ]))
    );

    // Anchors and paths are always selected alone.
    tab.click_anchor(pin("pin-a"));
    assert_eq!(tab.selection, Selection::Anchor(pin("pin-a")));
    tab.click_anchor(pin("missing"));
    assert_eq!(tab.selection, Selection::Anchor(pin("pin-a")));
    tab.click_path(path_id("way-1"));
    assert_eq!(tab.selection, Selection::Path(path_id("way-1")));
    tab.click_path(path_id("missing"));
    assert_eq!(tab.selection, Selection::Path(path_id("way-1")));

    tab.select_blocks(
        [
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Location(loc_id("missing")),
        ],
        false,
    );
    assert_eq!(tab.selection, Selection::Location(loc_id("loc-a")));
    tab.select_blocks([BlockRef::Note(note_id("note-2"))], true);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-2")),
        ]))
    );
    tab.select_blocks([BlockRef::Note(note_id("note-2"))], true);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-2")),
        ])),
        "additive selection is a union and must not toggle blocks off"
    );
    tab.select_blocks([BlockRef::Location(loc_id("missing"))], false);
    assert_eq!(tab.selection, Selection::None);
}

#[test]
fn tab_additive_click_from_group_selection_toggles_individual_blocks() {
    let mut tab = self::tab();
    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ],
    )
    .expect("group must be created");
    assert_eq!(tab.selection, Selection::Group(group.clone()));

    // Shift/Ctrl-click on a group member toggles that block off the additive selection.
    tab.click_block(BlockRef::Location(loc_id("loc-a")), SelectModifiers::SHIFT);
    assert_eq!(tab.selection, Selection::Note(note_id("note-1")));

    // Ctrl-click on an outside block adds it to the current group members.
    tab.click_block(BlockRef::Location(loc_id("loc-a")), SelectModifiers::NONE);
    assert_eq!(tab.selection, Selection::Group(group));
    tab.click_block(BlockRef::Note(note_id("note-2")), SelectModifiers::CTRL);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
            BlockRef::Note(note_id("note-2")),
        ]))
    );

    // A repeated additive click removes the outside block again.
    tab.click_block(BlockRef::Note(note_id("note-2")), SelectModifiers::CTRL);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ]))
    );

    // Shift-clicking the remaining group member collapses to the other single block.
    tab.click_block(BlockRef::Location(loc_id("loc-a")), SelectModifiers::SHIFT);
    assert_eq!(tab.selection, Selection::Note(note_id("note-1")));
}

#[test]
fn tab_route_highlight_sets_prunes_and_clears() {
    let mut tab = self::tab();
    tab.set_route_highlight([path_id("way-1")]);
    assert_eq!(tab.route_highlight, Some(HashSet::from([path_id("way-1")])));
    tab.set_route_highlight([path_id("way-1"), path_id("way-missing")]);
    tab.prune_route_highlight();
    assert_eq!(tab.route_highlight, Some(HashSet::from([path_id("way-1")])));
    tab.set_route_highlight([path_id("way-missing")]);
    tab.prune_route_highlight();
    assert_eq!(tab.route_highlight, None);
    tab.set_route_highlight([path_id("way-1")]);
    tab.clear_route_highlight();
    assert_eq!(tab.route_highlight, None);
    tab.set_route_highlight(Vec::new());
    assert_eq!(tab.route_highlight, None);
}

#[test]
fn add_location_sanitizes_inputs_and_selects_the_new_location() {
    let mut tab = self::tab();
    let count = tab.project.locations.len();
    let undo_before = tab.history.undo_len();
    let id = add_location(
        &mut tab,
        "Новая локация",
        AssetId::from("asset-new"),
        f32::NAN,
        f32::INFINITY,
        10.0,
        f32::NAN,
    )
    .expect("location must be added");
    let location = find_location(&tab, id.as_str());
    assert_eq!(location.title, "Новая локация");
    assert_eq!(location.description, "");
    assert_eq!(location.image, AssetId::from("asset-new"));
    assert_eq!(location.x, 0.0);
    assert_eq!(location.y, 0.0);
    assert_eq!(location.width, MIN_LOCATION_WIDTH);
    assert_eq!(location.aspect, 1.0);
    assert!(location.anchors.is_empty());
    assert_eq!(location.z_index, DEFAULT_BLOCK_Z);
    assert_eq!(location.group_id, None);
    assert_eq!(tab.selection, Selection::Location(id.clone()));
    assert_eq!(tab.project.locations.len(), count + 1);
    assert_eq!(tab.history.undo_len(), undo_before + 1);
    assert!(
        tab.assets.is_empty(),
        "adding a location must not touch AssetStore"
    );

    let wide = add_location(
        &mut tab,
        "Широкая",
        AssetId::from("asset-w"),
        10.0,
        20.0,
        5000.0,
        2.0,
    )
    .expect("location must be added");
    let wide_location = find_location(&tab, wide.as_str());
    assert_eq!(wide_location.width, MAX_LOCATION_WIDTH);
    assert_eq!(wide_location.x, 10.0);
    assert_eq!(wide_location.y, 20.0);
    assert_eq!(wide_location.aspect, 2.0);
    assert!(tab.undo());
    assert!(location_opt(&tab, wide.as_str()).is_none());
}

#[test]
fn move_resize_and_position_keep_attached_notes_in_sync() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let attachment = location_attachment_view(
        &find_note(&tab, "note-1")
            .attachment
            .clone()
            .expect("note must be attached"),
    );
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_close(find_note(&tab, "note-1").x, 30.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);

    assert!(move_location(&mut tab, &loc_id("loc-a"), 50.0, -20.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (50.0, -20.0)
    );
    assert_close(find_note(&tab, "note-1").x, 80.0);
    assert_close(find_note(&tab, "note-1").y, 0.0);
    assert_eq!(find_note(&tab, "note-2").x, 400.0);
    assert_eq!(find_note(&tab, "note-2").y, 300.0);

    assert!(set_location_position(
        &mut tab,
        &loc_id("loc-a"),
        100.0,
        50.0
    ));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (100.0, 50.0)
    );
    assert_close(find_note(&tab, "note-1").x, 130.0);
    assert_close(find_note(&tab, "note-1").y, 70.0);

    assert!(resize_location(&mut tab, &loc_id("loc-a"), 600.0));
    assert_eq!(find_location(&tab, "loc-a").width, 600.0);
    assert_close(find_note(&tab, "note-1").x, 160.0);
    assert_close(find_note(&tab, "note-1").y, 90.0);
    let resized_attachment = location_attachment_view(
        &find_note(&tab, "note-1")
            .attachment
            .clone()
            .expect("note must stay attached"),
    );
    assert_close(resized_attachment.u, 0.1);
    assert_close(resized_attachment.v, 0.1);

    assert!(resize_location(&mut tab, &loc_id("loc-a"), 10.0));
    assert_eq!(find_location(&tab, "loc-a").width, MIN_LOCATION_WIDTH);
    assert!(resize_location(&mut tab, &loc_id("loc-a"), 5000.0));
    assert_eq!(find_location(&tab, "loc-a").width, MAX_LOCATION_WIDTH);

    let undo_len = tab.history.undo_len();
    assert!(!resize_location(&mut tab, &loc_id("loc-a"), f32::NAN));
    assert!(!resize_location(
        &mut tab,
        &loc_id("loc-a"),
        MAX_LOCATION_WIDTH
    ));
    assert!(!move_location(&mut tab, &loc_id("loc-a"), 0.0, 0.0));
    assert!(!move_location(
        &mut tab,
        &loc_id("loc-a"),
        f32::INFINITY,
        0.0
    ));
    assert!(!set_location_position(
        &mut tab,
        &loc_id("loc-a"),
        f32::NAN,
        0.0
    ));
    assert!(!move_location(&mut tab, &loc_id("missing"), 10.0, 0.0));
    assert!(!resize_location(&mut tab, &loc_id("missing"), 400.0));
    assert_eq!(tab.history.undo_len(), undo_len);

    assert!(tab.undo());
    assert_eq!(find_location(&tab, "loc-a").width, MIN_LOCATION_WIDTH);
    assert_close(find_note(&tab, "note-1").x, 118.0);
    assert_close(find_note(&tab, "note-1").y, 62.0);
}

#[test]
fn location_title_and_description_setters_are_noops_for_same_values() {
    let mut tab = self::tab();
    let undo_before = tab.history.undo_len();
    assert!(set_location_title(&mut tab, &loc_id("loc-a"), "Новое имя"));
    assert_eq!(find_location(&tab, "loc-a").title, "Новое имя");
    assert!(!set_location_title(&mut tab, &loc_id("loc-a"), "Новое имя"));
    assert!(set_location_description(
        &mut tab,
        &loc_id("loc-a"),
        "Новое описание"
    ));
    assert_eq!(find_location(&tab, "loc-a").description, "Новое описание");
    assert!(!set_location_description(
        &mut tab,
        &loc_id("loc-a"),
        "Новое описание"
    ));
    assert!(!set_location_title(&mut tab, &loc_id("missing"), "X"));
    assert!(!set_location_description(&mut tab, &loc_id("missing"), "X"));
    assert_eq!(tab.history.undo_len(), undo_before + 2);
}

#[test]
fn delete_location_cascades_and_preserves_assets_for_undo() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let note_pos = (find_note(&tab, "note-1").x, find_note(&tab, "note-1").y);
    let extra_path = add_path(&mut tab, &pin("pin-b"), &pin("pin-c")).expect("second path");
    tab.set_route_highlight([path_id("way-1"), extra_path.clone()]);
    tab.selection = Selection::Path(path_id("way-1"));
    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-2")),
        ],
    )
    .expect("group must be created");
    assert!(remove_from_group(
        &mut tab,
        &group,
        &BlockRef::Note(note_id("note-2"))
    ));
    assert!(group_opt(&tab, group.as_str()).is_some());

    let image_id = find_location(&tab, "loc-a").image.clone();
    tab.assets
        .insert(image_id.clone(), demo_asset(image_id.as_str()));
    let undo_before = tab.history.undo_len();
    assert!(delete_location(&mut tab, &loc_id("loc-a")));

    assert!(location_opt(&tab, "loc-a").is_none());
    assert!(location_opt(&tab, "loc-b").is_some());
    assert!(path_opt(&tab, "way-1").is_none());
    assert!(path_opt(&tab, extra_path.as_str()).is_none());
    assert!(group_opt(&tab, group.as_str()).is_none());
    let detached = find_note(&tab, "note-1");
    assert_eq!(detached.attachment, None);
    assert_eq!((detached.x, detached.y), note_pos);
    assert!(note_opt(&tab, "note-2").is_some());
    assert!(
        tab.assets.contains_key(&image_id),
        "assets must survive deletion"
    );
    assert_eq!(tab.selection, Selection::None);
    assert_eq!(tab.route_highlight, None);
    assert_eq!(tab.history.undo_len(), undo_before + 1);

    assert!(tab.undo());
    assert!(location_opt(&tab, "loc-a").is_some());
    assert!(path_opt(&tab, "way-1").is_some());
    assert!(path_opt(&tab, extra_path.as_str()).is_some());
    assert!(group_opt(&tab, group.as_str()).is_some());
    assert_eq!(
        find_note(&tab, "note-1")
            .attachment
            .as_ref()
            .map(|a| location_attachment_view(a).location_id),
        Some(loc_id("loc-a"))
    );
    assert!(tab.assets.contains_key(&image_id));
    assert!(!delete_location(&mut tab, &loc_id("loc-missing")));
}

#[test]
fn add_delete_anchor_clamps_coordinates_and_cascades_paths() {
    let mut tab = self::tab();
    let anchor_id =
        add_anchor(&mut tab, &loc_id("loc-a"), -0.5, 1.5).expect("anchor must be added");
    let added = find_location(&tab, "loc-a")
        .anchors
        .iter()
        .find(|a| a.id == anchor_id)
        .expect("added anchor must exist");
    assert_eq!(added.name, "Точка 3");
    assert_eq!(added.u, 0.0);
    assert_eq!(added.v, 1.0);
    assert_eq!(tab.selection, Selection::Anchor(anchor_id.clone()));
    assert_eq!(add_anchor(&mut tab, &loc_id("loc-a"), f32::NAN, 0.5), None);
    assert_eq!(
        add_anchor(&mut tab, &loc_id("loc-a"), 0.5, f32::INFINITY),
        None
    );
    assert_eq!(add_anchor(&mut tab, &loc_id("loc-missing"), 0.5, 0.5), None);

    tab.selection = Selection::Anchor(pin("pin-a"));
    tab.set_route_highlight([path_id("way-1")]);
    let undo_before = tab.history.undo_len();
    assert!(delete_anchor(&mut tab, &pin("pin-a")));
    assert!(
        find_location(&tab, "loc-a")
            .anchors
            .iter()
            .all(|a| a.id != pin("pin-a"))
    );
    assert!(path_opt(&tab, "way-1").is_none());
    assert_eq!(tab.selection, Selection::Location(loc_id("loc-a")));
    assert_eq!(tab.route_highlight, None);
    assert_eq!(tab.history.undo_len(), undo_before + 1);
    assert!(!delete_anchor(&mut tab, &pin("pin-a")));
    assert!(!delete_anchor(&mut tab, &pin("pin-missing")));

    assert!(set_anchor_name(&mut tab, &pin("pin-b"), "Новое имя"));
    let renamed = find_location(&tab, "loc-a")
        .anchors
        .iter()
        .find(|a| a.id == pin("pin-b"))
        .expect("anchor must exist");
    assert_eq!(renamed.name, "Новое имя");
    assert!(!set_anchor_name(&mut tab, &pin("pin-b"), "Новое имя"));
    assert!(!set_anchor_name(&mut tab, &pin("pin-missing"), "X"));
}

#[test]
fn add_path_validates_anchors_allows_parallel_paths_and_defaults() {
    let mut tab = self::tab();
    tab.tool = Tool::Road;
    let undo_before = tab.history.undo_len();
    let new_id = add_path(&mut tab, &pin("pin-b"), &pin("pin-c")).expect("path must be added");
    let path = find_path(&tab, new_id.as_str());
    assert_eq!(path.from, pin("pin-b"));
    assert_eq!(path.to, pin("pin-c"));
    assert_eq!(path.name, "Новый путь");
    assert_eq!(path.duration, "");
    assert_eq!(path.travel_hours, DEFAULT_TRAVEL_HOURS);
    assert_eq!(path.kind, PathKind::Road);
    assert_eq!(path.shape, PathShape::Curved);
    assert_eq!(path.routing, PathRouting::Over);
    assert_eq!(path.bend, DEFAULT_BEND);
    assert!(path.waypoints.is_empty());
    assert_eq!(path.description, "");
    assert_eq!(path.z_index, DEFAULT_PATH_Z);
    assert_eq!(tab.selection, Selection::Path(new_id.clone()));
    assert_eq!(tab.tool, Tool::Road, "add_path must keep the active tool");
    assert!(
        tab.inline_edit.is_none(),
        "add_path must not open inline editing"
    );
    assert_eq!(tab.history.undo_len(), undo_before + 1);

    let undo_after = tab.history.undo_len();
    assert_eq!(
        add_path(&mut tab, &pin("pin-missing"), &pin("pin-c")),
        Err(PathError::AnchorNotFound(pin("pin-missing")))
    );
    assert_eq!(
        add_path(&mut tab, &pin("pin-a"), &pin("pin-missing")),
        Err(PathError::AnchorNotFound(pin("pin-missing")))
    );
    assert_eq!(
        add_path(&mut tab, &pin("pin-a"), &pin("pin-a")),
        Err(PathError::SameAnchor)
    );
    let parallel =
        add_path(&mut tab, &pin("pin-a"), &pin("pin-c")).expect("parallel path must be added");
    assert_ne!(parallel, path_id("way-1"));
    let parallel_path = find_path(&tab, parallel.as_str());
    assert_eq!(parallel_path.from, pin("pin-a"));
    assert_eq!(parallel_path.to, pin("pin-c"));
    let reverse = add_path(&mut tab, &pin("pin-c"), &pin("pin-a"))
        .expect("reverse parallel path must be added");
    assert_ne!(reverse, parallel);
    let reverse_path = find_path(&tab, reverse.as_str());
    assert_eq!(reverse_path.from, pin("pin-c"));
    assert_eq!(reverse_path.to, pin("pin-a"));
    assert_eq!(tab.history.undo_len(), undo_after + 2);
    assert_eq!(tab.project.paths.len(), 4);
    assert_eq!(tab.tool, Tool::Road);
    assert!(tab.inline_edit.is_none());
}

#[test]
fn swap_path_direction_mirrors_bend_and_waypoints() {
    let mut tab = self::tab();
    let a = world(&tab, "pin-a");
    let b = world(&tab, "pin-c");
    let path = tab
        .project
        .paths
        .iter_mut()
        .find(|p| p.id == path_id("way-1"))
        .expect("path must exist");
    path.bend = 0.2;
    path.waypoints = vec![
        PathWaypoint {
            along: 0.25,
            across: 0.5,
        },
        PathWaypoint {
            along: 0.75,
            across: -0.25,
        },
    ];
    let w1 = path.waypoints[0].to_world(a, b);
    let w2 = path.waypoints[1].to_world(a, b);

    assert!(swap_path_direction(&mut tab, &path_id("way-1")));
    let swapped = find_path(&tab, "way-1");
    assert_eq!(swapped.from, pin("pin-c"));
    assert_eq!(swapped.to, pin("pin-a"));
    assert_close(swapped.bend, -0.2);
    assert_eq!(swapped.waypoints.len(), 2);
    assert_close(swapped.waypoints[0].along, 0.25);
    assert_close(swapped.waypoints[0].across, 0.25);
    assert_close(swapped.waypoints[1].along, 0.75);
    assert_close(swapped.waypoints[1].across, -0.5);
    assert_point_close(swapped.waypoints[0].to_world(b, a), w2);
    assert_point_close(swapped.waypoints[1].to_world(b, a), w1);
    assert!(!swap_path_direction(&mut tab, &path_id("way-missing")));
}

#[test]
fn path_setters_update_fields_and_reject_invalid_values() {
    let mut tab = self::tab();
    let id = path_id("way-1");
    let undo_before = tab.history.undo_len();
    assert!(set_path_name(&mut tab, &id, "Новое имя"));
    assert_eq!(find_path(&tab, "way-1").name, "Новое имя");
    assert!(!set_path_name(&mut tab, &id, "Новое имя"));
    assert!(set_path_duration(&mut tab, &id, "2 дня"));
    assert_eq!(find_path(&tab, "way-1").duration, "2 дня");
    assert!(!set_path_duration(&mut tab, &id, "2 дня"));
    assert!(set_path_description(&mut tab, &id, "Новое описание"));
    assert_eq!(find_path(&tab, "way-1").description, "Новое описание");
    assert!(!set_path_description(&mut tab, &id, "Новое описание"));
    assert!(set_path_kind(&mut tab, &id, PathKind::Secret));
    assert_eq!(find_path(&tab, "way-1").kind, PathKind::Secret);
    assert!(!set_path_kind(&mut tab, &id, PathKind::Secret));
    assert!(set_path_bend(&mut tab, &id, 0.3));
    assert_eq!(find_path(&tab, "way-1").bend, 0.3);
    assert!(!set_path_bend(&mut tab, &id, 0.3));
    assert!(set_path_travel_hours(&mut tab, &id, 12.5));
    assert_eq!(find_path(&tab, "way-1").travel_hours, 12.5);
    assert!(!set_path_travel_hours(&mut tab, &id, 12.5));
    assert_eq!(tab.history.undo_len(), undo_before + 6);

    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(!set_path_travel_hours(&mut tab, &id, bad), "hours {bad}");
    }
    assert!(!set_path_bend(&mut tab, &id, f32::NAN));
    assert!(!set_path_bend(&mut tab, &id, f32::INFINITY));
    assert!(!set_path_name(&mut tab, &path_id("way-missing"), "X"));
    assert_eq!(tab.history.undo_len(), undo_before + 6);

    tab.selection = Selection::Path(id.clone());
    tab.set_route_highlight([id.clone()]);
    assert!(delete_path(&mut tab, &id));
    assert!(path_opt(&tab, "way-1").is_none());
    assert_eq!(tab.selection, Selection::None);
    assert_eq!(tab.route_highlight, None);
    assert!(!delete_path(&mut tab, &id));
}

#[test]
fn path_time_units_and_bidirectional_actions_keep_label_and_hours_in_sync() {
    let mut tab = self::tab();
    let id = path_id("way-1");
    let undo_before = tab.history.undo_len();

    assert!(set_path_time(&mut tab, &id, 30.0, TimeUnit::Minute));
    let path = find_path(&tab, "way-1");
    assert_eq!(path.duration, "30 минут");
    assert!((path.travel_hours - 0.5).abs() < 1e-5, "30 мин = 0,5 ч");
    assert!(!set_path_time(&mut tab, &id, 30.0, TimeUnit::Minute));

    assert!(set_path_time(&mut tab, &id, 2.0, TimeUnit::Day));
    let path = find_path(&tab, "way-1");
    assert_eq!(path.duration, "2 дня");
    assert!((path.travel_hours - 48.0).abs() < 1e-5);

    assert!(set_path_duration(&mut tab, &id, "1 час"));
    let path = find_path(&tab, "way-1");
    assert_eq!(path.duration, "1 час");
    assert!((path.travel_hours - 1.0).abs() < 1e-5);
    assert!(
        !set_path_duration(&mut tab, &id, "долго"),
        "неразбираемая подпись не меняет часы"
    );
    assert_eq!(find_path(&tab, "way-1").duration, "1 час");
    assert!((find_path(&tab, "way-1").travel_hours - 1.0).abs() < 1e-5);

    assert!(set_path_travel_hours(&mut tab, &id, 12.5));
    let path = find_path(&tab, "way-1");
    assert_eq!(path.duration, "12,5 часа");
    assert!((path.travel_hours - 12.5).abs() < 1e-5);

    assert!(set_path_time(&mut tab, &id, 45.0, TimeUnit::Second));
    let path = find_path(&tab, "way-1");
    assert_eq!(path.duration, "45 секунд");
    assert!((path.travel_hours - 45.0 / 3600.0).abs() < 1e-6);

    assert!(set_path_bidirectional(&mut tab, &id, true));
    assert!(find_path(&tab, "way-1").bidirectional);
    assert!(!set_path_bidirectional(&mut tab, &id, true));
    assert_eq!(tab.history.undo_len(), undo_before + 6);
    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(!set_path_time(&mut tab, &id, bad, TimeUnit::Hour), "{bad}");
    }
    assert_eq!(find_path(&tab, "way-1").duration, "45 секунд");
    assert!(!set_path_bidirectional(
        &mut tab,
        &path_id("way-missing"),
        true
    ));
}

#[test]
fn path_shape_and_routing_manage_default_waypoints_and_keep_stored_data() {
    let mut tab = self::tab();
    let id = path_id("way-1");
    let a = world(&tab, "pin-a");
    let b = world(&tab, "pin-c");
    let flex_defaults = default_waypoints(a, b, PathShape::Flex);
    let angular_defaults = default_waypoints(a, b, PathShape::Angular);
    assert!(
        !angular_defaults.is_empty(),
        "diagonal chord needs angular bends"
    );

    assert!(set_path_shape(&mut tab, &id, PathShape::Flex));
    assert_eq!(find_path(&tab, "way-1").shape, PathShape::Flex);
    assert_eq!(find_path(&tab, "way-1").waypoints, flex_defaults);
    assert_eq!(find_path(&tab, "way-1").bend, DEFAULT_BEND);

    assert!(set_path_shape(&mut tab, &id, PathShape::Angular));
    assert_eq!(find_path(&tab, "way-1").shape, PathShape::Angular);
    assert_eq!(find_path(&tab, "way-1").waypoints, angular_defaults);

    let stored = find_path(&tab, "way-1").waypoints.clone();
    assert!(set_path_shape(&mut tab, &id, PathShape::Curved));
    assert_eq!(find_path(&tab, "way-1").shape, PathShape::Curved);
    assert_eq!(
        find_path(&tab, "way-1").waypoints,
        stored,
        "Curved keeps stored waypoints"
    );
    assert!(!set_path_shape(&mut tab, &id, PathShape::Curved));

    assert!(set_path_bend(&mut tab, &id, -0.35));
    let bend = find_path(&tab, "way-1").bend;
    assert!(set_path_routing(&mut tab, &id, PathRouting::Around));
    let path = find_path(&tab, "way-1");
    assert_eq!(path.routing, PathRouting::Around);
    assert_eq!(path.bend, bend);
    assert_eq!(path.waypoints, stored);
    assert!(!set_path_routing(&mut tab, &id, PathRouting::Around));
    assert!(set_path_routing(&mut tab, &id, PathRouting::Over));
    assert_eq!(find_path(&tab, "way-1").waypoints, stored);
    assert_eq!(find_path(&tab, "way-1").bend, bend);
    assert!(!set_path_shape(
        &mut tab,
        &path_id("way-missing"),
        PathShape::Flex
    ));
    assert!(!set_path_routing(
        &mut tab,
        &path_id("way-missing"),
        PathRouting::Around
    ));
}

#[test]
fn waypoint_actions_add_remove_reset_clamp_and_limit() {
    let mut tab = self::tab();
    let id = path_id("way-1");
    assert!(add_waypoint(&mut tab, &id));
    assert_eq!(
        find_path(&tab, "way-1").waypoints,
        vec![PathWaypoint {
            along: 0.5,
            across: 0.0
        }]
    );
    assert!(add_waypoint(&mut tab, &id));
    assert_eq!(find_path(&tab, "way-1").waypoints.len(), 2);
    assert_close(find_path(&tab, "way-1").waypoints[1].along, 0.75);
    assert!(remove_last_waypoint(&mut tab, &id));
    assert_eq!(find_path(&tab, "way-1").waypoints.len(), 1);
    assert!(remove_last_waypoint(&mut tab, &id));
    assert!(find_path(&tab, "way-1").waypoints.is_empty());
    assert!(!remove_last_waypoint(&mut tab, &id));
    assert!(!reset_waypoints(&mut tab, &id));

    assert!(set_path_shape(&mut tab, &id, PathShape::Flex));
    let a = world(&tab, "pin-a");
    let b = world(&tab, "pin-c");
    let flex_defaults = default_waypoints(a, b, PathShape::Flex);
    assert!(set_waypoint(&mut tab, &id, 0, 0.5, 0.2));
    assert_ne!(find_path(&tab, "way-1").waypoints, flex_defaults);
    assert!(reset_waypoints(&mut tab, &id));
    assert_eq!(find_path(&tab, "way-1").waypoints, flex_defaults);
    assert!(!reset_waypoints(&mut tab, &id));

    assert!(set_waypoint(&mut tab, &id, 0, 99.0, -99.0));
    let clamped = find_path(&tab, "way-1").waypoints[0];
    assert_eq!(clamped.along, MAX_WAYPOINT_ALONG);
    assert_eq!(clamped.across, MIN_WAYPOINT_ACROSS);
    assert!(!set_waypoint(&mut tab, &id, 0, f32::NAN, 0.0));
    assert!(!set_waypoint(&mut tab, &id, 0, 0.0, f32::INFINITY));
    assert!(!set_waypoint(&mut tab, &id, 99, 0.0, 0.0));
    assert!(!set_waypoint(
        &mut tab,
        &id,
        0,
        MAX_WAYPOINT_ALONG,
        MIN_WAYPOINT_ACROSS
    ));

    while find_path(&tab, "way-1").waypoints.len() < MAX_WAYPOINTS {
        assert!(add_waypoint(&mut tab, &id));
    }
    assert_eq!(find_path(&tab, "way-1").waypoints.len(), MAX_WAYPOINTS);
    assert!(!add_waypoint(&mut tab, &id));
    assert!(!add_waypoint(&mut tab, &path_id("way-missing")));
    assert!(!remove_last_waypoint(&mut tab, &path_id("way-missing")));
    assert!(!reset_waypoints(&mut tab, &path_id("way-missing")));
}

#[test]
fn note_actions_cover_crud_attachment_and_group_cleanup() {
    let mut tab = self::tab();
    tab.tool = Tool::Road;
    let id = add_note(&mut tab, f32::NAN, 15.0).expect("note must be added");
    let note = find_note(&tab, id.as_str());
    assert_eq!(note.title, "Заметка Мастера");
    assert_eq!(note.text, "");
    assert_eq!(note.tone, NoteTone::Parchment);
    assert_eq!(note.x, 0.0);
    assert_eq!(note.y, 15.0);
    assert_eq!(note.z_index, DEFAULT_BLOCK_Z);
    assert_eq!(note.group_id, None);
    assert_eq!(note.attachment, None);
    assert_eq!(tab.selection, Selection::Note(id.clone()));
    assert_eq!(tab.tool, Tool::Select);

    assert!(set_note_title(
        &mut tab,
        &note_id("note-1"),
        "Новый заголовок"
    ));
    assert_eq!(find_note(&tab, "note-1").title, "Новый заголовок");
    assert!(!set_note_title(
        &mut tab,
        &note_id("note-1"),
        "Новый заголовок"
    ));
    assert!(set_note_text(&mut tab, &note_id("note-1"), "Новый текст"));
    assert_eq!(find_note(&tab, "note-1").text, "Новый текст");
    assert!(!set_note_text(&mut tab, &note_id("note-1"), "Новый текст"));
    assert!(set_note_tone(&mut tab, &note_id("note-1"), NoteTone::Wine));
    assert_eq!(find_note(&tab, "note-1").tone, NoteTone::Wine);
    assert!(!set_note_tone(&mut tab, &note_id("note-1"), NoteTone::Wine));
    assert!(!set_note_title(&mut tab, &note_id("note-missing"), "X"));
    assert!(!set_note_text(&mut tab, &note_id("note-missing"), "X"));
    assert!(!set_note_tone(
        &mut tab,
        &note_id("note-missing"),
        NoteTone::Ink
    ));

    assert!(move_note(&mut tab, &note_id("note-2"), 10.0, -5.0));
    assert_eq!(
        (find_note(&tab, "note-2").x, find_note(&tab, "note-2").y),
        (410.0, 295.0)
    );
    assert!(!move_note(&mut tab, &note_id("note-2"), 0.0, 0.0));
    assert!(!move_note(&mut tab, &note_id("note-2"), f32::NAN, 0.0));
    assert!(!move_note(&mut tab, &note_id("note-missing"), 1.0, 0.0));

    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let attached = find_note(&tab, "note-1");
    let attachment =
        location_attachment_view(&attached.attachment.clone().expect("note must be attached"));
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_close(attached.x, 30.0);
    assert_close(attached.y, 20.0);
    assert!(!attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    assert!(!attach_note(
        &mut tab,
        &note_id("note-missing"),
        &loc_id("loc-a")
    ));
    assert!(!attach_note(
        &mut tab,
        &note_id("note-1"),
        &loc_id("loc-missing")
    ));

    assert!(move_note(&mut tab, &note_id("note-1"), 30.0, 20.0));
    let moved = find_note(&tab, "note-1");
    assert_close(moved.x, 60.0);
    assert_close(moved.y, 40.0);
    assert_close(
        location_attachment_view(moved.attachment.as_ref().expect("attached")).u,
        0.2,
    );
    assert_close(
        location_attachment_view(moved.attachment.as_ref().expect("attached")).v,
        0.2,
    );

    assert!(move_note(&mut tab, &note_id("note-1"), 10000.0, 0.0));
    let clamped = find_note(&tab, "note-1");
    assert_eq!(
        location_attachment_view(clamped.attachment.as_ref().expect("attached")).u,
        MAX_ATTACH
    );
    assert_close(clamped.x, MAX_ATTACH * 300.0);
    assert_close(clamped.y, 40.0);

    let (x, y) = (clamped.x, clamped.y);
    assert!(detach_note(&mut tab, &note_id("note-1")));
    let detached = find_note(&tab, "note-1");
    assert_eq!(detached.attachment, None);
    assert_eq!((detached.x, detached.y), (x, y));
    assert!(!detach_note(&mut tab, &note_id("note-1")));
    assert!(!detach_note(&mut tab, &note_id("note-missing")));

    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-b")),
            BlockRef::Note(note_id("note-2")),
        ],
    )
    .expect("group must be created");
    assert!(remove_from_group(
        &mut tab,
        &group,
        &BlockRef::Location(loc_id("loc-b"))
    ));
    assert!(group_opt(&tab, group.as_str()).is_some());
    assert!(delete_note(&mut tab, &note_id("note-2")));
    assert!(note_opt(&tab, "note-2").is_none());
    assert!(group_opt(&tab, group.as_str()).is_none());
    assert!(!delete_note(&mut tab, &note_id("note-2")));
}

#[test]
fn attach_note_clamps_out_of_range_uv_and_syncs_xy() {
    let mut tab = self::tab();
    assert!(move_note(&mut tab, &note_id("note-1"), 10000.0, 10000.0));
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let attached = find_note(&tab, "note-1");
    let attachment = location_attachment_view(&attached.attachment.clone().expect("attached"));
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_eq!(attachment.u, MAX_ATTACH);
    assert_eq!(attachment.v, MAX_ATTACH);
    assert_close(attached.x, MAX_ATTACH * 300.0);
    assert_close(attached.y, MAX_ATTACH * 200.0);

    assert!(move_note(&mut tab, &note_id("note-2"), -10000.0, -10000.0));
    assert!(attach_note(&mut tab, &note_id("note-2"), &loc_id("loc-a")));
    let attached = find_note(&tab, "note-2");
    let attachment = location_attachment_view(&attached.attachment.clone().expect("attached"));
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_eq!(attachment.u, MIN_ATTACH);
    assert_eq!(attachment.v, MIN_ATTACH);
    assert_close(attached.x, MIN_ATTACH * 300.0);
    assert_close(attached.y, MIN_ATTACH * 200.0);

    // Clamping is per axis: an in-range u keeps the note's world x.
    let mut tab = self::tab();
    assert!(move_note(&mut tab, &note_id("note-1"), 0.0, -10000.0));
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let attached = find_note(&tab, "note-1");
    let attachment = location_attachment_view(&attached.attachment.clone().expect("attached"));
    assert_close(attachment.u, 0.1);
    assert_eq!(attachment.v, MIN_ATTACH);
    assert_close(attached.x, 30.0);
    assert_close(attached.y, MIN_ATTACH * 200.0);
}

#[test]
fn attach_note_reattaches_to_another_location_and_recomputes_uv() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-2"), &loc_id("loc-a")));
    let note = find_note(&tab, "note-2");
    let attachment = location_attachment_view(&note.attachment.clone().expect("attached"));
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 400.0 / 300.0);
    assert_close(attachment.v, 1.5);
    assert_close(note.x, 400.0);
    assert_close(note.y, 300.0);

    let undo_before = tab.history.undo_len();
    assert!(attach_note(&mut tab, &note_id("note-2"), &loc_id("loc-b")));
    let note = find_note(&tab, "note-2");
    let attachment = location_attachment_view(&note.attachment.clone().expect("attached"));
    assert_eq!(attachment.location_id, loc_id("loc-b"));
    assert_close(attachment.u, -0.5);
    assert_close(attachment.v, 1.5);
    assert_close(note.x, 400.0);
    assert_close(note.y, 300.0);
    assert_eq!(tab.history.undo_len(), undo_before + 1);

    assert!(tab.undo());
    let note = find_note(&tab, "note-2");
    let attachment = location_attachment_view(&note.attachment.clone().expect("attached"));
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 400.0 / 300.0);
    assert_close(attachment.v, 1.5);
    assert_eq!(tab.history.undo_len(), undo_before);

    assert!(tab.redo());
    let note = find_note(&tab, "note-2");
    let attachment = location_attachment_view(&note.attachment.clone().expect("attached"));
    assert_eq!(attachment.location_id, loc_id("loc-b"));
    assert_close(attachment.u, -0.5);
    assert_close(attachment.v, 1.5);
    assert_eq!(tab.history.undo_len(), undo_before + 1);
}

#[test]
fn group_actions_create_rename_recolor_and_remove_members() {
    let mut tab = self::tab();
    let g1 = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ],
    )
    .expect("first group must be created");
    assert_eq!(find_group(&tab, g1.as_str()).name, "Группа 1");
    assert_eq!(find_group(&tab, g1.as_str()).color, GroupColor::Gold);
    assert_eq!(find_location(&tab, "loc-a").group_id, Some(g1.clone()));
    assert_eq!(find_note(&tab, "note-1").group_id, Some(g1.clone()));
    assert_eq!(tab.selection, Selection::Group(g1.clone()));

    assert_eq!(
        group_blocks(
            &mut tab,
            &[
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Location(loc_id("loc-a")),
            ],
        ),
        Err(GroupError::TooFewBlocks)
    );
    assert_eq!(group_blocks(&mut tab, &[]), Err(GroupError::TooFewBlocks));
    assert_eq!(
        group_blocks(
            &mut tab,
            &[
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Location(loc_id("loc-missing")),
            ]
        ),
        Err(GroupError::BlockNotFound(BlockRef::Location(loc_id(
            "loc-missing"
        ))))
    );

    let g2 = group_blocks(
        &mut tab,
        &[
            BlockRef::Note(note_id("note-1")),
            BlockRef::Note(note_id("note-2")),
        ],
    )
    .expect("second group must be created");
    assert_eq!(find_group(&tab, g2.as_str()).name, "Группа 2");
    assert_eq!(find_group(&tab, g2.as_str()).color, GroupColor::Mint);
    assert_eq!(find_note(&tab, "note-1").group_id, Some(g2.clone()));
    assert_eq!(find_location(&tab, "loc-a").group_id, Some(g1.clone()));
    assert_eq!(tab.project.groups.len(), 2);

    let g3 = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Location(loc_id("loc-b")),
        ],
    )
    .expect("third group must be created");
    assert_eq!(find_group(&tab, g3.as_str()).name, "Группа 3");
    assert_eq!(find_group(&tab, g3.as_str()).color, GroupColor::Rose);
    assert!(
        group_opt(&tab, g1.as_str()).is_none(),
        "emptied group must be removed"
    );
    assert_eq!(tab.project.groups.len(), 2);
    assert_eq!(find_location(&tab, "loc-a").group_id, Some(g3.clone()));
    assert_eq!(find_location(&tab, "loc-b").group_id, Some(g3.clone()));

    let long_name = format!("  {}  ", "я".repeat(MAX_GROUP_NAME_CHARS + 5));
    assert!(rename_group(&mut tab, &g3, long_name));
    assert_eq!(
        find_group(&tab, g3.as_str()).name,
        "я".repeat(MAX_GROUP_NAME_CHARS)
    );
    assert!(!rename_group(&mut tab, &g3, "   "));
    assert!(!rename_group(&mut tab, &g3, ""));
    assert!(!rename_group(
        &mut tab,
        &g3,
        "я".repeat(MAX_GROUP_NAME_CHARS)
    ));
    assert!(!rename_group(&mut tab, &group_id("grp-missing"), "Имя"));
    assert!(rename_group(&mut tab, &g3, "  Северный путь  "));
    assert_eq!(find_group(&tab, g3.as_str()).name, "Северный путь");

    assert!(set_group_color(&mut tab, &g3, GroupColor::Sky));
    assert_eq!(find_group(&tab, g3.as_str()).color, GroupColor::Sky);
    assert!(!set_group_color(&mut tab, &g3, GroupColor::Sky));
    assert!(!set_group_color(
        &mut tab,
        &group_id("grp-missing"),
        GroupColor::Gold
    ));

    assert!(!remove_from_group(
        &mut tab,
        &g3,
        &BlockRef::Note(note_id("note-1"))
    ));
    assert!(remove_from_group(
        &mut tab,
        &g3,
        &BlockRef::Location(loc_id("loc-b"))
    ));
    assert_eq!(find_location(&tab, "loc-b").group_id, None);
    assert!(group_opt(&tab, g3.as_str()).is_some());
    assert!(remove_from_group(
        &mut tab,
        &g3,
        &BlockRef::Location(loc_id("loc-a"))
    ));
    assert!(group_opt(&tab, g3.as_str()).is_none());
    assert!(!remove_from_group(
        &mut tab,
        &g3,
        &BlockRef::Location(loc_id("loc-a"))
    ));

    assert!(ungroup(&mut tab, &g2));
    assert!(group_opt(&tab, g2.as_str()).is_none());
    assert_eq!(find_note(&tab, "note-1").group_id, None);
    assert_eq!(find_note(&tab, "note-2").group_id, None);
    assert!(!ungroup(&mut tab, &g2));
}

#[test]
fn move_group_shifts_members_once_and_keeps_attached_note_in_sync() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ],
    )
    .expect("group must be created");
    tab.history.clear();

    assert!(move_group(&mut tab, &group, 50.0, -20.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (50.0, -20.0)
    );
    assert_close(find_note(&tab, "note-1").x, 80.0);
    assert_close(find_note(&tab, "note-1").y, 0.0);
    let note = find_note(&tab, "note-1");
    let attachment = location_attachment_view(&note.attachment.clone().expect("attached"));
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_eq!(find_note(&tab, "note-2").x, 400.0);
    assert_eq!(find_note(&tab, "note-2").y, 300.0);
    assert_eq!(find_location(&tab, "loc-b").x, 500.0);
    assert_eq!(tab.history.undo_len(), 1);

    assert!(tab.undo());
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    assert_close(find_note(&tab, "note-1").x, 30.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);
    let note = find_note(&tab, "note-1");
    let attachment = location_attachment_view(&note.attachment.clone().expect("attached"));
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_eq!(tab.history.undo_len(), 0);
    assert_eq!(tab.history.redo_len(), 1);

    assert!(tab.redo());
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (50.0, -20.0)
    );
    assert_close(find_note(&tab, "note-1").x, 80.0);
    assert_close(find_note(&tab, "note-1").y, 0.0);
    assert_eq!(tab.history.undo_len(), 1);
    assert_eq!(tab.history.redo_len(), 0);

    assert!(!move_group(&mut tab, &group, 0.0, 0.0));
    assert!(!move_group(&mut tab, &group, f32::NAN, 1.0));
    assert!(!move_group(&mut tab, &group_id("grp-missing"), 10.0, 10.0));
    assert_eq!(tab.history.undo_len(), 1);
}

#[test]
fn move_group_attached_note_without_its_location_updates_uv() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Note(note_id("note-1")),
            BlockRef::Note(note_id("note-2")),
        ],
    )
    .expect("group must be created");
    tab.history.clear();

    assert!(move_group(&mut tab, &group, 30.0, 20.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    assert_close(find_note(&tab, "note-1").x, 60.0);
    assert_close(find_note(&tab, "note-1").y, 40.0);
    let note = find_note(&tab, "note-1");
    let attachment = location_attachment_view(&note.attachment.clone().expect("attached"));
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 0.2);
    assert_close(attachment.v, 0.2);
    assert_close(find_note(&tab, "note-2").x, 430.0);
    assert_close(find_note(&tab, "note-2").y, 320.0);
    assert_eq!(tab.history.undo_len(), 1);

    assert!(tab.undo());
    assert_close(find_note(&tab, "note-1").x, 30.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);
    let note = find_note(&tab, "note-1");
    let attachment = location_attachment_view(&note.attachment.clone().expect("attached"));
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_close(find_note(&tab, "note-2").x, 400.0);
    assert_close(find_note(&tab, "note-2").y, 300.0);
    assert_eq!(tab.history.undo_len(), 0);
    assert_eq!(tab.history.redo_len(), 1);

    assert!(tab.redo());
    assert_close(find_note(&tab, "note-1").x, 60.0);
    assert_close(find_note(&tab, "note-1").y, 40.0);
    let note = find_note(&tab, "note-1");
    let attachment = location_attachment_view(&note.attachment.clone().expect("attached"));
    assert_close(attachment.u, 0.2);
    assert_close(attachment.v, 0.2);
    assert_close(find_note(&tab, "note-2").x, 430.0);
    assert_close(find_note(&tab, "note-2").y, 320.0);
    assert_eq!(tab.history.undo_len(), 1);
    assert_eq!(tab.history.redo_len(), 0);
}

fn z_order_tab() -> AtlasTab {
    let mut project = sample_project();
    project.locations[0].z_index = 5;
    project.locations[1].z_index = 0;
    project.notes[0].z_index = 5;
    project.notes[1].z_index = 0;
    project.paths[0].z_index = 5;
    let mut second = project.paths[0].clone();
    second.id = path_id("way-2");
    second.from = pin("pin-b");
    second.to = pin("pin-c");
    second.name = "Второй путь".to_owned();
    second.z_index = 0;
    project.paths.push(second);
    AtlasTab::with_project(TabId::new(1), project)
}

#[test]
fn layer_order_sorts_by_z_then_locations_notes_paths() {
    let tab = z_order_tab();
    assert_eq!(
        layer_order(&tab.project),
        vec![
            LayerRef::Location(loc_id("loc-b")),
            LayerRef::Note(note_id("note-2")),
            LayerRef::Path(path_id("way-2")),
            LayerRef::Location(loc_id("loc-a")),
            LayerRef::Note(note_id("note-1")),
            LayerRef::Path(path_id("way-1")),
        ]
    );
}

#[test]
fn z_order_commands_move_single_note_and_path_objects() {
    let mut tab = z_order_tab();
    tab.history.clear();
    tab.selection = Selection::None;
    assert!(!bring_to_front(&mut tab));
    tab.selection = Selection::Anchor(pin("pin-a"));
    assert!(!send_to_back(&mut tab));
    assert_eq!(tab.history.undo_len(), 0);

    tab.selection = Selection::Note(note_id("note-2"));
    assert!(bring_to_front(&mut tab));
    let order = layer_order(&tab.project);
    assert_eq!(order.last(), Some(&LayerRef::Note(note_id("note-2"))));
    assert_eq!(find_note(&tab, "note-2").z_index, 5);
    let mut z_values: Vec<i32> = tab
        .project
        .locations
        .iter()
        .map(|l| l.z_index)
        .chain(tab.project.notes.iter().map(|n| n.z_index))
        .chain(tab.project.paths.iter().map(|p| p.z_index))
        .collect();
    z_values.sort_unstable();
    assert_eq!(z_values, vec![0, 1, 2, 3, 4, 5]);
    assert_eq!(tab.history.undo_len(), 1);
    assert!(!bring_to_front(&mut tab), "already on top is a no-op");
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(find_note(&tab, "note-2").z_index, 0);
    assert_eq!(find_path(&tab, "way-1").z_index, 5);

    let mut tab = z_order_tab();
    tab.history.clear();
    tab.selection = Selection::Path(path_id("way-1"));
    assert!(send_to_back(&mut tab));
    let order = layer_order(&tab.project);
    assert_eq!(order.first(), Some(&LayerRef::Path(path_id("way-1"))));
    assert_eq!(find_path(&tab, "way-1").z_index, 0);
    let path_pos = order
        .iter()
        .position(|l| l == &LayerRef::Path(path_id("way-1")))
        .unwrap();
    for location in &tab.project.locations {
        let pos = order
            .iter()
            .position(|l| l == &LayerRef::Location(location.id.clone()))
            .unwrap();
        assert!(pos > path_pos, "path must be below every block");
    }
    assert_eq!(tab.history.undo_len(), 1);

    let mut tab = z_order_tab();
    tab.history.clear();
    tab.selection = Selection::Location(loc_id("loc-b"));
    assert!(bring_forward(&mut tab));
    assert_eq!(
        layer_order(&tab.project),
        vec![
            LayerRef::Note(note_id("note-2")),
            LayerRef::Location(loc_id("loc-b")),
            LayerRef::Path(path_id("way-2")),
            LayerRef::Location(loc_id("loc-a")),
            LayerRef::Note(note_id("note-1")),
            LayerRef::Path(path_id("way-1")),
        ]
    );
    assert_eq!(tab.history.undo_len(), 1);

    let mut tab = z_order_tab();
    tab.history.clear();
    tab.selection = Selection::Path(path_id("way-1"));
    assert!(send_backward(&mut tab));
    assert_eq!(
        layer_order(&tab.project),
        vec![
            LayerRef::Location(loc_id("loc-b")),
            LayerRef::Note(note_id("note-2")),
            LayerRef::Path(path_id("way-2")),
            LayerRef::Location(loc_id("loc-a")),
            LayerRef::Path(path_id("way-1")),
            LayerRef::Note(note_id("note-1")),
        ]
    );
    assert_eq!(tab.history.undo_len(), 1);

    let mut tab = z_order_tab();
    tab.history.clear();
    tab.selection = Selection::Location(loc_id("loc-b"));
    assert!(!send_to_back(&mut tab), "already at the bottom is a no-op");
    tab.selection = Selection::Path(path_id("way-1"));
    assert!(!bring_to_front(&mut tab), "already on top is a no-op");
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn z_order_commands_move_group_and_multi_as_single_units() {
    let mut tab = z_order_tab();
    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-2")),
        ],
    )
    .expect("group must be created");
    tab.history.clear();
    tab.selection = Selection::Group(group.clone());
    assert!(bring_to_front(&mut tab));
    assert_eq!(
        layer_order(&tab.project),
        vec![
            LayerRef::Location(loc_id("loc-b")),
            LayerRef::Path(path_id("way-2")),
            LayerRef::Note(note_id("note-1")),
            LayerRef::Path(path_id("way-1")),
            LayerRef::Note(note_id("note-2")),
            LayerRef::Location(loc_id("loc-a")),
        ]
    );
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(
        layer_order(&tab.project),
        vec![
            LayerRef::Location(loc_id("loc-b")),
            LayerRef::Note(note_id("note-2")),
            LayerRef::Path(path_id("way-2")),
            LayerRef::Location(loc_id("loc-a")),
            LayerRef::Note(note_id("note-1")),
            LayerRef::Path(path_id("way-1")),
        ]
    );

    let mut tab = z_order_tab();
    tab.select_blocks(
        [
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Location(loc_id("loc-b")),
        ],
        false,
    );
    tab.history.clear();
    assert!(send_to_back(&mut tab));
    assert_eq!(
        layer_order(&tab.project),
        vec![
            LayerRef::Location(loc_id("loc-b")),
            LayerRef::Location(loc_id("loc-a")),
            LayerRef::Note(note_id("note-2")),
            LayerRef::Path(path_id("way-2")),
            LayerRef::Note(note_id("note-1")),
            LayerRef::Path(path_id("way-1")),
        ]
    );
    assert_eq!(tab.history.undo_len(), 1);
    assert!(bring_to_front(&mut tab));
    assert_eq!(
        layer_order(&tab.project),
        vec![
            LayerRef::Note(note_id("note-2")),
            LayerRef::Path(path_id("way-2")),
            LayerRef::Note(note_id("note-1")),
            LayerRef::Path(path_id("way-1")),
            LayerRef::Location(loc_id("loc-b")),
            LayerRef::Location(loc_id("loc-a")),
        ]
    );
    assert_eq!(tab.history.undo_len(), 2);
}

#[test]
fn note_above_path_and_path_below_block_by_z_order_commands() {
    let mut tab = self::tab();
    assert_eq!(find_note(&tab, "note-1").z_index, 0);
    assert_eq!(find_path(&tab, "way-1").z_index, 5);
    let order = layer_order(&tab.project);
    let note_pos = order
        .iter()
        .position(|l| l == &LayerRef::Note(note_id("note-1")))
        .unwrap();
    let path_pos = order
        .iter()
        .position(|l| l == &LayerRef::Path(path_id("way-1")))
        .unwrap();
    assert!(note_pos < path_pos, "by default paths are above notes");

    tab.selection = Selection::Note(note_id("note-1"));
    assert!(bring_to_front(&mut tab));
    let order = layer_order(&tab.project);
    let note_pos = order
        .iter()
        .position(|l| l == &LayerRef::Note(note_id("note-1")))
        .unwrap();
    let path_pos = order
        .iter()
        .position(|l| l == &LayerRef::Path(path_id("way-1")))
        .unwrap();
    assert!(
        note_pos > path_pos,
        "bring_to_front must put the note above the path"
    );

    tab.selection = Selection::Path(path_id("way-1"));
    assert!(send_to_back(&mut tab));
    let order = layer_order(&tab.project);
    let path_pos = order
        .iter()
        .position(|l| l == &LayerRef::Path(path_id("way-1")))
        .unwrap();
    for location in &tab.project.locations {
        let pos = order
            .iter()
            .position(|l| l == &LayerRef::Location(location.id.clone()))
            .unwrap();
        assert!(
            path_pos < pos,
            "send_to_back must put the path below blocks"
        );
    }
}

#[test]
fn drag_move_is_one_transaction_without_drift_and_moves_attached_notes_once() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    tab.history.clear();
    tab.selection = Selection::Location(loc_id("loc-a"));
    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(tab.history.in_transaction());
    assert!(!begin_drag(&mut tab, DragKind::Move));

    assert!(update_drag(&mut tab, 10.0, 5.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (10.0, 5.0)
    );
    assert_close(find_note(&tab, "note-1").x, 40.0);
    assert_close(find_note(&tab, "note-1").y, 25.0);
    assert_eq!(find_note(&tab, "note-2").x, 400.0);

    assert!(update_drag(&mut tab, 25.0, 15.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (25.0, 15.0)
    );
    assert_close(find_note(&tab, "note-1").x, 55.0);
    assert_close(find_note(&tab, "note-1").y, 35.0);
    let session = tab.drag.as_ref().expect("drag session must be active");
    assert_eq!((session.dx, session.dy), (25.0, 15.0));
    assert!(session.moved);
    assert_eq!(tab.history.undo_len(), 0);

    assert!(end_drag(&mut tab));
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 1);
    assert!(!end_drag(&mut tab));
    assert!(tab.undo());
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    assert_close(find_note(&tab, "note-1").x, 30.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);

    // Selected attached note and its location move together without a double shift.
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    tab.history.clear();
    tab.select_blocks(
        [
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
            BlockRef::Note(note_id("note-2")),
        ],
        false,
    );
    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(update_drag(&mut tab, 50.0, 0.0));
    assert_eq!(find_location(&tab, "loc-a").x, 50.0);
    assert_close(find_note(&tab, "note-1").x, 80.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);
    assert_close(find_note(&tab, "note-2").x, 450.0);
    assert!(end_drag(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);

    // A selected attached note moves alone and updates its relative attachment.
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    tab.history.clear();
    tab.selection = Selection::Note(note_id("note-1"));
    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(update_drag(&mut tab, 30.0, 20.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    let moved = find_note(&tab, "note-1");
    assert_close(moved.x, 60.0);
    assert_close(moved.y, 40.0);
    assert_close(
        location_attachment_view(moved.attachment.as_ref().expect("attached")).u,
        0.2,
    );
    assert_close(
        location_attachment_view(moved.attachment.as_ref().expect("attached")).v,
        0.2,
    );
    assert!(end_drag(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);

    let mut tab = self::tab();
    tab.selection = Selection::None;
    assert!(!begin_drag(&mut tab, DragKind::Move));
    assert!(!begin_drag(
        &mut tab,
        DragKind::Resize(loc_id("loc-missing"))
    ));
    assert!(!begin_drag(
        &mut tab,
        DragKind::Waypoint {
            path_id: path_id("way-1"),
            index: 0,
        }
    ));
    assert!(!update_drag(&mut tab, 10.0, 0.0));
    assert!(!cancel_drag(&mut tab));
}

#[test]
fn drag_group_selection_moves_attached_note_once_and_commits_one_entry() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
            BlockRef::Note(note_id("note-2")),
        ],
    )
    .expect("group must be created");
    assert_eq!(tab.selection, Selection::Group(group));
    tab.history.clear();

    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(tab.history.in_transaction());
    assert!(update_drag(&mut tab, 25.0, 15.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (25.0, 15.0)
    );
    assert_close(find_note(&tab, "note-1").x, 55.0);
    assert_close(find_note(&tab, "note-1").y, 35.0);
    assert_close(find_note(&tab, "note-2").x, 425.0);
    assert_close(find_note(&tab, "note-2").y, 315.0);
    assert_eq!(tab.history.undo_len(), 0);

    assert!(update_drag(&mut tab, 40.0, 10.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (40.0, 10.0)
    );
    assert_close(find_note(&tab, "note-1").x, 70.0);
    assert_close(find_note(&tab, "note-1").y, 30.0);
    assert_close(find_note(&tab, "note-2").x, 440.0);
    assert_close(find_note(&tab, "note-2").y, 310.0);
    let note = find_note(&tab, "note-1");
    let attachment = location_attachment_view(&note.attachment.clone().expect("attached"));
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_eq!(tab.history.undo_len(), 0);

    assert!(end_drag(&mut tab));
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 1);

    assert!(tab.undo());
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    assert_close(find_note(&tab, "note-1").x, 30.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);
    assert_close(find_note(&tab, "note-2").x, 400.0);
    assert_close(find_note(&tab, "note-2").y, 300.0);
    assert_eq!(tab.history.undo_len(), 0);
    assert_eq!(tab.history.redo_len(), 1);

    assert!(tab.redo());
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (40.0, 10.0)
    );
    assert_close(find_note(&tab, "note-1").x, 70.0);
    assert_close(find_note(&tab, "note-1").y, 30.0);
    assert_close(find_note(&tab, "note-2").x, 440.0);
    assert_close(find_note(&tab, "note-2").y, 310.0);
    assert_eq!(tab.history.undo_len(), 1);
    assert_eq!(tab.history.redo_len(), 0);
}

#[test]
fn drag_group_with_attached_note_without_location_updates_uv() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Note(note_id("note-1")),
            BlockRef::Note(note_id("note-2")),
        ],
    )
    .expect("group must be created");
    assert_eq!(tab.selection, Selection::Group(group));
    tab.history.clear();

    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(update_drag(&mut tab, 30.0, 20.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    assert_close(find_note(&tab, "note-1").x, 60.0);
    assert_close(find_note(&tab, "note-1").y, 40.0);
    let note = find_note(&tab, "note-1");
    let attachment = location_attachment_view(&note.attachment.clone().expect("attached"));
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 0.2);
    assert_close(attachment.v, 0.2);
    assert_close(find_note(&tab, "note-2").x, 430.0);
    assert_close(find_note(&tab, "note-2").y, 320.0);
    assert_eq!(tab.history.undo_len(), 0);

    assert!(end_drag(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);

    assert!(tab.undo());
    assert_close(find_note(&tab, "note-1").x, 30.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);
    let note = find_note(&tab, "note-1");
    let attachment = location_attachment_view(&note.attachment.clone().expect("attached"));
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_close(find_note(&tab, "note-2").x, 400.0);
    assert_close(find_note(&tab, "note-2").y, 300.0);
    assert_eq!(tab.history.undo_len(), 0);
    assert_eq!(tab.history.redo_len(), 1);

    assert!(tab.redo());
    assert_close(find_note(&tab, "note-1").x, 60.0);
    assert_close(find_note(&tab, "note-1").y, 40.0);
    let note = find_note(&tab, "note-1");
    let attachment = location_attachment_view(&note.attachment.clone().expect("attached"));
    assert_close(attachment.u, 0.2);
    assert_close(attachment.v, 0.2);
    assert_close(find_note(&tab, "note-2").x, 430.0);
    assert_close(find_note(&tab, "note-2").y, 320.0);
    assert_eq!(tab.history.undo_len(), 1);
    assert_eq!(tab.history.redo_len(), 0);
}

#[test]
fn drag_cancel_restores_snapshot_without_history_entry() {
    let mut tab = self::tab();
    tab.selection = Selection::Location(loc_id("loc-a"));
    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(update_drag(&mut tab, 30.0, 10.0));
    assert_eq!(find_location(&tab, "loc-a").x, 30.0);
    assert!(cancel_drag(&mut tab));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 0);
    assert!(!cancel_drag(&mut tab));
}

#[test]
fn end_drag_without_movement_or_zero_net_delta_records_no_history() {
    let mut tab = self::tab();
    tab.selection = Selection::Location(loc_id("loc-a"));
    tab.history.clear();

    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(tab.history.in_transaction());
    assert!(!end_drag(&mut tab));
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 0);

    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(!update_drag(&mut tab, 0.0, 0.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    assert!(!end_drag(&mut tab));
    assert_eq!(tab.history.undo_len(), 0);

    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(update_drag(&mut tab, 30.0, 10.0));
    assert_eq!(find_location(&tab, "loc-a").x, 30.0);
    assert!(!update_drag(&mut tab, 0.0, 0.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    assert!(!end_drag(&mut tab));
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn drag_resize_clamps_width_and_updates_attached_notes() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    tab.history.clear();
    assert!(begin_drag(&mut tab, DragKind::Resize(loc_id("loc-a"))));
    assert!(update_drag(&mut tab, 100.0, 0.0));
    assert_eq!(find_location(&tab, "loc-a").width, 400.0);
    // The attached note keeps (u, v) = (0.1, 0.1): height = 400 / 1.5, so y = 0.1 * height.
    assert_close(find_note(&tab, "note-1").x, 40.0);
    assert_close(find_note(&tab, "note-1").y, 26.6667);

    assert!(update_drag(&mut tab, 50.0, 0.0));
    assert_eq!(find_location(&tab, "loc-a").width, 350.0);
    assert_close(find_note(&tab, "note-1").x, 35.0);
    assert_close(find_note(&tab, "note-1").y, 23.3333);
    let attachment = location_attachment_view(
        &find_note(&tab, "note-1")
            .attachment
            .clone()
            .expect("note must stay attached"),
    );
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);

    assert!(update_drag(&mut tab, 1000.0, 0.0));
    assert_eq!(find_location(&tab, "loc-a").width, MAX_LOCATION_WIDTH);
    assert!(update_drag(&mut tab, -1000.0, 0.0));
    assert_eq!(find_location(&tab, "loc-a").width, MIN_LOCATION_WIDTH);
    assert!(update_drag(&mut tab, 100.0, 0.0));
    assert!(end_drag(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(find_location(&tab, "loc-a").width, 300.0);
    assert_close(find_note(&tab, "note-1").x, 30.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);
}

#[test]
fn drag_waypoint_uses_total_delta_materializes_defaults_and_clamps() {
    let mut tab = self::tab();
    let a = world(&tab, "pin-a");
    let b = world(&tab, "pin-c");
    let initial = PathWaypoint {
        along: 0.5,
        across: 0.0,
    };
    tab.project.paths[0].shape = PathShape::Flex;
    tab.project.paths[0].waypoints = vec![initial];
    let origin = initial.to_world(a, b);
    tab.history.clear();

    assert!(begin_drag(
        &mut tab,
        DragKind::Waypoint {
            path_id: path_id("way-1"),
            index: 0,
        }
    ));
    assert!(update_drag(&mut tab, 20.0, 10.0));
    let expected = PathWaypoint::from_world(a, b, [origin[0] + 20.0, origin[1] + 10.0]);
    let current = find_path(&tab, "way-1").waypoints[0];
    assert_close(current.along, expected.along);
    assert_close(current.across, expected.across);

    assert!(update_drag(&mut tab, 30.0, 15.0));
    let expected = PathWaypoint::from_world(a, b, [origin[0] + 30.0, origin[1] + 15.0]);
    let current = find_path(&tab, "way-1").waypoints[0];
    assert_close(current.along, expected.along);
    assert_close(current.across, expected.across);

    assert!(update_drag(&mut tab, 100000.0, 100000.0));
    let clamped = find_path(&tab, "way-1").waypoints[0];
    assert!((MIN_WAYPOINT_ALONG..=MAX_WAYPOINT_ALONG).contains(&clamped.along));
    assert!((MIN_WAYPOINT_ACROSS..=MAX_WAYPOINT_ACROSS).contains(&clamped.across));

    assert!(end_drag(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(find_path(&tab, "way-1").waypoints[0], initial);

    let mut tab = self::tab();
    tab.project.paths[0].shape = PathShape::Flex;
    tab.project.paths[0].waypoints.clear();
    tab.history.clear();
    assert!(begin_drag(
        &mut tab,
        DragKind::Waypoint {
            path_id: path_id("way-1"),
            index: 0,
        }
    ));
    assert!(update_drag(&mut tab, 10.0, 0.0));
    let a = world(&tab, "pin-a");
    let b = world(&tab, "pin-c");
    let defaults = default_waypoints(a, b, PathShape::Flex);
    let materialized = &find_path(&tab, "way-1").waypoints;
    assert_eq!(materialized.len(), defaults.len());
    assert_ne!(materialized[0], defaults[0]);
    assert_eq!(materialized[1], defaults[1]);
    assert!(end_drag(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);
    assert!(!begin_drag(
        &mut tab,
        DragKind::Waypoint {
            path_id: path_id("way-1"),
            index: 5,
        }
    ));
}

#[test]
fn inline_edit_commits_cancel_and_switch_targets_as_transactions() {
    let mut tab = self::tab();
    tab.history.clear();
    let target = InlineTarget::LocationTitle(loc_id("loc-a"));
    assert!(begin_inline_edit(&mut tab, target.clone()));
    assert!(tab.history.in_transaction());
    let edit = tab
        .inline_edit
        .as_ref()
        .expect("inline edit must be active");
    assert_eq!(edit.target, target);
    assert_eq!(edit.original, "Старый перевал");
    assert_eq!(edit.text, "Старый перевал");
    assert!(!edit.is_multiline());

    assert!(update_inline_edit(&mut tab, "Новое имя"));
    assert_eq!(find_location(&tab, "loc-a").title, "Новое имя");
    assert_eq!(tab.inline_edit.as_ref().expect("active").text, "Новое имя");
    assert_eq!(tab.history.undo_len(), 0);
    assert!(!update_inline_edit(&mut tab, "Новое имя"));
    assert!(commit_inline_edit(&mut tab));
    assert!(tab.inline_edit.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(find_location(&tab, "loc-a").title, "Старый перевал");

    let undo_before = tab.history.undo_len();
    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::PathName(path_id("way-1"))
    ));
    assert!(update_inline_edit(&mut tab, "Черновик"));
    assert_eq!(find_path(&tab, "way-1").name, "Черновик");
    assert!(cancel_inline_edit(&mut tab));
    assert_eq!(find_path(&tab, "way-1").name, "Соляной тракт");
    assert_eq!(tab.history.undo_len(), undo_before);
    assert!(!cancel_inline_edit(&mut tab));
    assert!(!commit_inline_edit(&mut tab));

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::NoteText(note_id("note-1"))
    ));
    assert!(tab.inline_edit.as_ref().expect("active").is_multiline());
    assert!(update_inline_edit(&mut tab, "Первая строка\nВторая строка"));
    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::NoteTitle(note_id("note-1"))
    ));
    assert_eq!(
        find_note(&tab, "note-1").text,
        "Первая строка\nВторая строка"
    );
    assert_eq!(tab.history.undo_len(), undo_before + 1);
    assert_eq!(
        tab.inline_edit.as_ref().expect("active").target,
        InlineTarget::NoteTitle(note_id("note-1"))
    );
    assert!(update_inline_edit(&mut tab, "Новый заголовок"));
    assert!(commit_inline_edit(&mut tab));
    assert_eq!(find_note(&tab, "note-1").title, "Новый заголовок");
    assert_eq!(tab.history.undo_len(), undo_before + 2);

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::PathDuration(path_id("way-1"))
    ));
    let undo_len = tab.history.undo_len();
    assert!(
        !commit_inline_edit(&mut tab),
        "unchanged edit must not add history"
    );
    assert_eq!(tab.history.undo_len(), undo_len);
    assert!(!begin_inline_edit(
        &mut tab,
        InlineTarget::PathName(path_id("way-missing"))
    ));
    assert!(!update_inline_edit(
        &mut tab,
        "без активного редактирования"
    ));
}

#[test]
fn tabs_create_open_activate_and_deduplicate_paths() {
    let mut tabs = TabSet::new();
    assert!(tabs.is_empty());
    assert_eq!(tabs.len(), 0);
    assert_eq!(tabs.active_index(), None);
    assert!(tabs.active().is_none());
    assert_eq!(tabs.active_id(), None);
    assert!(!tabs.activate(TabId::new(1)));
    assert!(!tabs.activate_index(0));

    let t1 = tabs.new_tab();
    assert_eq!(t1, TabId::new(1));
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs.active_id(), Some(t1));
    assert_eq!(
        tabs.active().expect("active").display_title(),
        NEW_TAB_TITLE
    );
    let t2 = tabs.new_tab();
    assert_eq!(t2, TabId::new(2));
    assert_eq!(tabs.active_id(), Some(t2));
    assert!(tabs.activate(t1));
    assert_eq!(tabs.active_id(), Some(t1));
    assert!(!tabs.activate(TabId::new(99)));
    assert!(tabs.activate_index(1));
    assert_eq!(tabs.active_id(), Some(t2));
    assert!(!tabs.activate_index(2));
    assert_eq!(tabs.index_of(t2), Some(1));
    assert_eq!(tabs.index_of(TabId::new(99)), None);
    assert!(tabs.get(t1).is_some());
    assert!(tabs.get_mut(t1).is_some());

    let path_a = PathBuf::from("atlas-a.gridmap");
    let project_a = sample_project();
    let mut assets_a = AssetStore::default();
    assets_a.insert(AssetId::from("asset-a"), demo_asset("asset-a"));
    let opened = tabs.open_project(
        project_a.clone(),
        assets_a,
        path_a.clone(),
        FileFormat::V1Json,
    );
    assert_eq!(opened, TabId::new(3));
    assert_eq!(tabs.len(), 3);
    assert_eq!(tabs.active_id(), Some(opened));
    let tab = tabs.get(opened).expect("opened tab must exist");
    assert_eq!(tab.project, project_a);
    assert_eq!(tab.saved_snapshot.as_ref(), Some(&project_a));
    assert_eq!(tab.current_path, Some(path_a.clone()));
    assert_eq!(tab.format, FileFormat::V1Json);
    assert!(!tab.dirty());
    assert_eq!(tab.save_state(), SaveState::Saved);
    assert!(tab.assets.contains_key(&AssetId::from("asset-a")));
    assert_eq!(tabs.find_by_path(&path_a), Some(opened));

    // Opening the same path again activates the existing tab and keeps its data.
    assert!(tabs.activate(t1));
    let mut other_project = project_a.clone();
    other_project.title = "Другой проект".to_owned();
    let again = tabs.open_project(
        other_project,
        AssetStore::default(),
        path_a.clone(),
        FileFormat::V2Cbor,
    );
    assert_eq!(again, opened);
    assert_eq!(tabs.len(), 3);
    assert_eq!(tabs.active_id(), Some(opened));
    assert_eq!(tabs.get(opened).expect("existing tab").project, project_a);
    assert_eq!(
        tabs.get(opened).expect("existing tab").format,
        FileFormat::V1Json,
        "reopening an already open path must not change its format"
    );

    let path_b = PathBuf::from("atlas-b.gridmap");
    let opened_b = tabs.open_project(
        sample_project(),
        AssetStore::default(),
        path_b.clone(),
        FileFormat::V2Cbor,
    );
    assert_eq!(opened_b, TabId::new(4));
    assert_eq!(tabs.len(), 4);
    assert_eq!(tabs.active_id(), Some(opened_b));
    assert_eq!(tabs.find_by_path(&path_b), Some(opened_b));
    assert_eq!(
        tabs.get(opened_b).expect("opened v2 tab").format,
        FileFormat::V2Cbor
    );
}

#[test]
fn tabs_path_identity_uses_canonical_and_case_rules_for_find_by_path_and_find_open_tab() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("atlas.gridmap");
    std::fs::write(&file, b"placeholder").expect("file must be written");
    let dot = dir.path().join(".").join("atlas.gridmap");
    let mut tabs = TabSet::new();
    let opened = tabs.open_project(
        sample_project(),
        AssetStore::default(),
        file.clone(),
        FileFormat::V1Json,
    );

    // Единое правило идентичности: точный путь и `.\`-вариант находят одну вкладку.
    assert_eq!(tabs.find_by_path(&file), Some(opened));
    assert_eq!(tabs.find_by_path(&dot), Some(opened));
    assert_eq!(find_open_tab(&tabs, &file), Some(opened));
    assert_eq!(find_open_tab(&tabs, &dot), Some(opened));

    // Повторное открытие через `.\` активирует существующую вкладку, не создаёт
    // вторую и не меняет её формат, путь или данные проекта.
    let blank = tabs.new_tab();
    assert_eq!(tabs.active_id(), Some(blank));
    let mut replacement = sample_project();
    replacement.title = "Другой проект".to_owned();
    let again = tabs.open_project(
        replacement,
        AssetStore::default(),
        dot.clone(),
        FileFormat::V2Cbor,
    );
    assert_eq!(again, opened);
    assert_eq!(tabs.len(), 2, "`dir\\.\\atlas.gridmap` must not add a tab");
    assert_eq!(tabs.active_id(), Some(opened));
    {
        let tab = tabs.get(opened).expect("existing tab");
        assert_eq!(tab.format, FileFormat::V1Json, "format must stay V1Json");
        assert_eq!(
            tab.current_path.as_deref(),
            Some(file.as_path()),
            "the stored path must not be replaced by the detour spelling"
        );
        assert_eq!(tab.project.title, "Земли Семи Ветров");
        assert!(!tab.dirty());
    }
    assert_eq!(tabs.find_by_path(&dot), Some(opened));
    assert_eq!(find_open_tab(&tabs, &dot), Some(opened));

    #[cfg(windows)]
    {
        let upper = dir.path().join("ATLAS.GRIDMAP");
        let mixed = dir.path().join("atlas.GRIDMAP");
        assert_eq!(
            tabs.find_by_path(&upper),
            Some(opened),
            "Windows lookup must be case-insensitive"
        );
        assert_eq!(find_open_tab(&tabs, &mixed), Some(opened));
        assert!(tabs.activate(blank));
        let reopened = tabs.open_project(
            sample_project(),
            AssetStore::default(),
            upper,
            FileFormat::V2Cbor,
        );
        assert_eq!(reopened, opened);
        assert_eq!(tabs.len(), 2, "case variant must not add a tab on Windows");
        assert_eq!(tabs.active_id(), Some(opened));
        let tab = tabs.get(opened).expect("existing tab");
        assert_eq!(tab.format, FileFormat::V1Json);
        assert_eq!(tab.current_path.as_deref(), Some(file.as_path()));
    }

    // Другой файл в той же папке не считается тем же путём и открывается новой вкладкой.
    let other = dir.path().join("other.gridmap");
    assert_eq!(tabs.find_by_path(&other), None);
    assert_eq!(find_open_tab(&tabs, &other), None);
    let other_tab = tabs.open_project(
        sample_project(),
        AssetStore::default(),
        other.clone(),
        FileFormat::V2Cbor,
    );
    assert_ne!(other_tab, opened);
    assert_eq!(tabs.len(), 3);
    assert_eq!(
        tabs.get(other_tab).expect("other tab").format,
        FileFormat::V2Cbor
    );
    assert_eq!(find_open_tab(&tabs, &other), Some(other_tab));
    assert_eq!(tabs.find_by_path(&file), Some(opened));
}

#[test]
fn tabs_close_dirty_tabs_with_confirmation_and_list_dirty_titles() {
    let mut tabs = TabSet::new();
    let t1 = tabs.new_tab();
    let t2 = tabs.new_tab();
    let t3 = tabs.new_tab();
    tabs.get_mut(t1).expect("tab 1").project.title = "Чистый".to_owned();
    tabs.get_mut(t2).expect("tab 2").project.title = "Второй".to_owned();
    tabs.get_mut(t3).expect("tab 3").project.title = "Третий".to_owned();
    tabs.get_mut(t1).expect("tab 1").mark_saved();
    tabs.get_mut(t2).expect("tab 2").mark_saved();
    tabs.get_mut(t3).expect("tab 3").mark_saved();
    add_note(tabs.get_mut(t2).expect("tab 2"), 1.0, 2.0).expect("note must be added");
    add_note(tabs.get_mut(t3).expect("tab 3"), 3.0, 4.0).expect("note must be added");
    tabs.activate(t3);

    assert_eq!(tabs.dirty_tab_ids(), vec![t3, t2]);
    assert_eq!(
        tabs.dirty_titles(),
        vec!["Третий".to_owned(), "Второй".to_owned()]
    );
    assert_eq!(tabs.dirty_tabs().len(), 2);
    assert_eq!(tabs.dirty_tabs()[0].tab_id, t3);

    let dialog = tabs
        .request_close_window()
        .expect("dirty tabs need confirmation");
    assert_eq!(
        dialog.action,
        ConfirmAction::CloseWindow {
            dirty_titles: vec!["Третий".to_owned(), "Второй".to_owned()],
        }
    );
    assert!(dialog.title.contains("Закрыть окно"));
    assert!(dialog.message.contains("Третий"));
    assert!(dialog.message.contains("Второй"));
    assert_eq!(dialog.confirm_label, "Закрыть без сохранения");
    assert_eq!(dialog.cancel_label, "Отмена");
    assert_eq!(dialog.save_label.as_deref(), Some("Сохранить активную…"));
    let third_pos = dialog.message.find("Третий").unwrap();
    let second_pos = dialog.message.find("Второй").unwrap();
    assert!(
        third_pos < second_pos,
        "active dirty tab must be listed first"
    );

    let dialog = match tabs.close_tab(t2) {
        CloseTabOutcome::NeedsConfirmation(dialog) => dialog,
        other => panic!("dirty tab must need confirmation, got {other:?}"),
    };
    assert_eq!(dialog.action, ConfirmAction::CloseTab(t2));
    assert_eq!(dialog.title, "Закрыть вкладку «Второй»?");
    assert!(dialog.message.contains("несохранённые изменения"));
    assert_eq!(dialog.confirm_label, "Закрыть без сохранения");
    assert_eq!(dialog.cancel_label, "Отмена");
    assert_eq!(dialog.save_label.as_deref(), Some("Сохранить…"));
    assert_eq!(tabs.len(), 3);
    assert!(tabs.get(t2).is_some());

    assert_eq!(tabs.close_tab(TabId::new(99)), CloseTabOutcome::NotFound);
    assert_eq!(tabs.close_tab(t1), CloseTabOutcome::Closed);
    assert!(tabs.get(t1).is_none());
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs.dirty_tab_ids(), vec![t3, t2]);
    assert!(tabs.active_id() == Some(t3));

    assert!(tabs.force_close_tab(t2));
    assert!(tabs.get(t2).is_none());
    assert!(!tabs.force_close_tab(t2));
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs.dirty_tab_ids(), vec![t3]);
    assert!(tabs.request_close_window().is_some());

    assert!(tabs.force_close_tab(t3));
    assert!(tabs.is_empty());
    assert_eq!(tabs.active_id(), None);
    assert_eq!(tabs.dirty_tab_ids(), Vec::new());
    assert!(tabs.request_close_window().is_none());
}

#[test]
fn tabs_closing_active_tab_activates_neighbor_and_keeps_other_tabs() {
    let mut tabs = TabSet::new();
    let t1 = tabs.new_tab();
    let t2 = tabs.new_tab();
    let t3 = tabs.new_tab();
    assert_eq!(tabs.active_id(), Some(t3));

    assert!(tabs.activate(t2));
    assert_eq!(tabs.close_tab(t2), CloseTabOutcome::Closed);
    assert_eq!(tabs.len(), 2);
    assert!(tabs.get(t1).is_some());
    assert!(tabs.get(t3).is_some());
    assert_eq!(tabs.active_id(), Some(t3));

    assert!(tabs.activate(t3));
    assert_eq!(tabs.close_tab(t3), CloseTabOutcome::Closed);
    assert_eq!(tabs.len(), 1);
    assert!(tabs.get(t1).is_some());
    assert_eq!(tabs.active_id(), Some(t1));

    assert_eq!(tabs.close_tab(t1), CloseTabOutcome::Closed);
    assert!(tabs.is_empty());
    assert_eq!(tabs.active_id(), None);
    assert_eq!(tabs.active_index(), None);
}

#[test]
fn tabs_clean_draft_and_saved_tabs_close_without_confirmation() {
    let mut tabs = TabSet::new();
    let draft = tabs.new_tab();
    assert!(!tabs.get(draft).expect("draft").dirty());
    assert_eq!(tabs.dirty_tabs().len(), 0);
    assert!(tabs.request_close_window().is_none());
    assert_eq!(tabs.close_tab(draft), CloseTabOutcome::Closed);

    let saved = tabs.open_project(
        sample_project(),
        AssetStore::default(),
        PathBuf::from("a.gridmap"),
        FileFormat::V1Json,
    );
    assert!(!tabs.get(saved).expect("saved").dirty());
    assert!(set_location_title(
        tabs.get_mut(saved).expect("saved"),
        &loc_id("loc-a"),
        "Изменено"
    ));
    assert!(tabs.get(saved).expect("saved").dirty());
    assert_eq!(tabs.dirty_tab_ids(), vec![saved]);
    assert!(tabs.get_mut(saved).expect("saved").undo());
    assert!(!tabs.get(saved).expect("saved").dirty());
    assert_eq!(tabs.close_tab(saved), CloseTabOutcome::Closed);
    assert!(tabs.is_empty());
}

#[test]
fn add_location_and_add_note_refuse_at_count_limits() {
    let locations_project = max_locations_project();
    assert_project_valid(&locations_project);
    let mut tab = AtlasTab::with_project(TabId::new(1), locations_project);
    tab.selection = Selection::Location(LocationId::from("loc-max-0"));
    let before = tab.project.clone();
    let selection_before = tab.selection.clone();
    let added = add_location(
        &mut tab,
        "Лишняя локация",
        AssetId::from("asset-test"),
        0.0,
        0.0,
        300.0,
        1.0,
    );
    assert_eq!(added, None);
    assert_eq!(tab.project, before);
    assert_eq!(tab.selection, selection_before);
    assert_eq!(tab.history.undo_len(), 0);
    assert!(!tab.history.in_transaction());

    let notes_project = max_notes_project();
    assert_project_valid(&notes_project);
    let mut tab = AtlasTab::with_project(TabId::new(2), notes_project);
    tab.tool = Tool::Road;
    let before = tab.project.clone();
    assert_eq!(add_note(&mut tab, 10.0, 20.0), None);
    assert_eq!(tab.project, before);
    assert_eq!(tab.selection, Selection::None);
    assert_eq!(tab.tool, Tool::Road);
    assert_eq!(tab.history.undo_len(), 0);
    assert!(!tab.history.in_transaction());
}

#[test]
fn add_anchor_add_path_and_group_blocks_respect_count_limits() {
    let project = max_anchors_and_paths_project();
    assert_project_valid(&project);
    let mut tab = AtlasTab::with_project(TabId::new(1), project);
    tab.selection = Selection::Location(LocationId::from("loc-max"));
    let before = tab.project.clone();
    let selection_before = tab.selection.clone();
    assert_eq!(
        add_anchor(&mut tab, &LocationId::from("loc-max"), 0.5, 0.5),
        None
    );
    assert_eq!(tab.project, before);
    assert_eq!(tab.selection, selection_before);
    assert_eq!(tab.history.undo_len(), 0);

    tab.tool = Tool::Road;
    let missing = AnchorId::from("pin-missing");
    let pin0 = AnchorId::from("pin-max-0");
    let pin1 = AnchorId::from("pin-max-1");
    let pin62 = AnchorId::from("pin-max-62");
    let pin63 = AnchorId::from("pin-max-63");
    assert_eq!(
        add_path(&mut tab, &missing, &pin0),
        Err(PathError::AnchorNotFound(missing.clone()))
    );
    assert_eq!(add_path(&mut tab, &pin0, &pin0), Err(PathError::SameAnchor));
    assert_eq!(
        add_path(&mut tab, &pin0, &pin1),
        Err(PathError::TooManyPaths),
        "parallel paths are allowed, so the count limit is the only error here"
    );
    assert_eq!(
        add_path(&mut tab, &pin62, &pin63),
        Err(PathError::TooManyPaths)
    );
    assert_eq!(tab.project, before);
    assert_eq!(tab.selection, selection_before);
    assert_eq!(tab.tool, Tool::Road);
    assert_eq!(tab.history.undo_len(), 0);
    assert!(!tab.history.in_transaction());

    let groups_project = max_groups_project();
    assert_project_valid(&groups_project);
    let mut tab = AtlasTab::with_project(TabId::new(2), groups_project);
    tab.selection = Selection::Note(note_id("note-2"));
    let before = tab.project.clone();
    let selection_before = tab.selection.clone();
    let blocks = [
        BlockRef::Location(loc_id("loc-a")),
        BlockRef::Note(note_id("note-1")),
    ];
    assert_eq!(
        group_blocks(&mut tab, &blocks),
        Err(GroupError::TooManyGroups)
    );
    let missing_block = BlockRef::Location(loc_id("loc-missing"));
    let missing_blocks = [missing_block.clone(), BlockRef::Note(note_id("note-1"))];
    assert_eq!(
        group_blocks(&mut tab, &missing_blocks),
        Err(GroupError::BlockNotFound(missing_block))
    );
    let single = [BlockRef::Location(loc_id("loc-a"))];
    assert_eq!(
        group_blocks(&mut tab, &single),
        Err(GroupError::TooFewBlocks)
    );
    assert_eq!(tab.project, before);
    assert_eq!(tab.selection, selection_before);
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn text_setters_clip_to_char_limits_and_keep_project_valid() {
    let mut tab = self::tab();
    tab.history.clear();
    let title = "я".repeat(MAX_TITLE_CHARS);
    let long_title = "я".repeat(MAX_TITLE_CHARS + 25);
    let text = "ж".repeat(MAX_TEXT_CHARS);
    let long_text = "ж".repeat(MAX_TEXT_CHARS + 37);

    assert!(set_location_title(
        &mut tab,
        &loc_id("loc-a"),
        long_title.clone()
    ));
    assert_eq!(find_location(&tab, "loc-a").title, title);
    assert!(!set_location_title(
        &mut tab,
        &loc_id("loc-a"),
        long_title.clone()
    ));

    assert!(set_location_description(
        &mut tab,
        &loc_id("loc-a"),
        long_text.clone()
    ));
    assert_eq!(find_location(&tab, "loc-a").description, text);
    assert!(!set_location_description(
        &mut tab,
        &loc_id("loc-a"),
        long_text.clone()
    ));

    assert!(set_path_name(
        &mut tab,
        &path_id("way-1"),
        long_title.clone()
    ));
    assert_eq!(find_path(&tab, "way-1").name, title);
    assert!(!set_path_name(
        &mut tab,
        &path_id("way-1"),
        long_title.clone()
    ));

    assert!(
        !set_path_duration(&mut tab, &path_id("way-1"), long_title.clone()),
        "неразбираемая подпись времени не принимается"
    );
    assert_ne!(find_path(&tab, "way-1").duration, title);
    assert!(set_path_duration(&mut tab, &path_id("way-1"), "1 час"));
    assert_eq!(find_path(&tab, "way-1").duration, "1 час");
    assert_eq!(find_path(&tab, "way-1").travel_hours, 1.0);
    assert!(!set_path_duration(&mut tab, &path_id("way-1"), "1 час"));

    assert!(set_path_description(
        &mut tab,
        &path_id("way-1"),
        long_text.clone()
    ));
    assert_eq!(find_path(&tab, "way-1").description, text);
    assert!(!set_path_description(
        &mut tab,
        &path_id("way-1"),
        long_text.clone()
    ));

    assert!(set_anchor_name(
        &mut tab,
        &pin("pin-b"),
        long_title.as_str()
    ));
    let anchor = find_location(&tab, "loc-a")
        .anchors
        .iter()
        .find(|anchor| anchor.id == pin("pin-b"))
        .expect("anchor must exist");
    assert_eq!(anchor.name, title);
    assert!(!set_anchor_name(
        &mut tab,
        &pin("pin-b"),
        long_title.as_str()
    ));

    assert!(set_note_title(
        &mut tab,
        &note_id("note-1"),
        long_title.clone()
    ));
    assert_eq!(find_note(&tab, "note-1").title, title);
    assert!(!set_note_title(
        &mut tab,
        &note_id("note-1"),
        long_title.clone()
    ));

    assert!(set_note_text(
        &mut tab,
        &note_id("note-1"),
        long_text.clone()
    ));
    assert_eq!(find_note(&tab, "note-1").text, text);
    assert!(!set_note_text(
        &mut tab,
        &note_id("note-1"),
        long_text.clone()
    ));
    assert_eq!(tab.history.undo_len(), 8);

    let added = add_location(
        &mut tab,
        long_title,
        AssetId::from("asset-test"),
        10.0,
        20.0,
        300.0,
        1.5,
    );
    let added = added.expect("location must be added");
    assert_eq!(find_location(&tab, added.as_str()).title, title);
    assert_eq!(tab.history.undo_len(), 9);
    assert_project_valid(&tab.project);
}

#[test]
fn inline_edit_clips_text_to_field_limit_and_updates_model() {
    let mut tab = self::tab();
    tab.history.clear();
    let title = "я".repeat(MAX_TITLE_CHARS);
    let long_title = "я".repeat(MAX_TITLE_CHARS + 25);
    let text = "ж".repeat(MAX_TEXT_CHARS);
    let long_text = "ж".repeat(MAX_TEXT_CHARS + 37);

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::LocationTitle(loc_id("loc-a"))
    ));
    assert!(update_inline_edit(&mut tab, long_title.clone()));
    assert_eq!(find_location(&tab, "loc-a").title, title);
    assert_eq!(tab.inline_edit.as_ref().expect("active").text, title);
    assert!(!update_inline_edit(&mut tab, long_title.clone()));
    assert!(commit_inline_edit(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::PathName(path_id("way-1"))
    ));
    assert!(update_inline_edit(&mut tab, long_title.clone()));
    assert_eq!(find_path(&tab, "way-1").name, title);
    assert_eq!(tab.inline_edit.as_ref().expect("active").text, title);
    assert!(commit_inline_edit(&mut tab));
    assert_eq!(tab.history.undo_len(), 2);

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::PathDuration(path_id("way-1"))
    ));
    assert!(update_inline_edit(&mut tab, "1 час"));
    assert_eq!(find_path(&tab, "way-1").duration, "1 час");
    assert_eq!(find_path(&tab, "way-1").travel_hours, 1.0);
    assert!(commit_inline_edit(&mut tab));
    assert_eq!(tab.history.undo_len(), 3);
    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::PathDuration(path_id("way-1"))
    ));
    assert!(update_inline_edit(&mut tab, long_title.clone()));
    assert_eq!(find_path(&tab, "way-1").duration, title);
    assert_eq!(tab.inline_edit.as_ref().expect("active").text, title);
    assert!(
        !commit_inline_edit(&mut tab),
        "неразбираемая подпись не коммитится"
    );
    assert_eq!(find_path(&tab, "way-1").duration, "1 час");
    assert_eq!(find_path(&tab, "way-1").travel_hours, 1.0);
    assert_eq!(tab.history.undo_len(), 3);

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::NoteTitle(note_id("note-1"))
    ));
    assert!(update_inline_edit(&mut tab, long_title.clone()));
    assert_eq!(find_note(&tab, "note-1").title, title);
    assert_eq!(tab.inline_edit.as_ref().expect("active").text, title);
    assert!(commit_inline_edit(&mut tab));
    assert_eq!(tab.history.undo_len(), 4);

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::NoteText(note_id("note-1"))
    ));
    assert!(update_inline_edit(&mut tab, long_text.clone()));
    assert_eq!(find_note(&tab, "note-1").text, text);
    assert_eq!(tab.inline_edit.as_ref().expect("active").text, text);
    assert!(!update_inline_edit(&mut tab, long_text.clone()));
    assert!(commit_inline_edit(&mut tab));
    assert_eq!(tab.history.undo_len(), 5);

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::LocationTitle(loc_id("loc-a"))
    ));
    assert!(!update_inline_edit(&mut tab, long_title));
    assert!(!commit_inline_edit(&mut tab));
    assert_eq!(tab.history.undo_len(), 5);

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::NoteText(note_id("note-1"))
    ));
    assert!(!update_inline_edit(&mut tab, long_text));
    assert!(!commit_inline_edit(&mut tab));
    assert_eq!(tab.history.undo_len(), 5);
    assert_project_valid(&tab.project);
}

#[test]
fn drag_and_inline_are_mutually_exclusive_and_reject_foreign_transaction() {
    let mut tab = self::tab();
    tab.selection = Selection::Location(loc_id("loc-a"));
    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::LocationTitle(loc_id("loc-a"))
    ));
    assert!(update_inline_edit(&mut tab, "Черновик"));
    let project_before = tab.project.clone();
    let snapshot = tab.history.transaction_snapshot().cloned();
    assert!(!begin_drag(&mut tab, DragKind::Move));
    assert!(!begin_drag(&mut tab, DragKind::Resize(loc_id("loc-a"))));
    assert!(tab.drag.is_none());
    assert_eq!(tab.project, project_before);
    assert_eq!(tab.history.transaction_snapshot().cloned(), snapshot);
    let inline = tab.inline_edit.as_ref().expect("inline must stay active");
    assert_eq!(inline.target, InlineTarget::LocationTitle(loc_id("loc-a")));
    assert_eq!(inline.text, "Черновик");
    assert!(!update_drag(&mut tab, 10.0, 0.0));
    assert!(commit_inline_edit(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(find_location(&tab, "loc-a").title, "Старый перевал");

    let mut tab = self::tab();
    tab.selection = Selection::Location(loc_id("loc-a"));
    assert!(begin_drag(&mut tab, DragKind::Move));
    let drag_before = tab.drag.clone();
    let project_before = tab.project.clone();
    let snapshot = tab.history.transaction_snapshot().cloned();
    assert!(!begin_inline_edit(
        &mut tab,
        InlineTarget::LocationTitle(loc_id("loc-a"))
    ));
    assert!(tab.inline_edit.is_none());
    assert_eq!(tab.drag, drag_before);
    assert_eq!(tab.project, project_before);
    assert_eq!(tab.history.transaction_snapshot().cloned(), snapshot);
    assert!(update_drag(&mut tab, 15.0, 5.0));
    assert_eq!(find_location(&tab, "loc-a").x, 15.0);
    assert!(end_drag(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);

    let mut tab = self::tab();
    tab.selection = Selection::Location(loc_id("loc-a"));
    tab.history.begin_transaction(&tab.project);
    let project_before = tab.project.clone();
    let snapshot = tab.history.transaction_snapshot().cloned();
    assert!(!begin_drag(&mut tab, DragKind::Move));
    assert!(!begin_inline_edit(
        &mut tab,
        InlineTarget::LocationTitle(loc_id("loc-a"))
    ));
    assert!(tab.drag.is_none());
    assert!(tab.inline_edit.is_none());
    assert!(tab.history.in_transaction());
    assert_eq!(tab.project, project_before);
    assert_eq!(tab.history.transaction_snapshot().cloned(), snapshot);
    assert_eq!(tab.history.undo_len(), 0);
    assert!(!tab.history.cancel_transaction(&mut tab.project));
    assert!(!tab.history.in_transaction());
    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(!cancel_drag(&mut tab));
    assert!(tab.drag.is_none());
}

#[test]
fn begin_drag_waypoint_requires_over_and_non_curved_shape() {
    let mut tab = self::tab();
    let initial = PathWaypoint {
        along: 0.5,
        across: 0.0,
    };
    tab.project.paths[0].shape = PathShape::Flex;
    tab.project.paths[0].routing = PathRouting::Around;
    tab.project.paths[0].waypoints = vec![initial];
    tab.history.clear();
    let before = tab.project.clone();
    assert!(!begin_drag(
        &mut tab,
        DragKind::Waypoint {
            path_id: path_id("way-1"),
            index: 0,
        }
    ));
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.project, before);

    tab.project.paths[0].shape = PathShape::Curved;
    tab.project.paths[0].routing = PathRouting::Over;
    let before = tab.project.clone();
    assert!(!begin_drag(
        &mut tab,
        DragKind::Waypoint {
            path_id: path_id("way-1"),
            index: 0,
        }
    ));
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.project, before);

    tab.project.paths[0].shape = PathShape::Flex;
    tab.project.paths[0].routing = PathRouting::Over;
    assert!(begin_drag(
        &mut tab,
        DragKind::Waypoint {
            path_id: path_id("way-1"),
            index: 0,
        }
    ));
    assert!(tab.drag.is_some());
    assert!(tab.history.in_transaction());
    assert!(!end_drag(&mut tab));
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());

    tab.project.paths[0].routing = PathRouting::Around;
    tab.history.clear();
    tab.history.begin_transaction(&tab.project);
    tab.drag = Some(DragSession {
        kind: DragKind::Waypoint {
            path_id: path_id("way-1"),
            index: 0,
        },
        dx: 0.0,
        dy: 0.0,
        moved: false,
        start_height: 0.0,
        start_u: 0.0,
        start_v: 0.0,
        start_size: 0.0,
    });
    let before = tab.project.clone();
    assert!(!update_drag(&mut tab, 10.0, 5.0));
    assert_eq!(tab.project, before);
    assert!(!cancel_drag(&mut tab));
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
}

#[test]
fn confirm_dialogs_expose_save_labels_for_dirty_tabs() {
    let mut tabs = TabSet::new();
    let t1 = tabs.new_tab();
    let t2 = tabs.new_tab();
    tabs.get_mut(t1).expect("tab 1").project.title = "Чистый".to_owned();
    tabs.get_mut(t1).expect("tab 1").mark_saved();
    tabs.get_mut(t2).expect("tab 2").project.title = "Грязный".to_owned();
    tabs.get_mut(t2).expect("tab 2").mark_saved();
    add_note(tabs.get_mut(t2).expect("tab 2"), 1.0, 2.0).expect("note must be added");

    let dialog = match tabs.close_tab(t2) {
        CloseTabOutcome::NeedsConfirmation(dialog) => dialog,
        other => panic!("dirty tab must need confirmation, got {other:?}"),
    };
    assert_eq!(dialog.action, ConfirmAction::CloseTab(t2));
    assert_eq!(dialog.save_label.as_deref(), Some("Сохранить…"));
    assert_eq!(dialog.confirm_label, "Закрыть без сохранения");
    assert_eq!(dialog.cancel_label, "Отмена");

    let dialog = tabs
        .request_close_window()
        .expect("dirty tab needs confirmation");
    assert_eq!(
        dialog.action,
        ConfirmAction::CloseWindow {
            dirty_titles: vec!["Грязный".to_owned()],
        }
    );
    assert_eq!(dialog.save_label.as_deref(), Some("Сохранить активную…"));
    assert_eq!(dialog.confirm_label, "Закрыть без сохранения");
    assert_eq!(dialog.cancel_label, "Отмена");
}

#[test]
fn anchor_lookup_works_across_locations_for_paths_names_and_deletion() {
    let mut tab = self::tab();
    let pin_c = pin("pin-c");
    assert!(set_anchor_name(&mut tab, &pin_c, "Новые ворота"));
    assert_eq!(find_location(&tab, "loc-b").anchors[0].name, "Новые ворота");
    let new_path = add_path(&mut tab, &pin("pin-b"), &pin_c).expect("path must be added");
    assert_eq!(find_path(&tab, new_path.as_str()).to, pin_c);
    assert_eq!(
        add_path(&mut tab, &pin("pin-b"), &pin("pin-missing")),
        Err(PathError::AnchorNotFound(pin("pin-missing")))
    );
    tab.selection = Selection::Anchor(pin_c.clone());
    assert!(delete_anchor(&mut tab, &pin_c));
    assert!(find_location(&tab, "loc-b").anchors.is_empty());
    assert_eq!(tab.selection, Selection::Location(loc_id("loc-b")));
    assert!(path_opt(&tab, new_path.as_str()).is_none());
    assert!(path_opt(&tab, "way-1").is_none());
}

// ----------------------------------------------------------------------
// Task 10: сквозные сценарии ввода полотна через handle_canvas_input/actions
// ----------------------------------------------------------------------

use crate::canvas::context_menu::{ContextCommand, apply_context_command};
use crate::canvas::inline_edit::apply_inline_key;
use crate::canvas::input::{
    CanvasInput, CanvasKey, CanvasState, confirm_pending_delete, handle_canvas_input,
};
use egui::{Pos2, Rect, pos2, vec2};

fn canvas_viewport() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0))
}

fn canvas_hover(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    pointer: Pos2,
) -> crate::canvas::input::InputOutcome {
    handle_canvas_input(tab, state, canvas_viewport(), &CanvasInput::hover(pointer))
}

fn canvas_click(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    pointer: Pos2,
    modifiers: SelectModifiers,
) -> crate::canvas::input::InputOutcome {
    handle_canvas_input(
        tab,
        state,
        canvas_viewport(),
        &CanvasInput::click(pointer, modifiers),
    )
}

fn canvas_press(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    pointer: Pos2,
    modifiers: SelectModifiers,
) -> crate::canvas::input::InputOutcome {
    handle_canvas_input(
        tab,
        state,
        canvas_viewport(),
        &CanvasInput::press(pointer, modifiers),
    )
}

fn canvas_drag(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    pointer: Pos2,
    modifiers: SelectModifiers,
) -> crate::canvas::input::InputOutcome {
    handle_canvas_input(
        tab,
        state,
        canvas_viewport(),
        &CanvasInput::drag(pointer, modifiers),
    )
}

fn canvas_release(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    pointer: Pos2,
    modifiers: SelectModifiers,
) -> crate::canvas::input::InputOutcome {
    handle_canvas_input(
        tab,
        state,
        canvas_viewport(),
        &CanvasInput::release(pointer, modifiers),
    )
}

fn canvas_key(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    key: egui::Key,
) -> crate::canvas::input::InputOutcome {
    handle_canvas_input(tab, state, canvas_viewport(), &CanvasInput::key(key))
}

fn canvas_key_with(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    key: CanvasKey,
) -> crate::canvas::input::InputOutcome {
    handle_canvas_input(tab, state, canvas_viewport(), &CanvasInput::key_with(key))
}

#[test]
fn canvas_input_point_and_path_creation_drive_app_history() {
    let mut tab = tab();
    let mut state = CanvasState::new();

    // Point tool: a click on the image adds an anchor through app actions.
    let outcome = canvas_key(&mut tab, &mut state, egui::Key::P);
    assert!(outcome.repaint);
    assert_eq!(tab.tool, Tool::Point);
    let outcome = canvas_click(
        &mut tab,
        &mut state,
        pos2(150.0, 180.0),
        SelectModifiers::NONE,
    );
    assert!(outcome.repaint);
    assert!(outcome.toast.is_some());
    let location = find_location(&tab, "loc-a");
    assert_eq!(location.anchors.len(), 3);
    let added = location.anchors.last().expect("new anchor").clone();
    assert_eq!(added.name, "Точка 3");
    assert_close(added.u, 0.5);
    assert_close(added.v, 0.9);
    assert_eq!(tab.selection, Selection::Anchor(added.id.clone()));
    assert_eq!(tab.history.undo_len(), 1);

    // Ctrl+Z / Ctrl+Y undo and redo the input-driven anchor creation.
    let outcome = canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert!(outcome.repaint);
    assert_eq!(find_location(&tab, "loc-a").anchors.len(), 2);
    assert_eq!(tab.history.undo_len(), 0);
    assert_eq!(tab.history.redo_len(), 1);
    let outcome = canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Y));
    assert!(outcome.repaint);
    assert_eq!(find_location(&tab, "loc-a").anchors.len(), 3);
    assert_eq!(tab.history.undo_len(), 1);

    // Road tool: Esc cancels the draft without creating a path.
    let outcome = canvas_key(&mut tab, &mut state, egui::Key::R);
    assert!(outcome.repaint);
    assert_eq!(tab.tool, Tool::Road);
    canvas_click(
        &mut tab,
        &mut state,
        pos2(270.0, 100.0),
        SelectModifiers::NONE,
    );
    assert!(state.draft.is_some());
    let outcome = canvas_key(&mut tab, &mut state, egui::Key::Escape);
    assert!(outcome.repaint);
    assert!(state.draft.is_none());
    assert_eq!(tab.tool, Tool::Road);
    assert_eq!(tab.project.paths.len(), 1);
    assert_eq!(tab.history.undo_len(), 1);

    // Source -> preview -> target creates the path; R stays active, draft resets,
    // and inline rename is not opened automatically.
    canvas_click(
        &mut tab,
        &mut state,
        pos2(270.0, 100.0),
        SelectModifiers::NONE,
    );
    let draft = state.draft.clone().expect("draft");
    assert_eq!(draft.from, pin("pin-b"));
    canvas_hover(&mut tab, &mut state, pos2(600.0, 100.0));
    let draft = state.draft.clone().expect("draft");
    assert_eq!(draft.to_anchor, Some(pin("pin-c")));
    let outcome = canvas_click(
        &mut tab,
        &mut state,
        pos2(600.0, 100.0),
        SelectModifiers::NONE,
    );
    assert!(outcome.repaint);
    assert!(state.draft.is_none());
    assert_eq!(
        tab.tool,
        Tool::Road,
        "placing a path must keep the Road tool active"
    );
    assert_eq!(tab.project.paths.len(), 2);
    assert!(
        tab.inline_edit.is_none(),
        "placing a path must not open inline editing"
    );
    let Selection::Path(new_id) = tab.selection.clone() else {
        panic!("expected new path selection, got {:?}", tab.selection);
    };
    let created = find_path(&tab, new_id.as_str());
    assert_eq!(created.from, pin("pin-b"));
    assert_eq!(created.to, pin("pin-c"));
    assert_eq!(created.name, "Новый путь");
    assert_eq!(created.shape, PathShape::Curved);
    assert_eq!(tab.history.undo_len(), 2);
    assert!(!tab.history.in_transaction());

    // An explicit inline rename still opens its own transaction and commits on Enter.
    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::PathName(new_id.clone())
    ));
    let edit = tab.inline_edit.clone().expect("explicit inline edit");
    assert_eq!(edit.original, "Новый путь");
    assert!(tab.history.in_transaction());

    // Typing and Enter commit the inline rename as one more history entry.
    assert!(update_inline_edit(&mut tab, "Тропа вдоль реки"));
    assert_eq!(find_path(&tab, new_id.as_str()).name, "Тропа вдоль реки");
    let outcome = apply_inline_key(&mut tab, egui::Key::Enter, false, false);
    assert!(outcome.committed);
    assert!(tab.inline_edit.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 3);

    // Undo walks back rename, path creation and anchor creation; redo restores all.
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert_eq!(find_path(&tab, new_id.as_str()).name, "Новый путь");
    assert_eq!(tab.history.undo_len(), 2);
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert!(path_opt(&tab, new_id.as_str()).is_none());
    assert_eq!(tab.selection, Selection::None);
    assert_eq!(tab.history.undo_len(), 1);
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert_eq!(find_location(&tab, "loc-a").anchors.len(), 2);
    assert_eq!(tab.history.undo_len(), 0);

    for _ in 0..3 {
        canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl_shift(egui::Key::Z));
    }
    assert_eq!(find_location(&tab, "loc-a").anchors.len(), 3);
    assert_eq!(tab.project.paths.len(), 2);
    assert_eq!(find_path(&tab, new_id.as_str()).name, "Тропа вдоль реки");
    assert_eq!(tab.history.undo_len(), 3);
}

#[test]
fn canvas_input_marquee_shift_click_and_group_drag_commit_one_transaction() {
    let mut tab = tab();
    let mut state = CanvasState::new();
    let shift = SelectModifiers::SHIFT;

    // Shift+drag marquee selects the note intersecting the rectangle.
    canvas_press(&mut tab, &mut state, pos2(750.0, 500.0), shift);
    canvas_drag(&mut tab, &mut state, pos2(20.0, 310.0), shift);
    assert!(state.marquee.is_some());
    let outcome = canvas_release(&mut tab, &mut state, pos2(20.0, 310.0), shift);
    assert!(outcome.repaint);
    assert!(state.marquee.is_none());
    assert_eq!(tab.selection, Selection::Note(note_id("note-2")));
    assert_eq!(tab.history.undo_len(), 0);

    // Shift+click adds the location block to the multi selection.
    let outcome = canvas_click(&mut tab, &mut state, pos2(505.0, 280.0), shift);
    assert!(outcome.repaint);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-b")),
            BlockRef::Note(note_id("note-2")),
        ]))
    );

    // Ctrl+G groups the selected blocks through the shared action.
    let outcome = canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::G));
    assert!(outcome.repaint);
    assert_eq!(tab.project.groups.len(), 1);
    let group = tab.project.groups[0].clone();
    assert_eq!(group.name, "Группа 1");
    assert_eq!(tab.selection, Selection::Group(group.id.clone()));
    assert_eq!(
        find_location(&tab, "loc-b").group_id,
        Some(group.id.clone())
    );
    assert_eq!(find_note(&tab, "note-2").group_id, Some(group.id.clone()));
    assert_eq!(tab.history.undo_len(), 1);

    // Dragging any group member moves the whole group as one transaction.
    canvas_press(
        &mut tab,
        &mut state,
        pos2(500.0, 350.0),
        SelectModifiers::NONE,
    );
    assert_eq!(tab.selection, Selection::Group(group.id.clone()));
    assert!(tab.drag.is_some());
    canvas_drag(
        &mut tab,
        &mut state,
        pos2(540.0, 375.0),
        SelectModifiers::NONE,
    );
    assert_close(find_location(&tab, "loc-b").x, 540.0);
    assert_close(find_location(&tab, "loc-b").y, 25.0);
    assert_close(find_note(&tab, "note-2").x, 440.0);
    assert_close(find_note(&tab, "note-2").y, 325.0);
    assert_eq!(
        tab.history.undo_len(),
        1,
        "drag is not committed before release"
    );
    let outcome = canvas_release(
        &mut tab,
        &mut state,
        pos2(540.0, 375.0),
        SelectModifiers::NONE,
    );
    assert!(outcome.repaint);
    assert!(tab.drag.is_none());
    assert_eq!(tab.history.undo_len(), 2);

    // Undo restores the drag, then the grouping; redo replays both.
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert_close(find_location(&tab, "loc-b").x, 500.0);
    assert_close(find_location(&tab, "loc-b").y, 0.0);
    assert_close(find_note(&tab, "note-2").x, 400.0);
    assert_close(find_note(&tab, "note-2").y, 300.0);
    assert!(group_opt(&tab, group.id.as_str()).is_some());
    assert_eq!(tab.history.undo_len(), 1);
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert!(tab.project.groups.is_empty());
    assert_eq!(find_location(&tab, "loc-b").group_id, None);
    assert_eq!(find_note(&tab, "note-2").group_id, None);
    assert_eq!(tab.history.undo_len(), 0);
    for _ in 0..2 {
        canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl_shift(egui::Key::Z));
    }
    assert_close(find_location(&tab, "loc-b").x, 540.0);
    assert_close(find_note(&tab, "note-2").x, 440.0);
    assert_eq!(tab.project.groups.len(), 1);
}

#[test]
fn canvas_input_drag_moves_location_with_attached_note_once_and_undo_restores() {
    let mut tab = tab();
    let mut state = CanvasState::new();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    tab.history.clear();

    // (20, 250) is on loc-a's plaque, clear of the attached note and anchors.
    canvas_press(
        &mut tab,
        &mut state,
        pos2(20.0, 250.0),
        SelectModifiers::NONE,
    );
    assert_eq!(tab.selection, Selection::Location(loc_id("loc-a")));
    assert!(tab.drag.is_some());
    canvas_drag(
        &mut tab,
        &mut state,
        pos2(70.0, 280.0),
        SelectModifiers::NONE,
    );
    assert_close(find_location(&tab, "loc-a").x, 50.0);
    assert_close(find_location(&tab, "loc-a").y, 30.0);
    let note = find_note(&tab, "note-1");
    assert_close(note.x, 80.0);
    assert_close(note.y, 50.0);
    let attachment =
        location_attachment_view(&note.attachment.clone().expect("note stays attached"));
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_eq!(tab.history.undo_len(), 0);

    let outcome = canvas_release(
        &mut tab,
        &mut state,
        pos2(70.0, 280.0),
        SelectModifiers::NONE,
    );
    assert!(outcome.repaint);
    assert!(tab.drag.is_none());
    assert_eq!(tab.history.undo_len(), 1);
    assert_eq!(find_note(&tab, "note-2").x, 400.0);
    assert_eq!(find_note(&tab, "note-2").y, 300.0);

    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert_close(find_location(&tab, "loc-a").x, 0.0);
    assert_close(find_location(&tab, "loc-a").y, 0.0);
    assert_close(find_note(&tab, "note-1").x, 30.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);
    assert!(find_note(&tab, "note-1").attachment.is_some());
    assert_eq!(tab.history.undo_len(), 0);
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Y));
    assert_close(find_location(&tab, "loc-a").x, 50.0);
    assert_close(find_note(&tab, "note-1").x, 80.0);
    assert_close(find_note(&tab, "note-1").y, 50.0);
    assert_eq!(tab.history.undo_len(), 1);
}

#[test]
fn canvas_input_waypoint_drag_updates_waypoints_and_undo_redo() {
    let mut tab = tab();
    let mut state = CanvasState::new();
    let way = path_id("way-1");
    assert!(set_path_shape(&mut tab, &way, PathShape::Flex));
    let stored = find_path(&tab, "way-1").waypoints.clone();
    assert_eq!(stored.len(), 2);
    tab.history.clear();

    // Clicking the visible path line selects the path and exposes its waypoint markers.
    let mid = path_geometry(&tab.project, &tab.project.paths[0])
        .expect("geometry")
        .midpoint();
    canvas_click(
        &mut tab,
        &mut state,
        pos2(mid[0], mid[1]),
        SelectModifiers::NONE,
    );
    assert_eq!(tab.selection, Selection::Path(way.clone()));
    assert!(tab.drag.is_none());

    let a = world(&tab, "pin-a");
    let b = world(&tab, "pin-c");
    let positions = resolved_waypoint_positions(a, b, PathShape::Flex, &stored);
    assert_eq!(positions.len(), 2);
    let origin = positions[0];
    canvas_press(
        &mut tab,
        &mut state,
        pos2(origin[0], origin[1]),
        SelectModifiers::NONE,
    );
    let session = tab.drag.clone().expect("waypoint drag must start");
    assert!(matches!(
        session.kind,
        DragKind::Waypoint { ref path_id, index: 0 } if path_id == &way
    ));
    canvas_drag(
        &mut tab,
        &mut state,
        pos2(origin[0] + 25.0, origin[1] + 15.0),
        SelectModifiers::NONE,
    );
    let expected = PathWaypoint::from_world(a, b, [origin[0] + 25.0, origin[1] + 15.0]);
    let dragged = find_path(&tab, "way-1").waypoints.clone();
    assert_eq!(dragged.len(), 2);
    assert_close(dragged[0].along, expected.along);
    assert_close(dragged[0].across, expected.across);
    assert_close(dragged[1].along, stored[1].along);
    assert_close(dragged[1].across, stored[1].across);
    assert_eq!(tab.history.undo_len(), 0);
    let outcome = canvas_release(
        &mut tab,
        &mut state,
        pos2(origin[0] + 25.0, origin[1] + 15.0),
        SelectModifiers::NONE,
    );
    assert!(outcome.repaint);
    assert!(tab.drag.is_none());
    assert_eq!(tab.history.undo_len(), 1);

    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert_eq!(find_path(&tab, "way-1").waypoints, stored);
    assert_eq!(tab.history.undo_len(), 0);
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl_shift(egui::Key::Z));
    let redone = find_path(&tab, "way-1").waypoints.clone();
    assert_close(redone[0].along, expected.along);
    assert_close(redone[0].across, expected.across);
    assert_eq!(tab.history.undo_len(), 1);
}

#[test]
fn context_menu_commands_execute_shared_actions_with_history() {
    let mut tab = tab();
    let mut state = CanvasState::new();
    let viewport = canvas_viewport();
    let way = path_id("way-1");
    let loc_a = loc_id("loc-a");
    let pin_c = pin("pin-c");
    let a = world(&tab, "pin-a");
    let b = world(&tab, "pin-c");
    let flex_defaults = default_waypoints(a, b, PathShape::Flex);

    // Path shape/routing/waypoints/direction commands call app::actions.
    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::SetPathShape(way.clone(), PathShape::Flex),
    );
    assert!(outcome.repaint);
    assert_eq!(find_path(&tab, "way-1").shape, PathShape::Flex);
    assert_eq!(find_path(&tab, "way-1").waypoints, flex_defaults);
    assert_eq!(tab.history.undo_len(), before + 1);

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::AddWaypoint(way.clone()),
    );
    assert!(outcome.repaint);
    assert_eq!(find_path(&tab, "way-1").waypoints.len(), 3);
    assert_eq!(tab.history.undo_len(), before + 1);

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::ResetWaypoints(way.clone()),
    );
    assert!(outcome.repaint);
    assert_eq!(find_path(&tab, "way-1").waypoints, flex_defaults);
    assert_eq!(tab.history.undo_len(), before + 1);

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::SetPathRouting(way.clone(), PathRouting::Around),
    );
    assert!(outcome.repaint);
    assert_eq!(find_path(&tab, "way-1").routing, PathRouting::Around);
    assert_eq!(tab.history.undo_len(), before + 1);

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::SwapPathDirection(way.clone()),
    );
    assert!(outcome.repaint);
    assert_eq!(find_path(&tab, "way-1").from, pin("pin-c"));
    assert_eq!(find_path(&tab, "way-1").to, pin("pin-a"));
    assert_eq!(tab.history.undo_len(), before + 1);
    assert!(tab.undo());
    assert_eq!(find_path(&tab, "way-1").from, pin("pin-a"));

    // Note tone and attachment commands.
    let note_1 = note_id("note-1");
    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::SetNoteTone(note_1.clone(), NoteTone::Wine),
    );
    assert!(outcome.repaint);
    assert_eq!(find_note(&tab, "note-1").tone, NoteTone::Wine);
    assert_eq!(tab.history.undo_len(), before + 1);

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::AttachNote {
            note_id: note_1.clone(),
            location_id: loc_a.clone(),
        },
    );
    assert!(outcome.repaint);
    let attachment = location_attachment_view(
        &find_note(&tab, "note-1")
            .attachment
            .clone()
            .expect("note must be attached"),
    );
    assert_eq!(attachment.location_id, loc_a);
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_eq!(tab.history.undo_len(), before + 1);

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::DetachNote(note_1.clone()),
    );
    assert!(outcome.repaint);
    assert!(find_note(&tab, "note-1").attachment.is_none());
    assert_eq!(tab.history.undo_len(), before + 1);

    // Layer command applies to the current selection.
    tab.selection = Selection::Note(note_1.clone());
    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::ZOrder(ZOrderCommand::BringToFront),
    );
    assert!(outcome.repaint);
    assert_eq!(
        layer_order(&tab.project).last(),
        Some(&LayerRef::Note(note_1.clone()))
    );
    assert_eq!(tab.history.undo_len(), before + 1);

    // Group/ungroup commands operate on the selected blocks.
    tab.select_blocks(
        [
            BlockRef::Location(loc_id("loc-b")),
            BlockRef::Note(note_id("note-2")),
        ],
        false,
    );
    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::GroupSelection,
    );
    assert!(outcome.repaint);
    assert!(outcome.toast.is_some());
    assert_eq!(tab.project.groups.len(), 1);
    let group = tab.project.groups[0].clone();
    assert_eq!(tab.selection, Selection::Group(group.id.clone()));
    assert_eq!(tab.history.undo_len(), before + 1);
    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::Ungroup(group.id.clone()),
    );
    assert!(outcome.repaint);
    assert!(tab.project.groups.is_empty());
    assert_eq!(tab.selection, Selection::None);
    assert_eq!(tab.history.undo_len(), before + 1);

    // Inline commands open the inline editor on the same fields.
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::EditNoteTitle(note_1.clone()),
    );
    assert!(outcome.repaint);
    assert_eq!(
        tab.inline_edit.as_ref().map(|edit| edit.target.clone()),
        Some(InlineTarget::NoteTitle(note_1.clone()))
    );
    let _ = cancel_inline_edit(&mut tab);
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::RenameLocation(loc_a.clone()),
    );
    assert!(outcome.repaint);
    assert_eq!(
        tab.inline_edit.as_ref().map(|edit| edit.target.clone()),
        Some(InlineTarget::LocationTitle(loc_a.clone()))
    );
    let _ = cancel_inline_edit(&mut tab);

    // Tool-switching commands reset transients and select the right object.
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::AddAnchorMode(loc_a.clone()),
    );
    assert!(outcome.repaint);
    assert_eq!(tab.tool, Tool::Point);
    assert_eq!(tab.selection, Selection::Location(loc_a.clone()));
    assert!(outcome.toast.is_some());
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::StartPathFrom(pin("pin-b")),
    );
    assert!(outcome.repaint);
    assert_eq!(tab.tool, Tool::Road);
    assert_eq!(tab.selection, Selection::Anchor(pin("pin-b")));
    assert_eq!(
        state.draft.as_ref().map(|draft| draft.from.clone()),
        Some(pin("pin-b"))
    );

    // Create-note-at opens the inline title editor for the new note.
    let notes_before = tab.project.notes.len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::CreateNoteAt {
            world: [900.0, 500.0],
        },
    );
    assert!(outcome.repaint);
    assert_eq!(tab.project.notes.len(), notes_before + 1);
    let new_note = tab.project.notes.last().expect("new note");
    assert_eq!((new_note.x, new_note.y), (900.0, 500.0));
    assert_eq!(
        tab.inline_edit.as_ref().map(|edit| edit.target.clone()),
        Some(InlineTarget::NoteTitle(new_note.id.clone()))
    );
    let _ = cancel_inline_edit(&mut tab);

    // File/view intents.
    let outcome = apply_context_command(&mut tab, &mut state, viewport, ContextCommand::AddImage);
    assert!(outcome.add_image_requested);
    assert!(outcome.repaint);
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::OpenProperties,
    );
    assert!(outcome.reveal_inspector);
    assert!(outcome.repaint);
    let outcome = apply_context_command(&mut tab, &mut state, viewport, ContextCommand::FitAtlas);
    assert!(outcome.repaint);
    assert_ne!(tab.camera, Camera::default());
    let outcome = apply_context_command(&mut tab, &mut state, viewport, ContextCommand::FitAtlas);
    assert!(!outcome.repaint);
    let outcome = apply_context_command(&mut tab, &mut state, viewport, ContextCommand::ZoomReset);
    assert!(outcome.repaint);
    assert_close(tab.camera.zoom, 1.0);
    let outcome = apply_context_command(&mut tab, &mut state, viewport, ContextCommand::ZoomReset);
    assert!(!outcome.repaint);

    // Delete commands go through confirmation or immediate deletion with history.
    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::DeletePath(way.clone()),
    );
    assert!(outcome.repaint);
    assert!(outcome.toast.is_some());
    assert!(path_opt(&tab, "way-1").is_none());
    assert_eq!(tab.history.undo_len(), before + 1);
    assert!(tab.undo());
    assert!(path_opt(&tab, "way-1").is_some());

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::DeleteNote(note_id("note-2")),
    );
    assert!(outcome.repaint);
    assert!(outcome.toast.is_some());
    assert!(note_opt(&tab, "note-2").is_none());
    assert_eq!(tab.history.undo_len(), before + 1);
    assert!(tab.undo());
    assert!(note_opt(&tab, "note-2").is_some());

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::DeleteLocation(loc_a.clone()),
    );
    assert!(outcome.repaint);
    assert!(state.pending_delete.is_some());
    assert_eq!(tab.project.locations.len(), 2);
    let outcome = confirm_pending_delete(&mut tab, &mut state);
    assert!(outcome.repaint);
    assert!(location_opt(&tab, "loc-a").is_none());
    assert_eq!(tab.history.undo_len(), before + 1);
    assert!(tab.undo());
    assert!(location_opt(&tab, "loc-a").is_some());

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::DeleteAnchor(pin_c.clone()),
    );
    assert!(outcome.repaint);
    assert!(state.pending_delete.is_some());
    assert_eq!(
        state
            .pending_delete
            .as_ref()
            .map(|pending| pending.action.clone()),
        Some(crate::canvas::input::DeleteAction::Anchor(pin_c.clone()))
    );
    let outcome = confirm_pending_delete(&mut tab, &mut state);
    assert!(outcome.repaint);
    assert!(path_opt(&tab, "way-1").is_none());
    assert_eq!(tab.history.undo_len(), before + 1);
    assert!(tab.undo());
    assert!(path_opt(&tab, "way-1").is_some());
}

#[test]
fn canvas_input_context_menu_keyboard_executes_shape_and_tone_commands() {
    let mut tab = tab();
    let mut state = CanvasState::new();
    let way = path_id("way-1");
    let mid = path_geometry(&tab.project, &tab.project.paths[0])
        .expect("geometry")
        .midpoint();

    // Right-click on the visible path line selects the path and opens its menu.
    let outcome = handle_canvas_input(
        &mut tab,
        &mut state,
        canvas_viewport(),
        &CanvasInput::secondary_click(pos2(mid[0], mid[1]), SelectModifiers::NONE),
    );
    assert!(outcome.repaint);
    assert_eq!(tab.selection, Selection::Path(way.clone()));
    let menu = state.context_menu.clone().expect("path menu");
    assert_eq!(menu.highlighted, Some(0));

    // The path menu now starts with «Открыть свойства», «Скрыть», «Заблокировать»,
    // then the shape section: four downs reach «Гибкая».
    canvas_key(&mut tab, &mut state, egui::Key::ArrowDown);
    canvas_key(&mut tab, &mut state, egui::Key::ArrowDown);
    assert_eq!(
        state
            .context_menu
            .clone()
            .expect("path menu")
            .highlighted_command(),
        Some(&ContextCommand::SetPathLocked(way.clone(), true))
    );
    canvas_key(&mut tab, &mut state, egui::Key::ArrowDown);
    canvas_key(&mut tab, &mut state, egui::Key::ArrowDown);
    let menu = state.context_menu.clone().expect("path menu");
    assert_eq!(
        menu.highlighted_command(),
        Some(&ContextCommand::SetPathShape(way.clone(), PathShape::Flex))
    );
    let outcome = canvas_key(&mut tab, &mut state, egui::Key::Enter);
    assert!(outcome.repaint);
    assert!(state.context_menu.is_none());
    assert_eq!(find_path(&tab, "way-1").shape, PathShape::Flex);
    let a = world(&tab, "pin-a");
    let b = world(&tab, "pin-c");
    assert_eq!(
        find_path(&tab, "way-1").waypoints,
        default_waypoints(a, b, PathShape::Flex)
    );
    assert_eq!(tab.history.undo_len(), 1);

    // Right-click on the free note opens its menu; six downs (after the two
    // visibility/lock entries) reach «Печать».
    let outcome = handle_canvas_input(
        &mut tab,
        &mut state,
        canvas_viewport(),
        &CanvasInput::secondary_click(pos2(450.0, 350.0), SelectModifiers::NONE),
    );
    assert!(outcome.repaint);
    assert_eq!(tab.selection, Selection::Note(note_id("note-2")));
    assert!(state.context_menu.is_some());
    for _ in 0..6 {
        canvas_key(&mut tab, &mut state, egui::Key::ArrowDown);
    }
    let menu = state.context_menu.clone().expect("note menu");
    assert_eq!(
        menu.highlighted_command(),
        Some(&ContextCommand::SetNoteTone(
            note_id("note-2"),
            NoteTone::Wine
        ))
    );
    let outcome = canvas_key(&mut tab, &mut state, egui::Key::Enter);
    assert!(outcome.repaint);
    assert!(state.context_menu.is_none());
    assert_eq!(find_note(&tab, "note-2").tone, NoteTone::Wine);
    assert_eq!(tab.history.undo_len(), 2);

    // Undo reverts the tone and then the path shape.
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert_eq!(find_note(&tab, "note-2").tone, NoteTone::Ink);
    assert_eq!(tab.history.undo_len(), 1);
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert_eq!(find_path(&tab, "way-1").shape, PathShape::Curved);
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn canvas_input_double_click_opens_inline_editor_and_commit_cancel_update_history() {
    let mut tab = tab();
    let mut state = CanvasState::new();

    // Double-click on the note title starts inline editing of NoteTitle.
    let outcome = handle_canvas_input(
        &mut tab,
        &mut state,
        canvas_viewport(),
        &CanvasInput::double_click(pos2(500.0, 320.0), SelectModifiers::NONE),
    );
    assert!(outcome.repaint);
    assert_eq!(
        tab.inline_edit.as_ref().map(|edit| edit.target.clone()),
        Some(InlineTarget::NoteTitle(note_id("note-2")))
    );
    assert!(update_inline_edit(&mut tab, "Новый заголовок"));
    assert_eq!(find_note(&tab, "note-2").title, "Новый заголовок");
    let outcome = apply_inline_key(&mut tab, egui::Key::Enter, false, false);
    assert!(outcome.committed);
    assert!(tab.inline_edit.is_none());
    assert_eq!(tab.history.undo_len(), 1);

    // Undo/redo through canvas input reverts and reapplies the committed title.
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert_eq!(find_note(&tab, "note-2").title, "Свободная заметка");
    assert_eq!(tab.history.undo_len(), 0);
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Y));
    assert_eq!(find_note(&tab, "note-2").title, "Новый заголовок");
    assert_eq!(tab.history.undo_len(), 1);

    // Double-click on the location plaque edits the title; Esc cancels the edit.
    let outcome = handle_canvas_input(
        &mut tab,
        &mut state,
        canvas_viewport(),
        &CanvasInput::double_click(pos2(100.0, 220.0), SelectModifiers::NONE),
    );
    assert!(outcome.repaint);
    assert_eq!(
        tab.inline_edit.as_ref().map(|edit| edit.target.clone()),
        Some(InlineTarget::LocationTitle(loc_id("loc-a")))
    );
    assert!(update_inline_edit(&mut tab, "Черновик имени"));
    assert_eq!(find_location(&tab, "loc-a").title, "Черновик имени");
    let outcome = apply_inline_key(&mut tab, egui::Key::Escape, false, false);
    assert!(outcome.cancelled);
    assert!(tab.inline_edit.is_none());
    assert_eq!(find_location(&tab, "loc-a").title, "Старый перевал");
    assert_eq!(tab.history.undo_len(), 1);

    // Canvas input is frozen while the inline editor is active.
    handle_canvas_input(
        &mut tab,
        &mut state,
        canvas_viewport(),
        &CanvasInput::double_click(pos2(500.0, 320.0), SelectModifiers::NONE),
    );
    assert!(tab.inline_edit.is_some());
    let outcome = canvas_key(&mut tab, &mut state, egui::Key::Escape);
    assert_eq!(outcome, crate::canvas::input::InputOutcome::default());
    assert!(tab.inline_edit.is_some());
    let _ = cancel_inline_edit(&mut tab);
}

// ======================================================================
// Task 11 (QA): оконная оболочка, вкладки, сохранение, импорт и воркеры.
// ======================================================================

mod task11_app_tests {
    use std::io::Cursor;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use egui::{Context, Event, Key, Modifiers, Pos2, RawInput, Rect, Vec2, pos2, vec2};
    use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};

    use crate::app::{
        AppUiState, AtlasTab, ConfirmAction, EncodingProgress, GlobalShortcuts, GridMapApp,
        InlineTarget, SaveState, Selection, TabId, TabSet, Toast, ToastKind, Tool,
        begin_inline_edit, commit_inline_edit, encoding_status_for, path_identity,
        paths_refer_to_same_file, read_image_file_bounded, request_inspector_delete,
        set_location_title, set_project_title, take_global_shortcuts, update_inline_edit,
    };
    use crate::assets::{
        AVIF_QUALITY, AssetStatus, AssetStore, DecodeError, asset_id_for_bytes, content_hash,
        encode_avif_rgba, encode_data_url, insert_image_from_bytes,
        register_pending_image_from_bytes, sniff_image_media_type,
    };
    use crate::canvas::{
        CanvasState, DeleteAction, InputOutcome, ZOOM_BUTTON_FACTOR, cancel_pending_delete,
        confirm_pending_delete, show_delete_confirmation,
    };
    use crate::demo::{
        DEMO_OBSERVATORY_ID, DEMO_PASS_ID, DEMO_RUMOR_NOTE_ID, DEMO_SALT_ROAD_ID, DEMO_TITLE,
        demo_tab,
    };
    use crate::geometry::{Camera, MAX_ZOOM, MIN_ZOOM};
    use crate::model::{
        Anchor, AnchorId, AssetId, Location, LocationId, MAX_IMAGE_BYTES, MAX_LOCATIONS, PathId,
        Project, Viewport,
    };
    use crate::persistence::{FileFormat, read_project_file, write_project_file};
    use crate::routes::{RouteGraph, RouteNodeId, alternative_routes};
    use crate::ui::{
        ChromeAction, ConfirmChoice, ErrorDialog, InspectorDeleteRequest, RouteNodeMode, RouteTab,
        SaveDialogAction, SaveDialogError, SaveDialogState, SaveMode, SaveTarget,
        check_target_not_open_elsewhere, plan_save, plan_save_for_tabs, show_save_dialog,
        status_text, window_chrome, window_title,
    };

    fn task11_assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() <= 1.0e-3,
            "expected {expected}, got {actual}"
        );
    }

    fn task11_location<'a>(tab: &'a AtlasTab, id: &str) -> &'a Location {
        tab.project
            .locations
            .iter()
            .find(|location| location.id.as_str() == id)
            .expect("location must exist")
    }

    fn task11_png_bytes() -> Vec<u8> {
        let image = RgbaImage::from_pixel(4, 4, Rgba([210, 120, 60, 255]));
        let mut cursor = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut cursor, ImageFormat::Png)
            .expect("PNG encoding must succeed");
        cursor.into_inner()
    }

    fn task11_png_project(title: &str) -> (Project, AssetStore) {
        let bytes = task11_png_bytes();
        let data_url = encode_data_url("image/png", &bytes);
        let mut assets = AssetStore::default();
        let image = insert_image_from_bytes(&mut assets, &data_url, &bytes)
            .expect("PNG must decode into the asset store");
        let project = Project {
            title: title.to_owned(),
            locations: vec![Location {
                id: LocationId::from("loc-task11"),
                title: "Локация Task 11".to_owned(),
                description: "Проверка открытия файла.".to_owned(),
                image,
                x: 10.0,
                y: 20.0,
                width: 300.0,
                aspect: 1.0,
                anchors: vec![Anchor {
                    id: AnchorId::from("pin-task11"),
                    name: "Вход".to_owned(),
                    u: 0.5,
                    v: 0.5,
                    size: None,
                }],
                z_index: 0,
                group_id: None,
                hidden: false,
                locked: false,
            }],
            paths: Vec::new(),
            notes: Vec::new(),
            groups: Vec::new(),
        };
        (project, assets)
    }

    fn task11_write_project(dir: &Path, name: &str, title: &str) -> PathBuf {
        let (project, assets) = task11_png_project(title);
        let path = dir.join(name);
        let viewport = Viewport {
            x: 111.0,
            y: 222.0,
            zoom: 1.25,
        };
        write_project_file(&path, &project, &assets, Some(viewport), FileFormat::V1Json)
            .expect("project file must be written");
        path
    }

    // ------------------------------------------------------------------
    // new_headless / Default
    // ------------------------------------------------------------------

    #[test]
    fn task11_new_headless_and_default_start_empty_and_with_demo_exposes_demo_state() {
        let app = GridMapApp::new_headless();
        assert!(app.tabs.is_empty(), "new_headless must start without tabs");
        assert_eq!(app.tabs.active_id(), None);
        assert!(app.app_icon.is_none(), "headless app has no icon texture");
        assert_eq!(window_title(&app.tabs), "GridMapHelper");
        assert!(app.ui.inspector_open);
        assert!(app.ui.show_anchor_names);
        assert!(!app.ui.route_calculator_open);
        assert!(!app.ui.shortcuts_open);
        assert!(!app.ui.about_open);
        assert!(!app.ui.maximized);
        assert_eq!(app.ui.encoding, None);
        assert!(app.route_dialog.is_none());
        assert!(app.confirm.is_none());
        assert!(app.error.is_none());
        assert!(!app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, None);
        assert!(app.toasts.is_empty());
        assert!(!app.exit_requested);
        assert!(app.pending_after_save.is_none());
        assert!(app.recent_folders.is_empty());
        assert!(app.encoding.is_empty());

        let default_app = GridMapApp::default();
        assert!(default_app.tabs.is_empty());
        assert_eq!(default_app.tabs.active_id(), None);
        assert_eq!(window_title(&default_app.tabs), "GridMapHelper");
        assert!(default_app.ui.inspector_open);
        assert!(default_app.ui.show_anchor_names);
        assert!(default_app.save_dialog.tab_id.is_none());

        let app = GridMapApp::new_headless_with_demo();
        assert_eq!(app.tabs.len(), 1);
        assert!(app.app_icon.is_none(), "headless app has no icon texture");
        let active = app.tabs.active().expect("demo tab must be active");
        assert_eq!(active.project.title, DEMO_TITLE);
        assert_eq!(active.display_title(), DEMO_TITLE);
        assert_eq!(active.project.locations.len(), 3);
        assert_eq!(active.project.paths.len(), 3);
        assert_eq!(active.project.notes.len(), 2);
        assert_eq!(active.project.groups.len(), 1);
        assert!(app.ui.inspector_open);
        assert!(app.ui.show_anchor_names);
        assert_eq!(
            window_title(&app.tabs),
            format!("{DEMO_TITLE} — GridMapHelper")
        );
    }

    // ------------------------------------------------------------------
    // apply_chrome_action
    // ------------------------------------------------------------------

    #[test]
    fn task11_chrome_new_project_adds_empty_active_tab_and_activate_switches_back() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        app.apply_chrome_action(&ctx, ChromeAction::NewProject);
        assert_eq!(app.tabs.len(), 2);
        let new_id = app.tabs.active_id().expect("new tab must be active");
        assert_ne!(new_id, demo_id);
        let new_tab = app.tabs.get(new_id).expect("new tab");
        assert_eq!(new_tab.project.title, "Новый атлас");
        assert!(new_tab.project.locations.is_empty());
        assert!(new_tab.project.paths.is_empty());
        assert!(new_tab.project.notes.is_empty());
        assert!(new_tab.project.groups.is_empty());
        assert!(new_tab.assets.is_empty());
        assert_eq!(new_tab.current_path, None);
        assert!(app.ui.inspector_open);
        assert!(app.toasts.is_empty());

        app.apply_chrome_action(&ctx, ChromeAction::ActivateTab(demo_id));
        assert_eq!(app.tabs.active_id(), Some(demo_id));
        assert_eq!(
            app.tabs.active().expect("demo tab").project.title,
            DEMO_TITLE
        );
        app.apply_chrome_action(&ctx, ChromeAction::ActivateTab(TabId::new(9999)));
        assert_eq!(app.tabs.active_id(), Some(demo_id));

        // Closing a clean tab removes it immediately and keeps the other tab active.
        app.apply_chrome_action(&ctx, ChromeAction::CloseTab(new_id));
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs.active_id(), Some(demo_id));
        assert!(app.confirm.is_none());
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Info, "Вкладка закрыта"))
        );

        // Unknown ids are ignored.
        let toast_count = app.toasts.len();
        app.apply_chrome_action(&ctx, ChromeAction::CloseTab(TabId::new(9999)));
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.toasts.len(), toast_count);

        // Closing the last clean tab leaves the empty start with no tabs.
        app.apply_chrome_action(&ctx, ChromeAction::CloseTab(demo_id));
        assert!(app.tabs.is_empty());
        assert_eq!(app.tabs.active_id(), None);
        assert!(app.confirm.is_none());
        assert!(!app.exit_requested);
        assert_eq!(window_title(&app.tabs), "GridMapHelper");
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Info, "Вкладка закрыта"))
        );
    }

    #[test]
    fn task11_chrome_toggle_inspector_and_route_calculator_flags_and_highlight() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(app.ui.inspector_open);
        app.apply_chrome_action(&ctx, ChromeAction::ToggleInspector);
        assert!(!app.ui.inspector_open);
        app.apply_chrome_action(&ctx, ChromeAction::ToggleInspector);
        assert!(app.ui.inspector_open);

        let road = PathId::from(DEMO_SALT_ROAD_ID);
        app.tabs
            .active_mut()
            .expect("demo tab")
            .set_route_highlight([road.clone()]);
        assert!(
            app.tabs
                .active()
                .expect("demo tab")
                .route_highlight
                .as_ref()
                .is_some_and(|highlight| highlight.contains(&road))
        );
        assert!(app.route_dialog.is_none());
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        assert!(app.ui.route_calculator_open);
        assert!(app.route_dialog.is_some());
        assert!(
            app.tabs
                .active()
                .expect("demo tab")
                .route_highlight
                .is_some()
        );
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        assert!(!app.ui.route_calculator_open);
        assert!(app.route_dialog.is_none());
        assert!(
            app.tabs
                .active()
                .expect("demo tab")
                .route_highlight
                .is_none(),
            "closing the calculator clears the highlight"
        );

        // A new project keeps the calculator open and moves the demo session to the
        // inactive-tab map while the new tab gets a fresh session.
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        assert!(app.route_dialog.is_some());
        app.canvas.space_down = true;
        app.apply_chrome_action(&ctx, ChromeAction::NewProject);
        let new_id = app.tabs.active_id().expect("new tab");
        assert!(app.ui.route_calculator_open);
        assert!(app.route_dialog.is_some());
        assert!(app.route_dialogs.contains_key(&demo_id));
        assert!(!app.route_dialogs.contains_key(&new_id));
        assert!(!app.canvas.space_down);
        assert_eq!(app.tabs.len(), 2);
        assert_ne!(new_id, demo_id);
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        assert!(!app.ui.route_calculator_open);
        assert!(app.route_dialog.is_none());
        assert!(app.route_dialogs.is_empty());
    }

    #[test]
    fn task11_chrome_zoom_actions_update_active_camera_and_empty_tabset_is_safe() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        app.last_viewport = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        let initial = app.tabs.get(demo_id).expect("demo tab").camera;
        assert!(initial.zoom.is_finite() && initial.zoom > 0.0);

        app.apply_chrome_action(&ctx, ChromeAction::ZoomIn);
        let zoomed_in = app.tabs.get(demo_id).expect("demo tab").camera;
        assert!(zoomed_in.zoom > initial.zoom);
        task11_assert_close(
            zoomed_in.zoom,
            (initial.zoom * ZOOM_BUTTON_FACTOR).min(MAX_ZOOM),
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").history.undo_len(),
            0,
            "zoom is not a project edit"
        );

        app.apply_chrome_action(&ctx, ChromeAction::ZoomOut);
        let zoomed_out = app.tabs.get(demo_id).expect("demo tab").camera;
        task11_assert_close(zoomed_out.zoom, initial.zoom);
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project.title,
            DEMO_TITLE
        );

        for _ in 0..40 {
            app.apply_chrome_action(&ctx, ChromeAction::ZoomIn);
        }
        task11_assert_close(
            app.tabs.get(demo_id).expect("demo tab").camera.zoom,
            MAX_ZOOM,
        );
        for _ in 0..80 {
            app.apply_chrome_action(&ctx, ChromeAction::ZoomOut);
        }
        task11_assert_close(
            app.tabs.get(demo_id).expect("demo tab").camera.zoom,
            MIN_ZOOM,
        );

        // Fit is deterministic and idempotent; it differs from a forced extreme camera.
        app.tabs.get_mut(demo_id).expect("demo tab").camera = Camera {
            x: 0.0,
            y: 0.0,
            zoom: MAX_ZOOM,
        };
        app.apply_chrome_action(&ctx, ChromeAction::Fit);
        let fitted = app.tabs.get(demo_id).expect("demo tab").camera;
        assert_ne!(
            fitted,
            Camera {
                x: 0.0,
                y: 0.0,
                zoom: MAX_ZOOM,
            }
        );
        assert!((MIN_ZOOM..=MAX_ZOOM).contains(&fitted.zoom));
        app.apply_chrome_action(&ctx, ChromeAction::Fit);
        assert_eq!(app.tabs.get(demo_id).expect("demo tab").camera, fitted);

        // Actions with an empty tab set must not panic or create tabs.
        assert!(app.tabs.force_close_tab(demo_id));
        assert!(app.tabs.is_empty());
        for action in [
            ChromeAction::Undo,
            ChromeAction::Redo,
            ChromeAction::ZoomIn,
            ChromeAction::ZoomOut,
            ChromeAction::Fit,
            ChromeAction::ToggleInspector,
            ChromeAction::ToggleRouteCalculator,
            ChromeAction::ActivateTab(TabId::new(42)),
            ChromeAction::CloseTab(TabId::new(42)),
            ChromeAction::RevealCurrentFile,
            ChromeAction::CopyPath,
        ] {
            app.apply_chrome_action(&ctx, action);
        }
        assert!(app.tabs.is_empty());
        assert!(app.save_dialog.tab_id.is_none());
        // Calculator cannot open without an active tab and closes if it was open.
        assert!(!app.ui.route_calculator_open);
        assert!(app.route_dialog.is_none());
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        assert!(!app.ui.route_calculator_open);
        assert!(app.route_dialog.is_none());
        app.apply_chrome_action(&ctx, ChromeAction::ToggleInspector);
        assert!(app.ui.inspector_open);
    }

    #[test]
    fn task11_chrome_undo_redo_restore_renames_reset_canvas_and_are_noops_on_empty_history() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let original_project = app.tabs.get(demo_id).expect("demo tab").project.clone();
        app.undo_active();
        app.redo_active();
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project,
            original_project
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").history.undo_len(),
            0
        );

        app.canvas.space_down = true;
        app.undo_active();
        assert!(
            app.canvas.space_down,
            "a no-op undo must not reset canvas interaction state"
        );
        app.apply_chrome_action(&ctx, ChromeAction::Redo);
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project,
            original_project
        );

        let pass_id = LocationId::from(DEMO_PASS_ID);
        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            assert!(set_location_title(tab, &pass_id, "Переименованный перевал"));
        }
        assert_eq!(
            task11_location(app.tabs.get(demo_id).expect("demo tab"), DEMO_PASS_ID).title,
            "Переименованный перевал"
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").history.undo_len(),
            1
        );

        app.apply_chrome_action(&ctx, ChromeAction::Undo);
        assert_eq!(
            task11_location(app.tabs.get(demo_id).expect("demo tab"), DEMO_PASS_ID).title,
            "Старый перевал"
        );
        assert!(
            !app.canvas.space_down,
            "a successful undo resets canvas interaction state"
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").history.redo_len(),
            1
        );
        app.undo_active();
        assert_eq!(
            task11_location(app.tabs.get(demo_id).expect("demo tab"), DEMO_PASS_ID).title,
            "Старый перевал"
        );
        app.apply_chrome_action(&ctx, ChromeAction::Redo);
        assert_eq!(
            task11_location(app.tabs.get(demo_id).expect("demo tab"), DEMO_PASS_ID).title,
            "Переименованный перевал"
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").history.undo_len(),
            1
        );

        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            assert!(set_project_title(tab, "Новое имя"));
        }
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project.title,
            "Новое имя"
        );
        app.undo_active();
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project.title,
            DEMO_TITLE
        );
        app.redo_active();
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project.title,
            "Новое имя"
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").history.undo_len(),
            2
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").history.redo_len(),
            0
        );
    }

    #[test]
    fn task11_chrome_minimize_maximize_and_help_flags() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        app.apply_chrome_action(&ctx, ChromeAction::Minimize);
        assert!(!app.ui.maximized);
        assert!(!app.exit_requested);
        app.apply_chrome_action(&ctx, ChromeAction::ToggleMaximize);
        assert!(app.ui.maximized);
        app.apply_chrome_action(&ctx, ChromeAction::ToggleMaximize);
        assert!(!app.ui.maximized);
        assert!(!app.ui.shortcuts_open);
        assert!(!app.ui.about_open);
        app.apply_chrome_action(&ctx, ChromeAction::Shortcuts);
        assert!(app.ui.shortcuts_open);
        assert!(!app.ui.about_open);
        app.apply_chrome_action(&ctx, ChromeAction::About);
        assert!(app.ui.about_open);
        app.apply_chrome_action(&ctx, ChromeAction::None);
        assert!(app.ui.shortcuts_open);
        assert!(app.ui.about_open);
        assert_eq!(app.tabs.len(), 1);
        assert!(app.error.is_none());
    }

    #[test]
    fn task11_chrome_repository_actions_report_missing_file_or_copy_path() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");

        app.apply_chrome_action(&ctx, ChromeAction::RevealCurrentFile);
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Alert, "Атлас ещё не сохранён в файл"))
        );
        assert!(app.error.is_none());

        app.toasts.clear();
        app.apply_chrome_action(&ctx, ChromeAction::CopyPath);
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Alert, "Атлас ещё не сохранён в файл"))
        );
        assert!(app.error.is_none());

        app.toasts.clear();
        let saved_path = dir.path().join("atlas.gridmap");
        app.tabs.get_mut(demo_id).expect("demo tab").current_path = Some(saved_path.clone());
        app.apply_chrome_action(&ctx, ChromeAction::CopyPath);
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Путь к файлу скопирован"))
        );
        assert!(app.error.is_none());

        // A missing current file only reports a toast; existing files are not opened here.
        app.toasts.clear();
        let missing_path = dir.path().join("missing.gridmap");
        app.tabs.get_mut(demo_id).expect("demo tab").current_path = Some(missing_path);
        app.apply_chrome_action(&ctx, ChromeAction::RevealCurrentFile);
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Alert, "Файл атласа не найден на диске"))
        );
        assert!(app.error.is_none());
        assert_eq!(
            app.tabs
                .get(demo_id)
                .expect("demo tab")
                .current_path
                .as_ref(),
            Some(&dir.path().join("missing.gridmap"))
        );

        assert!(app.error.is_none());
    }

    // ------------------------------------------------------------------
    // Закрытие вкладок
    // ------------------------------------------------------------------

    #[test]
    fn task11_close_dirty_tab_confirm_cancel_and_confirm_without_save() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Грязный атлас"
        ));
        app.request_close_tab(&ctx, demo_id);
        let dialog = app
            .confirm
            .clone()
            .expect("dirty tab must request confirmation");
        assert_eq!(dialog.action, ConfirmAction::CloseTab(demo_id));
        assert_eq!(dialog.title, "Закрыть вкладку «Грязный атлас»?");
        assert!(dialog.message.contains("Грязный атлас"));
        assert!(dialog.message.contains("несохранённые изменения"));
        assert_eq!(dialog.save_label.as_deref(), Some("Сохранить…"));
        assert_eq!(dialog.confirm_label, "Закрыть без сохранения");
        assert_eq!(dialog.cancel_label, "Отмена");
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project.title,
            "Грязный атлас"
        );
        assert!(app.toasts.is_empty());
        assert!(!app.exit_requested);

        app.resolve_confirm(&ctx, ConfirmChoice::Cancel);
        assert!(app.confirm.is_none());
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs.active_id(), Some(demo_id));
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project.title,
            "Грязный атлас"
        );
        assert!(app.tabs.get(demo_id).expect("demo tab").dirty());
        assert!(app.toasts.is_empty());

        // Resolving without a dialog is a no-op.
        app.resolve_confirm(&ctx, ConfirmChoice::Cancel);
        app.request_close_tab(&ctx, demo_id);
        assert!(app.confirm.is_some());
        app.resolve_confirm(&ctx, ConfirmChoice::Confirm);
        assert!(app.confirm.is_none());
        assert!(app.tabs.is_empty());
        assert_eq!(app.tabs.active_id(), None);
        assert!(!app.exit_requested);
        assert_eq!(window_title(&app.tabs), "GridMapHelper");
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Info, "Вкладка закрыта"))
        );
    }

    #[test]
    fn task11_close_dirty_tab_save_retries_after_error_and_closes_after_success() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Закрываемый атлас"
        ));
        app.request_close_tab(&ctx, demo_id);
        let dialog = app.confirm.clone().expect("dirty tab must ask");
        assert_eq!(dialog.action, ConfirmAction::CloseTab(demo_id));
        assert_eq!(dialog.save_label.as_deref(), Some("Сохранить…"));
        assert_eq!(app.tabs.len(), 1);
        assert!(app.tabs.get(demo_id).expect("demo tab").dirty());

        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        assert!(app.confirm.is_none());
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        assert_eq!(app.save_dialog.title, "Закрываемый атлас");
        assert_eq!(app.save_dialog.mode, SaveMode::NewFile);
        assert_eq!(
            app.pending_after_save,
            Some(ConfirmAction::CloseTab(demo_id))
        );
        assert!(app.tabs.get(demo_id).is_some());
        assert!(!app.exit_requested);

        let bad_target = SaveTarget {
            path: dir.path().join("missing").join("closed.gridmap"),
            mode: SaveMode::NewFile,
            name: "closed.gridmap".to_owned(),
            format: FileFormat::V2Cbor,
        };
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: demo_id,
                target: bad_target,
                title: "Закрываемый атлас".to_owned(),
            },
        );
        assert!(app.save_dialog.open);
        assert!(
            app.save_dialog
                .error
                .as_deref()
                .is_some_and(|message| message.starts_with("Не удалось сохранить атлас:"))
        );
        assert!(!app.save_dialog.overwrite_pending);
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        assert!(
            app.tabs.get(demo_id).is_some(),
            "failed save must not close the tab"
        );
        assert!(app.tabs.get(demo_id).expect("demo tab").dirty());
        assert_eq!(app.tabs.get(demo_id).expect("demo tab").current_path, None);
        assert_eq!(
            app.pending_after_save,
            Some(ConfirmAction::CloseTab(demo_id))
        );
        assert!(app.toasts.is_empty());
        assert!(app.error.is_none());

        let good_target = SaveTarget {
            path: dir.path().join("closed.gridmap"),
            mode: SaveMode::NewFile,
            name: "closed.gridmap".to_owned(),
            format: FileFormat::V2Cbor,
        };
        let saved_path = good_target.path.clone();
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: demo_id,
                target: good_target,
                title: "Закрываемый атлас".to_owned(),
            },
        );
        assert!(!app.save_dialog.open);
        assert_eq!(app.save_dialog.error, None);
        assert!(app.pending_after_save.is_none());
        assert!(app.tabs.get(demo_id).is_none());
        assert!(app.tabs.is_empty());
        assert_eq!(app.tabs.active_id(), None);
        assert!(!app.exit_requested);
        assert_eq!(window_title(&app.tabs), "GridMapHelper");
        assert!(saved_path.is_file());
        let loaded = read_project_file(&saved_path).expect("saved atlas must load");
        assert_eq!(loaded.project.title, "Закрываемый атлас");
        assert_eq!(loaded.project.locations.len(), 3);
        assert!(app.recent_folders.contains(&dir.path().to_path_buf()));
        let messages: Vec<&str> = app
            .toasts
            .iter()
            .map(|toast| toast.message.as_str())
            .collect();
        assert!(messages.contains(&"Атлас сохранён: closed.gridmap"));
        assert!(messages.contains(&"Вкладка закрыта"));
    }

    #[test]
    fn task11_close_dirty_background_tab_with_save_activates_it_first() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        app.new_tab();
        let dirty_id = app.tabs.active_id().expect("second tab");
        assert_ne!(dirty_id, demo_id);
        assert!(set_project_title(
            app.tabs.get_mut(dirty_id).expect("second tab"),
            "Фоновая вкладка"
        ));
        assert!(app.tabs.activate(demo_id));
        app.request_close_tab(&ctx, dirty_id);
        let dialog = app.confirm.clone().expect("dirty background tab must ask");
        assert_eq!(dialog.action, ConfirmAction::CloseTab(dirty_id));
        assert!(dialog.title.contains("Фоновая вкладка"));
        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        assert!(app.confirm.is_none());
        assert_eq!(
            app.tabs.active_id(),
            Some(dirty_id),
            "saving a background tab activates it"
        );
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(dirty_id));
        assert_eq!(app.save_dialog.title, "Фоновая вкладка");
        assert_eq!(
            app.pending_after_save,
            Some(ConfirmAction::CloseTab(dirty_id))
        );

        let target = SaveTarget {
            path: dir.path().join("background.gridmap"),
            mode: SaveMode::NewFile,
            name: "background.gridmap".to_owned(),
            format: FileFormat::V2Cbor,
        };
        let saved_path = target.path.clone();
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: dirty_id,
                target,
                title: "Фоновая вкладка".to_owned(),
            },
        );
        assert!(saved_path.is_file());
        assert!(app.tabs.get(dirty_id).is_none());
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs.active_id(), Some(demo_id));
        assert_eq!(
            app.tabs.active().expect("demo tab").project.title,
            DEMO_TITLE
        );
        assert!(!app.save_dialog.open);
        assert!(app.pending_after_save.is_none());
        assert!(!app.exit_requested);
    }

    // ------------------------------------------------------------------
    // Выход из приложения
    // ------------------------------------------------------------------

    #[test]
    fn task11_request_exit_without_dirty_tabs_marks_exit_and_clears_state() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        app.encoding.insert(
            demo_id,
            EncodingProgress {
                completed: 1,
                total: 2,
            },
        );
        app.request_exit(&ctx);
        assert!(app.exit_requested);
        assert!(app.confirm.is_none());
        assert!(app.encoding.is_empty());
        assert!(!app.save_dialog.open);
        assert_eq!(app.tabs.len(), 1);
        app.request_exit(&ctx);
        assert!(app.exit_requested);
        assert!(app.confirm.is_none());
        assert_eq!(app.tabs.len(), 1);
        assert!(app.error.is_none());
    }

    #[test]
    fn task11_request_exit_lists_dirty_tabs_active_first_and_cancel_keeps_state() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Первый"
        ));
        app.new_tab();
        let second_id = app.tabs.active_id().expect("second tab");
        assert_ne!(second_id, demo_id);
        assert!(set_project_title(
            app.tabs.get_mut(second_id).expect("second tab"),
            "Второй"
        ));

        app.request_exit(&ctx);
        let dialog = app
            .confirm
            .clone()
            .expect("dirty tabs must request confirmation");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Второй".to_owned(), "Первый".to_owned()],
            }
        );
        assert_eq!(dialog.title, "Закрыть окно с несохранёнными изменениями?");
        assert_eq!(dialog.save_label.as_deref(), Some("Сохранить активную…"));
        assert_eq!(dialog.confirm_label, "Закрыть без сохранения");
        assert_eq!(dialog.cancel_label, "Отмена");
        let second_pos = dialog
            .message
            .find("Второй")
            .expect("message must list the active tab");
        let first_pos = dialog
            .message
            .find("Первый")
            .expect("message must list the other dirty tab");
        assert!(
            second_pos < first_pos,
            "active dirty tab must be listed first"
        );
        assert!(!app.exit_requested);
        assert_eq!(app.tabs.len(), 2);

        app.resolve_confirm(&ctx, ConfirmChoice::Cancel);
        assert!(app.confirm.is_none());
        assert!(!app.exit_requested);
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.tabs.active_id(), Some(second_id));

        // Activating another dirty tab changes the order in the dialog.
        assert!(app.tabs.activate(demo_id));
        app.request_exit(&ctx);
        let dialog = app.confirm.clone().expect("dirty tabs must ask again");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Первый".to_owned(), "Второй".to_owned()],
            }
        );
        assert!(!app.exit_requested);
    }

    #[test]
    fn task11_request_exit_confirm_closes_without_saving_and_blocks_reentry() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Несохранённый"
        ));
        app.request_exit(&ctx);
        let dialog = app.confirm.clone().expect("dirty tab must ask");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Несохранённый".to_owned()],
            }
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").saved_snapshot,
            None
        );
        app.resolve_confirm(&ctx, ConfirmChoice::Confirm);
        assert!(app.confirm.is_none());
        assert!(app.exit_requested);
        assert_eq!(app.tabs.len(), 1);
        assert!(app.tabs.get(demo_id).expect("demo tab").dirty());
        // A second exit request while exiting is a no-op.
        app.request_exit(&ctx);
        assert!(app.exit_requested);
        assert!(app.confirm.is_none());
    }

    #[test]
    fn task11_request_exit_save_active_then_exit_after_success_and_error_keeps_dialog() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Перед выходом"
        ));
        app.request_exit(&ctx);
        assert!(app.confirm.is_some());
        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        assert!(app.confirm.is_none());
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        assert_eq!(app.save_dialog.title, "Перед выходом");
        assert_eq!(app.save_dialog.mode, SaveMode::NewFile);
        assert_eq!(app.tabs.active_id(), Some(demo_id));
        assert_eq!(
            app.pending_after_save,
            Some(ConfirmAction::CloseWindow {
                dirty_titles: vec!["Перед выходом".to_owned()],
            })
        );
        assert!(!app.exit_requested);

        let bad_target = SaveTarget {
            path: dir.path().join("no-such").join("before-exit.gridmap"),
            mode: SaveMode::NewFile,
            name: "before-exit.gridmap".to_owned(),
            format: FileFormat::V2Cbor,
        };
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: demo_id,
                target: bad_target,
                title: "Перед выходом".to_owned(),
            },
        );
        assert!(!app.exit_requested);
        assert!(app.save_dialog.open);
        assert!(app.save_dialog.error.is_some());
        assert!(app.pending_after_save.is_some());
        assert!(app.tabs.get(demo_id).expect("demo tab").dirty());

        let good_target = SaveTarget {
            path: dir.path().join("before-exit.gridmap"),
            mode: SaveMode::NewFile,
            name: "before-exit.gridmap".to_owned(),
            format: FileFormat::V2Cbor,
        };
        let saved_path = good_target.path.clone();
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: demo_id,
                target: good_target,
                title: "Перед выходом".to_owned(),
            },
        );
        assert!(app.exit_requested);
        assert!(!app.save_dialog.open);
        assert_eq!(app.save_dialog.error, None);
        assert!(app.pending_after_save.is_none());
        assert_eq!(app.tabs.len(), 1, "exit does not remove tabs from the set");
        assert!(saved_path.is_file());
        let loaded = read_project_file(&saved_path).expect("saved atlas must load");
        assert_eq!(loaded.project.title, "Перед выходом");
        assert_eq!(loaded.project.locations.len(), 3);
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Атлас сохранён: before-exit.gridmap"))
        );
        assert!(app.encoding.is_empty());
    }

    #[test]
    fn task11_request_exit_save_switches_from_clean_active_to_first_dirty_tab() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Грязный демо"
        ));
        app.new_tab();
        let clean_id = app.tabs.active_id().expect("clean tab");
        assert_ne!(clean_id, demo_id);
        assert!(!app.tabs.get(clean_id).expect("clean tab").dirty());
        app.request_exit(&ctx);
        let dialog = app.confirm.clone().expect("dirty tab must ask");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Грязный демо".to_owned()],
            }
        );
        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        assert_eq!(
            app.tabs.active_id(),
            Some(demo_id),
            "save must switch to the first dirty tab"
        );
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        assert_eq!(app.save_dialog.title, "Грязный демо");
        assert_eq!(
            app.pending_after_save,
            Some(ConfirmAction::CloseWindow {
                dirty_titles: vec!["Грязный демо".to_owned()],
            })
        );

        let target = SaveTarget {
            path: dir.path().join("dirty-demo.gridmap"),
            mode: SaveMode::NewFile,
            name: "dirty-demo.gridmap".to_owned(),
            format: FileFormat::V2Cbor,
        };
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: demo_id,
                target,
                title: "Грязный демо".to_owned(),
            },
        );
        assert!(app.exit_requested);
        assert!(!app.save_dialog.open);
        assert!(app.pending_after_save.is_none());
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.tabs.active_id(), Some(demo_id));
    }

    // ------------------------------------------------------------------
    // Открытие файлов
    // ------------------------------------------------------------------

    #[test]
    fn task11_open_project_from_path_adds_tab_restores_state_and_activates_existing() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let first_path = task11_write_project(dir.path(), "first.gridmap", "Первый атлас");
        let second_path = task11_write_project(dir.path(), "second.gridmap", "Второй атлас");
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let first_id = app
            .open_project_from_path(&ctx, first_path.clone())
            .expect("valid project must open");
        assert_ne!(first_id, demo_id);
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.tabs.active_id(), Some(first_id));
        let expected_viewport = Viewport {
            x: 111.0,
            y: 222.0,
            zoom: 1.25,
        };
        {
            let tab = app.tabs.get(first_id).expect("opened tab");
            assert_eq!(tab.project.title, "Первый атлас");
            assert_eq!(tab.project.locations.len(), 1);
            assert_eq!(tab.project.locations[0].title, "Локация Task 11");
            assert!(tab.project.paths.is_empty());
            assert!(tab.project.notes.is_empty());
            assert_eq!(tab.current_path, Some(first_path.clone()));
            assert_eq!(
                tab.format,
                FileFormat::V1Json,
                "a legacy JSON file must open as a v1 tab"
            );
            assert_eq!(tab.saved_snapshot, Some(tab.project.clone()));
            assert_eq!(tab.save_state(), SaveState::Saved);
            assert!(!tab.dirty());
            assert_eq!(status_text(tab), "Сохранено");
            assert_eq!(tab.assets.len(), 1);
            assert_eq!(tab.camera, Camera::from_viewport(&expected_viewport));
            assert_eq!(tab.history.undo_len(), 0);
        }
        assert_eq!(window_title(&app.tabs), "Первый атлас — GridMapHelper");
        assert!(app.error.is_none());
        let all_toast_texts: Vec<&str> = app
            .toasts
            .iter()
            .map(|toast| toast.message.as_str())
            .collect();
        assert!(all_toast_texts.contains(&"Атлас «Первый атлас» открыт"));
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((
                ToastKind::Info,
                "Атлас открыт в формате v1 (JSON). Перевести его в формат CBOR можно через меню «Файл» — «Перевести в формат CBOR…»."
            )),
            "opening a v1 file must show the conversion suggestion toast"
        );

        let second_id = app
            .open_project_from_path(&ctx, second_path.clone())
            .expect("second project must open");
        assert_ne!(second_id, first_id);
        assert_eq!(app.tabs.len(), 3);
        assert_eq!(app.tabs.active_id(), Some(second_id));

        // Reopening the first file activates the existing tab instead of adding one.
        let reopened = app
            .open_project_from_path(&ctx, first_path.clone())
            .expect("existing tab must be activated");
        assert_eq!(reopened, first_id);
        assert_eq!(app.tabs.len(), 3);
        assert_eq!(app.tabs.active_id(), Some(first_id));
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Info, "Вкладка уже открыта"))
        );

        // An equivalent path with a "." segment resolves to the same open tab.
        let detour = dir.path().join(".").join("first.gridmap");
        let reopened_detour = app
            .open_project_from_path(&ctx, detour)
            .expect("canonical path must match the open tab");
        assert_eq!(reopened_detour, first_id);
        assert_eq!(app.tabs.len(), 3);
        assert_eq!(app.tabs.active_id(), Some(first_id));
        assert_eq!(
            app.tabs.get(first_id).expect("opened tab").current_path,
            Some(first_path)
        );
    }

    #[test]
    fn task11_open_project_from_path_errors_leave_tabs_unchanged() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Грязный демо"
        ));
        let titles_before: Vec<String> = app
            .tabs
            .tabs()
            .iter()
            .map(|tab| tab.display_title().to_owned())
            .collect();
        let projects_before: Vec<Project> = app
            .tabs
            .tabs()
            .iter()
            .map(|tab| tab.project.clone())
            .collect();
        let active_before = app.tabs.active_id();

        let missing = dir.path().join("missing.gridmap");
        let error = app
            .open_project_from_path(&ctx, missing.clone())
            .expect_err("missing file must fail");
        assert!(error.contains("Не удалось открыть атлас"));
        assert!(error.contains("missing.gridmap"));
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs.active_id(), active_before);
        assert_eq!(
            app.tabs
                .tabs()
                .iter()
                .map(|tab| tab.display_title().to_owned())
                .collect::<Vec<_>>(),
            titles_before
        );
        assert_eq!(
            app.tabs
                .tabs()
                .iter()
                .map(|tab| tab.project.clone())
                .collect::<Vec<_>>(),
            projects_before
        );
        let dialog = app
            .error
            .as_ref()
            .expect("open failure must set the error dialog");
        assert_eq!(dialog.title, "Не удалось открыть атлас");
        assert!(dialog.message.contains("Открытые вкладки не изменены"));
        assert!(
            dialog
                .details
                .as_deref()
                .is_some_and(|details| details.contains("missing.gridmap"))
        );
        assert!(app.toasts.is_empty());

        app.error = None;
        let corrupt = dir.path().join("corrupt.gridmap");
        std::fs::write(&corrupt, "{ not valid json").expect("corrupt file must be written");
        let error = app
            .open_project_from_path(&ctx, corrupt)
            .expect_err("corrupt file must fail");
        assert!(error.contains("Не удалось открыть атлас"));
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs.active_id(), active_before);
        assert!(app.tabs.get(demo_id).expect("demo tab").dirty());
        let dialog = app
            .error
            .as_ref()
            .expect("corrupt file must set the error dialog");
        assert_eq!(dialog.title, "Не удалось открыть атлас");
        assert!(dialog.details.is_some());
        assert!(app.toasts.is_empty());
    }

    // ------------------------------------------------------------------
    // Окно сохранения и handle_save_action
    // ------------------------------------------------------------------

    #[test]
    fn task11_open_save_dialog_prefills_title_mode_folder_and_progress() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Атлас Мастера"
        ));
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        assert_eq!(app.save_dialog.title, "Атлас Мастера");
        assert_eq!(app.save_dialog.mode, SaveMode::NewFile);
        assert_eq!(app.save_dialog.folder, None);
        assert_eq!(app.save_dialog.file_name, "atlas-mastera");
        assert!(!app.save_dialog.name_edited);
        assert!(!app.save_dialog.overwrite_pending);
        assert_eq!(app.save_dialog.error, None);
        assert_eq!(
            (
                app.save_dialog.encoding_completed,
                app.save_dialog.encoding_total
            ),
            (0, 0)
        );
        assert!(app.save_dialog.recent_folders.is_empty());
        // Encoding progress and recent folders are passed into the dialog.
        app.recent_folders = vec![dir.path().join("missing-recent"), dir.path().to_path_buf()];
        app.encoding.insert(
            demo_id,
            EncodingProgress {
                completed: 1,
                total: 3,
            },
        );
        app.tabs
            .get_mut(demo_id)
            .expect("demo tab")
            .assets
            .values_mut()
            .next()
            .expect("demo asset")
            .status = AssetStatus::Encoding;
        app.open_save_dialog();
        assert_eq!(
            app.save_dialog.folder.as_deref(),
            Some(dir.path()),
            "non-existent recent folders are skipped"
        );
        assert_eq!(
            (
                app.save_dialog.encoding_completed,
                app.save_dialog.encoding_total
            ),
            (1, 3)
        );
        assert_eq!(app.save_dialog.recent_folders, app.recent_folders);
        assert_eq!(app.ui.encoding, None);
        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        assert!(!app.save_dialog.open);
    }

    #[test]
    fn task11_handle_save_action_success_updates_tab_history_recent_and_toast() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Исходное имя"
        ));
        app.recent_folders = vec![dir.path().to_path_buf()];
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        assert_eq!(app.save_dialog.title, "Исходное имя");
        assert_eq!(app.save_dialog.mode, SaveMode::NewFile);
        assert_eq!(app.save_dialog.folder.as_deref(), Some(dir.path()));
        assert_eq!(app.save_dialog.file_name, "ishodnoe-imya");
        assert_eq!(
            app.save_dialog.recent_folders,
            vec![dir.path().to_path_buf()]
        );
        let target = plan_save(&app.save_dialog, app.tabs.active().expect("demo tab"))
            .expect("valid save plan");
        assert_eq!(target.path, dir.path().join("ishodnoe-imya.gridmap"));
        let saved_path = target.path.clone();
        // The dialog title is applied to the project only when saving succeeds.
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: demo_id,
                target,
                title: "Новое имя атласа".to_owned(),
            },
        );
        assert!(!app.save_dialog.open);
        assert_eq!(app.save_dialog.error, None);
        assert!(app.pending_after_save.is_none());
        assert!(app.error.is_none());
        assert!(!app.exit_requested);

        let camera = app.tabs.get(demo_id).expect("demo tab").camera;
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project.title, "Новое имя атласа");
            assert_eq!(tab.current_path, Some(saved_path.clone()));
            assert_eq!(tab.saved_snapshot, Some(tab.project.clone()));
            assert_eq!(tab.save_state(), SaveState::Saved);
            assert!(!tab.dirty());
            assert_eq!(status_text(tab), "Сохранено");
            assert_eq!(tab.history.undo_len(), 2);
        }
        assert_eq!(window_title(&app.tabs), "Новое имя атласа — GridMapHelper");
        let loaded = read_project_file(&saved_path).expect("saved file must load");
        assert_eq!(
            loaded.project,
            app.tabs.get(demo_id).expect("demo tab").project
        );
        assert_eq!(loaded.viewport, Some(camera.to_viewport()));
        assert_eq!(loaded.assets.len(), 3);
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Атлас сохранён: ishodnoe-imya.gridmap"))
        );
        assert_eq!(app.recent_folders.first(), Some(&dir.path().to_path_buf()));

        // Undo reverts the title rename and makes the saved tab dirty; redo returns to Saved.
        app.undo_active();
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project.title, "Исходное имя");
            assert_eq!(tab.save_state(), SaveState::Dirty);
            assert!(tab.dirty());
            assert_eq!(status_text(tab), "Есть несохранённые изменения");
        }
        assert_eq!(window_title(&app.tabs), "Исходное имя • — GridMapHelper");
        app.redo_active();
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project.title, "Новое имя атласа");
            assert_eq!(tab.save_state(), SaveState::Saved);
            assert!(!tab.dirty());
        }

        // A second open now defaults to Current mode with the saved folder pre-filled.
        app.open_save_dialog();
        assert_eq!(app.save_dialog.mode, SaveMode::Current);
        assert_eq!(app.save_dialog.folder.as_deref(), Some(dir.path()));
        assert!(app.save_dialog.open);
        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        assert!(!app.save_dialog.open);
    }

    #[test]
    fn task11_handle_save_action_write_error_keeps_dialog_and_tab() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Черновик с ошибкой"
        ));
        app.open_save_dialog();
        app.save_dialog.folder = Some(dir.path().to_path_buf());
        app.save_dialog.file_name = "atlas".to_owned();
        let project_before = app.tabs.get(demo_id).expect("demo tab").project.clone();
        let camera_before = app.tabs.get(demo_id).expect("demo tab").camera;
        let target = SaveTarget {
            path: dir.path().join("no-such").join("atlas.gridmap"),
            mode: SaveMode::NewFile,
            name: "atlas.gridmap".to_owned(),
            format: FileFormat::V2Cbor,
        };
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: demo_id,
                target,
                title: "Другое имя".to_owned(),
            },
        );
        assert!(app.save_dialog.open);
        assert!(!app.save_dialog.overwrite_pending);
        let error = app.save_dialog.error.clone().expect("inline save error");
        assert!(
            error.starts_with("Не удалось сохранить атлас:"),
            "unexpected error: {error}"
        );
        assert_eq!(app.pending_after_save, None);
        assert!(app.toasts.is_empty());
        assert!(app.error.is_none());
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project, project_before);
            assert_eq!(tab.current_path, None);
            assert_eq!(tab.saved_snapshot, None);
            assert_eq!(tab.camera, camera_before);
            assert_eq!(tab.save_state(), SaveState::Draft);
            assert!(tab.dirty());
            assert_eq!(tab.history.undo_len(), 1);
        }
        assert!(!dir.path().join("no-such").exists());
        assert!(!dir.path().join("atlas.gridmap").exists());
    }

    #[test]
    fn task11_handle_save_action_cancel_and_none_do_not_touch_project() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Черновик для отмены"
        ));
        let project_before = app.tabs.get(demo_id).expect("demo tab").project.clone();
        app.recent_folders = vec![dir.path().to_path_buf()];
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        app.save_dialog.file_name = "cancelled".to_owned();
        app.save_dialog.overwrite_pending = true;
        app.save_dialog.error = Some("старая ошибка".to_owned());
        app.save_dialog.name_edited = true;
        app.pending_after_save = Some(ConfirmAction::CloseTab(demo_id));
        app.handle_save_action(&ctx, SaveDialogAction::None);
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.error.as_deref(), Some("старая ошибка"));
        assert!(app.save_dialog.overwrite_pending);
        assert_eq!(
            app.pending_after_save,
            Some(ConfirmAction::CloseTab(demo_id))
        );
        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        assert!(!app.save_dialog.open);
        assert_eq!(app.save_dialog.error, None);
        assert!(!app.save_dialog.overwrite_pending);
        assert!(!app.save_dialog.name_edited);
        assert!(app.pending_after_save.is_none());
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project, project_before);
            assert_eq!(tab.current_path, None);
            assert_eq!(tab.saved_snapshot, None);
            assert!(tab.dirty());
        }
        assert!(!dir.path().join("cancelled.gridmap").exists());
        assert!(app.recent_folders.contains(&dir.path().to_path_buf()));
    }

    // ------------------------------------------------------------------
    // Импорт изображений
    // ------------------------------------------------------------------

    #[test]
    fn task11_import_png_adds_location_asset_history_and_completes_avif_encoding() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let project_before = app.tabs.get(demo_id).expect("demo tab").project.clone();
        let camera_before = app.tabs.get(demo_id).expect("demo tab").camera;
        let world_center = camera_before.screen_to_world([550.0, 350.0]);
        // last_viewport is 1100x700, three demo locations → cascade (3 % 6) * 28.
        let expected_x = world_center[0] - 170.0 + 84.0;
        let expected_y = world_center[1] - 170.0 + 84.0;
        let bytes = task11_png_bytes();
        let data_url = encode_data_url("image/png", &bytes);
        let asset_id = asset_id_for_bytes(&bytes);

        let location_id = app
            .import_image_bytes(&bytes, "Новая карта")
            .expect("PNG import must succeed");
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project.locations.len(), 4);
            let location = tab.project.locations.last().expect("new location");
            assert_eq!(location.id, location_id);
            assert_eq!(location.title, "Новая карта");
            assert_eq!(location.image, asset_id);
            assert_eq!(location.description, "");
            assert!(location.anchors.is_empty());
            assert_eq!(location.z_index, 0);
            assert_eq!(location.group_id, None);
            task11_assert_close(location.width, 340.0);
            task11_assert_close(location.aspect, 1.0);
            task11_assert_close(location.x, expected_x);
            task11_assert_close(location.y, expected_y);
            assert_eq!(tab.selection, Selection::Location(location_id.clone()));
            assert_eq!(tab.history.undo_len(), 1);
            assert_eq!(tab.history.redo_len(), 0);
            assert_eq!(tab.assets.len(), 4);
            let asset = tab.assets.get(&asset_id).expect("imported asset");
            assert_eq!(asset.id, asset_id);
            assert_eq!(asset.content_hash, content_hash(&bytes));
            assert_eq!(asset.original_data_url, data_url);
            assert_eq!(asset.avif_data_url, None);
            assert_eq!((asset.width, asset.height), (4, 4));
            assert_eq!(asset.thumbnail, None);
            assert_eq!(asset.status, AssetStatus::Encoding);
        }
        assert_eq!(app.active_encoding(), Some((0, 1)));
        assert_eq!(
            app.encoding.get(&demo_id),
            Some(&EncodingProgress {
                completed: 0,
                total: 1,
            })
        );

        assert!(
            app.worker_pool.wait_idle(Duration::from_secs(30)),
            "AVIF encoding must finish"
        );
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            let encoded = tab.assets.get(&asset_id).expect("encoded asset");
            assert_eq!(encoded.status, AssetStatus::Ready);
            let avif_url = encoded
                .avif_data_url
                .as_deref()
                .expect("AVIF data URL must be set");
            assert!(avif_url.starts_with("data:image/avif;base64,"));
            let thumbnail = encoded
                .thumbnail
                .as_ref()
                .expect("thumbnail must be produced");
            assert_eq!((thumbnail.width, thumbnail.height), (4, 4));
            assert_eq!(encoded.original_data_url, data_url);
        }
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.encoding.get(&demo_id), None);
        assert!(app.toasts.is_empty(), "successful encoding pushes no toast");

        // Undo removes the location but keeps the asset for redo while the tab is open.
        app.undo_active();
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project, project_before);
            assert_eq!(tab.history.undo_len(), 0);
            assert_eq!(tab.history.redo_len(), 1);
            let kept = tab
                .assets
                .get(&asset_id)
                .expect("asset stays in the store after undo");
            assert_eq!(kept.status, AssetStatus::Ready);
        }
        app.redo_active();
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project.locations.len(), 4);
            assert!(
                tab.project
                    .locations
                    .iter()
                    .any(|location| location.id == location_id)
            );
            assert_eq!(tab.history.undo_len(), 1);
            assert_eq!(tab.history.redo_len(), 0);
        }
    }

    #[test]
    fn task11_import_image_bytes_rejects_empty_oversized_and_corrupt_without_changes() {
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let project_before = app.tabs.get(demo_id).expect("demo tab").project.clone();

        let error = app
            .import_image_bytes(&[], "Пусто")
            .expect_err("empty bytes must be rejected");
        assert_eq!(error, "файл пуст");

        let huge = vec![0u8; MAX_IMAGE_BYTES + 1];
        let error = app
            .import_image_bytes(&huge, "Гигант")
            .expect_err("oversized bytes must be rejected");
        drop(huge);
        assert!(error.contains("превышает лимит"));
        assert!(error.contains(&MAX_IMAGE_BYTES.to_string()));

        let error = app
            .import_image_bytes(b"not an image", "Мусор")
            .expect_err("unknown format must be rejected");
        assert!(error.contains("неподдерживаемый формат"));

        let mut truncated = task11_png_bytes();
        truncated.truncate(24);
        let error = app
            .import_image_bytes(&truncated, "Битый PNG")
            .expect_err("corrupt PNG must be rejected");
        assert!(error.contains("не удалось декодировать изображение"));

        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project, project_before);
            assert_eq!(tab.assets.len(), 3);
            assert_eq!(tab.history.undo_len(), 0);
            assert_eq!(tab.history.redo_len(), 0);
        }
        assert!(app.toasts.is_empty());
        assert!(app.error.is_none());
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.worker_pool.active_jobs(), 0);

        // No open tab is also an error, not a panic.
        assert!(app.tabs.force_close_tab(demo_id));
        assert!(app.tabs.is_empty());
        let error = app
            .import_image_bytes(&task11_png_bytes(), "Без вкладки")
            .expect_err("import without a tab must fail");
        assert_eq!(error, "нет открытой вкладки");
        assert!(app.toasts.is_empty());
    }

    #[test]
    fn task11_import_image_bytes_deduplicates_bytes_and_uses_default_title() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let bytes = task11_png_bytes();
        let asset_id = asset_id_for_bytes(&bytes);
        let first_id = app
            .import_image_bytes(&bytes, "Первая карта")
            .expect("first import must succeed");
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);

        let second_id = app
            .import_image_bytes(&bytes, "   ")
            .expect("duplicate import must reuse the existing asset");
        assert_ne!(first_id, second_id);
        let tab = app.tabs.get(demo_id).expect("demo tab");
        assert_eq!(tab.project.locations.len(), 5);
        let first = tab
            .project
            .locations
            .iter()
            .find(|location| location.id == first_id)
            .expect("first location");
        let second = tab
            .project
            .locations
            .iter()
            .find(|location| location.id == second_id)
            .expect("second location");
        assert_eq!(first.title, "Первая карта");
        assert_eq!(second.title, "Новая локация");
        assert_eq!(first.image, asset_id);
        assert_eq!(second.image, asset_id);
        assert_eq!(
            tab.assets.len(),
            4,
            "identical bytes must not create a second asset"
        );
        assert_eq!(tab.history.undo_len(), 2);
        let asset = tab.assets.get(&asset_id).expect("deduplicated asset");
        assert_eq!(asset.status, AssetStatus::Ready);
        assert!(asset.avif_data_url.is_some());
        assert_eq!(app.worker_pool.active_jobs(), 0);
        assert_eq!(app.active_encoding(), None);
        assert!(app.toasts.is_empty());
    }

    #[test]
    fn task11_import_image_bytes_at_location_limit_rolls_back_asset() {
        let mut app = GridMapApp::new_headless_with_demo();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let project = Project {
            title: "Лимит локаций".to_owned(),
            locations: (0..MAX_LOCATIONS)
                .map(|index| Location {
                    id: LocationId::from(format!("loc-limit-{index}")),
                    title: format!("Локация {index}"),
                    description: String::new(),
                    image: AssetId::from("asset-limit"),
                    x: 0.0,
                    y: 0.0,
                    width: 100.0,
                    aspect: 1.0,
                    anchors: Vec::new(),
                    z_index: 0,
                    group_id: None,
                    hidden: false,
                    locked: false,
                })
                .collect(),
            paths: Vec::new(),
            notes: Vec::new(),
            groups: Vec::new(),
        };
        *app.tabs.active_mut().expect("demo tab") = AtlasTab::with_project(tab_id, project);

        let error = app
            .import_image_bytes(&task11_png_bytes(), "Сверх лимита")
            .expect_err("location limit must reject the import");
        assert!(error.contains("Достигнут лимит локаций"));
        assert!(error.contains(&MAX_LOCATIONS.to_string()));
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(tab.project.locations.len(), MAX_LOCATIONS);
            assert!(
                tab.assets.is_empty(),
                "unused asset must be rolled back on limit failure"
            );
            assert_eq!(tab.history.undo_len(), 0);
        }
        assert!(app.toasts.is_empty());
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.worker_pool.active_jobs(), 0);
    }

    // ------------------------------------------------------------------
    // poll_worker_events
    // ------------------------------------------------------------------

    #[test]
    fn task11_poll_worker_events_applies_to_owning_tab_not_active_tab() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let first_id = app.tabs.active_id().expect("demo tab");
        let bytes = task11_png_bytes();
        let data_url = encode_data_url("image/png", &bytes);
        let asset_id = {
            let tab = app.tabs.active_mut().expect("demo tab");
            insert_image_from_bytes(&mut tab.assets, &data_url, &bytes).expect("PNG must decode")
        };
        let token = {
            let tab = app.tabs.active_mut().expect("demo tab");
            app.worker_pool
                .enqueue_encode_asset(
                    first_id,
                    &asset_id,
                    &mut tab.assets,
                    app.settings.avif_quality_f32(),
                )
                .expect("pending asset must be enqueued")
        };
        assert_eq!(token.tab_id, first_id);
        assert_eq!(
            app.tabs
                .active()
                .expect("demo tab")
                .assets
                .get(&asset_id)
                .expect("asset")
                .status,
            AssetStatus::Encoding
        );
        app.encoding.insert(
            first_id,
            EncodingProgress {
                completed: 0,
                total: 1,
            },
        );
        assert_eq!(app.active_encoding(), Some((0, 1)));

        app.new_tab();
        let second_id = app.tabs.active_id().expect("second tab");
        assert_ne!(first_id, second_id);
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let first = app.tabs.get(first_id).expect("first tab");
            let encoded = first.assets.get(&asset_id).expect("encoded asset");
            assert_eq!(encoded.status, AssetStatus::Ready);
            assert!(
                encoded
                    .avif_data_url
                    .as_deref()
                    .is_some_and(|url| url.starts_with("data:image/avif;base64,"))
            );
            assert!(encoded.thumbnail.is_some());
            let second = app.tabs.get(second_id).expect("second tab");
            assert!(second.assets.is_empty());
        }
        assert!(app.toasts.is_empty());
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.encoding.get(&first_id), None);
    }

    #[test]
    fn task11_poll_worker_events_marks_failed_asset_and_warns() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let (asset_id, original_url) = {
            let tab = app.tabs.active_mut().expect("demo tab");
            let (id, asset) = tab.assets.iter_mut().next().expect("demo asset");
            asset.status = AssetStatus::Encoding;
            asset.avif_data_url = None;
            (id.clone(), asset.original_data_url.clone())
        };
        let job = app.worker_pool.enqueue_encode(
            tab_id,
            asset_id.clone(),
            "data:image/png;base64,AAAA",
            app.settings.avif_quality_f32(),
        );
        assert_eq!(job.tab_id, tab_id);
        app.encoding.insert(
            tab_id,
            EncodingProgress {
                completed: 0,
                total: 1,
            },
        );
        assert_eq!(app.active_encoding(), Some((0, 1)));
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);

        let asset = app
            .tabs
            .get(tab_id)
            .expect("demo tab")
            .assets
            .get(&asset_id)
            .expect("asset");
        assert_eq!(asset.status, AssetStatus::Failed);
        assert_eq!(asset.avif_data_url, None);
        assert_eq!(asset.original_data_url, original_url);
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.encoding.get(&tab_id), None);
        let toast = app.toasts.last().expect("failed encode must show a toast");
        assert_eq!(toast.kind, ToastKind::Alert);
        assert!(
            toast
                .message
                .contains("Не удалось преобразовать изображение в AVIF")
        );
        assert!(toast.message.contains("исходный формат"));
        assert!(app.error.is_none());
    }

    #[test]
    fn task11_poll_worker_events_ignores_stale_generation_without_panic() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let bytes = task11_png_bytes();
        let data_url = encode_data_url("image/png", &bytes);
        let asset_id = {
            let tab = app.tabs.active_mut().expect("demo tab");
            insert_image_from_bytes(&mut tab.assets, &data_url, &bytes).expect("PNG must decode")
        };
        {
            let tab = app.tabs.active_mut().expect("demo tab");
            app.worker_pool
                .enqueue_encode_asset(
                    tab_id,
                    &asset_id,
                    &mut tab.assets,
                    app.settings.avif_quality_f32(),
                )
                .expect("pending asset must be enqueued");
        }
        let new_generation = app.worker_pool.cancel_tab(tab_id);
        assert!(!app.worker_pool.is_current(tab_id, new_generation - 1));
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let asset = app
                .tabs
                .get(tab_id)
                .expect("demo tab")
                .assets
                .get(&asset_id)
                .expect("asset");
            assert_eq!(
                asset.status,
                AssetStatus::Encoding,
                "stale result must not be applied"
            );
            assert_eq!(asset.avif_data_url, None);
        }
        assert!(app.toasts.is_empty());
        assert!(app.encoding.is_empty());
        assert_eq!(app.worker_pool.active_jobs(), 0);
        // Polling with no pending events is a safe no-op.
        app.poll_worker_events(&ctx);
        assert!(app.toasts.is_empty());
        assert!(app.encoding.is_empty());
    }

    // ------------------------------------------------------------------
    // handle_input_outcome и удаление из инспектора
    // ------------------------------------------------------------------

    #[test]
    fn task11_handle_input_outcome_sets_flags_toast_and_respects_open_modal() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        app.ui.inspector_open = false;
        let outcome = InputOutcome {
            reveal_inspector: true,
            toast: Some(Toast::info("Проверка тоста")),
            repaint: true,
            ..InputOutcome::default()
        };
        app.handle_input_outcome(&ctx, outcome);
        assert!(app.ui.inspector_open);
        assert!(!app.save_dialog.open);
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Info, "Проверка тоста"))
        );
        assert_eq!(app.toasts.len(), 1);
        app.handle_input_outcome(&ctx, InputOutcome::default());
        assert_eq!(app.toasts.len(), 1);

        // With a modal open, save/open/add-image requests are ignored (no rfd dialog opens).
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        app.save_dialog.error = Some("сохранённая ошибка".to_owned());
        app.handle_input_outcome(
            &ctx,
            InputOutcome {
                save_requested: true,
                open_requested: true,
                add_image_requested: true,
                ..InputOutcome::default()
            },
        );
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.error.as_deref(), Some("сохранённая ошибка"));
        assert_eq!(app.toasts.len(), 1);

        // Without a modal, save_requested opens the save dialog.
        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        assert!(!app.save_dialog.open);
        app.handle_input_outcome(
            &ctx,
            InputOutcome {
                save_requested: true,
                ..InputOutcome::default()
            },
        );
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.error, None);
        assert_eq!(app.save_dialog.tab_id, app.tabs.active_id());

        // An open error modal also blocks open/add-image requests.
        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        app.error = Some(ErrorDialog::new("Ошибка", "Текст ошибки"));
        app.handle_input_outcome(
            &ctx,
            InputOutcome {
                open_requested: true,
                add_image_requested: true,
                ..InputOutcome::default()
            },
        );
        assert!(!app.save_dialog.open);
        assert!(app.error.is_some());
        assert_eq!(app.tabs.len(), 1);
    }

    #[test]
    fn task11_request_inspector_delete_location_and_anchor_use_confirmation_then_apply() {
        let mut tab = super::tab();
        let mut state = CanvasState::new();
        let location_id = super::loc_id("loc-a");
        let before = tab.project.clone();
        let outcome = request_inspector_delete(
            &mut tab,
            &mut state,
            InspectorDeleteRequest::Location(location_id.clone()),
        );
        assert!(outcome.repaint);
        assert!(outcome.toast.is_none());
        assert_eq!(
            tab.project, before,
            "request must not delete before confirmation"
        );
        assert_eq!(tab.history.undo_len(), 0);
        let pending = state
            .pending_delete
            .clone()
            .expect("location deletion must ask for confirmation");
        assert_eq!(pending.action, DeleteAction::Location(location_id.clone()));
        assert_eq!(pending.title, "Удалить локацию «Старый перевал»?");
        assert_eq!(pending.confirm_label, "Удалить локацию");
        assert_eq!(pending.cancel_label, "Отмена");
        assert!(pending.message.contains("2 точки"));
        assert!(pending.message.contains("1 путь"));
        assert!(pending.message.contains("отменить"));

        let cancel = cancel_pending_delete(&mut state);
        assert!(cancel.repaint);
        assert!(state.pending_delete.is_none());
        assert_eq!(tab.project, before);
        assert_eq!(tab.history.undo_len(), 0);

        let again = request_inspector_delete(
            &mut tab,
            &mut state,
            InspectorDeleteRequest::Location(location_id.clone()),
        );
        assert!(again.repaint);
        assert!(state.pending_delete.is_some());
        let confirmed = confirm_pending_delete(&mut tab, &mut state);
        assert!(confirmed.repaint);
        assert_eq!(
            confirmed
                .toast
                .as_ref()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Локация удалена"))
        );
        assert!(state.pending_delete.is_none());
        assert!(
            tab.project
                .locations
                .iter()
                .all(|location| location.id != location_id)
        );
        assert_eq!(tab.project.locations.len(), 1);
        assert!(tab.project.paths.is_empty());
        assert_eq!(tab.history.undo_len(), 1);
        assert!(tab.undo());
        assert_eq!(tab.project.locations.len(), 2);
        assert_eq!(tab.project.paths.len(), 1);

        // Anchor with an attached path asks; anchor without paths deletes immediately.
        let mut tab = super::tab();
        let mut state = CanvasState::new();
        let anchor_id = super::pin("pin-a");
        let before = tab.project.clone();
        let outcome = request_inspector_delete(
            &mut tab,
            &mut state,
            InspectorDeleteRequest::Anchor(anchor_id.clone()),
        );
        assert!(outcome.repaint);
        assert_eq!(tab.project, before);
        let pending = state
            .pending_delete
            .clone()
            .expect("attached path requires confirmation");
        assert_eq!(pending.action, DeleteAction::Anchor(anchor_id.clone()));
        assert_eq!(pending.title, "Удалить точку привязки?");
        assert!(pending.message.contains("Северные ворота"));
        assert!(pending.message.contains("1 путь"));
        let confirmed = confirm_pending_delete(&mut tab, &mut state);
        assert!(confirmed.repaint);
        assert_eq!(
            confirmed.toast.as_ref().map(|toast| toast.message.as_str()),
            Some("Точка и связанные пути удалены")
        );
        assert!(
            tab.project
                .locations
                .iter()
                .flat_map(|location| location.anchors.iter())
                .all(|anchor| anchor.id != anchor_id)
        );
        assert!(tab.project.paths.is_empty());
        assert_eq!(tab.history.undo_len(), 1);

        let mut tab = super::tab();
        let mut state = CanvasState::new();
        let free_anchor = super::pin("pin-b");
        let outcome = request_inspector_delete(
            &mut tab,
            &mut state,
            InspectorDeleteRequest::Anchor(free_anchor.clone()),
        );
        assert!(outcome.repaint);
        assert!(state.pending_delete.is_none());
        assert_eq!(
            outcome
                .toast
                .as_ref()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Точка удалена"))
        );
        assert!(
            tab.project
                .locations
                .iter()
                .flat_map(|location| location.anchors.iter())
                .all(|anchor| anchor.id != free_anchor)
        );
        assert_eq!(tab.history.undo_len(), 1);
        assert_eq!(tab.project.paths.len(), 1, "unrelated path stays");

        // Deleting a location with an attached note detaches the note.
        let mut demo = demo_tab(TabId::new(7));
        let mut demo_state = CanvasState::new();
        let pass_id = LocationId::from(DEMO_PASS_ID);
        let outcome = request_inspector_delete(
            &mut demo,
            &mut demo_state,
            InspectorDeleteRequest::Location(pass_id.clone()),
        );
        assert!(outcome.repaint);
        assert!(demo_state.pending_delete.is_some());
        let confirmed = confirm_pending_delete(&mut demo, &mut demo_state);
        assert!(confirmed.repaint);
        assert!(
            demo.project
                .locations
                .iter()
                .all(|location| location.id != pass_id)
        );
        let rumor = demo
            .project
            .notes
            .iter()
            .find(|note| note.id.as_str() == DEMO_RUMOR_NOTE_ID)
            .expect("attached note must remain after deleting its location");
        assert!(rumor.attachment.is_none());
    }

    #[test]
    fn task11_request_inspector_delete_path_note_and_unknown_are_immediate_or_noops() {
        let mut tab = super::tab();
        let mut state = CanvasState::new();
        let path = super::path_id("way-1");
        let outcome =
            request_inspector_delete(&mut tab, &mut state, InspectorDeleteRequest::Path(path));
        assert!(outcome.repaint);
        assert!(state.pending_delete.is_none());
        assert_eq!(
            outcome
                .toast
                .as_ref()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Путь удалён"))
        );
        assert!(tab.project.paths.is_empty());
        assert_eq!(tab.history.undo_len(), 1);

        let mut tab = super::tab();
        let mut state = CanvasState::new();
        let note = super::note_id("note-1");
        let outcome =
            request_inspector_delete(&mut tab, &mut state, InspectorDeleteRequest::Note(note));
        assert!(outcome.repaint);
        assert!(state.pending_delete.is_none());
        assert_eq!(
            outcome
                .toast
                .as_ref()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Заметка удалена"))
        );
        assert_eq!(tab.project.notes.len(), 1);
        assert_eq!(tab.history.undo_len(), 1);

        let mut tab = super::tab();
        let mut state = CanvasState::new();
        let before = tab.project.clone();
        for request in [
            InspectorDeleteRequest::Location(super::loc_id("missing")),
            InspectorDeleteRequest::Anchor(super::pin("missing")),
            InspectorDeleteRequest::Path(super::path_id("missing")),
            InspectorDeleteRequest::Note(super::note_id("missing")),
        ] {
            let outcome = request_inspector_delete(&mut tab, &mut state, request);
            assert_eq!(outcome, InputOutcome::default());
            assert!(state.pending_delete.is_none());
        }
        assert_eq!(tab.project, before);
        assert_eq!(tab.history.undo_len(), 0);
    }

    // ------------------------------------------------------------------
    // Хелперы Task 11 (Q11-01..15): headless-кадры App::ui, события, форматы.
    // ------------------------------------------------------------------

    fn task11_screen_input(events: Vec<Event>) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0))),
            events,
            ..RawInput::default()
        }
    }

    fn task11_frame_ctx() -> Context {
        let ctx = Context::default();
        crate::theme::apply(&ctx);
        let mut output = ctx.run_ui(task11_screen_input(Vec::new()), |_ui| {});
        output.textures_delta.clear();
        ctx
    }

    fn task11_app_frame(
        ctx: &Context,
        app: &mut GridMapApp,
        input: RawInput,
    ) -> Vec<egui::epaint::ClippedShape> {
        let mut output = ctx.run_ui(input, |ui| {
            let mut frame = eframe::Frame::_new_kittest();
            eframe::App::ui(app, ui, &mut frame);
        });
        let shapes = std::mem::take(&mut output.shapes);
        output.textures_delta.clear();
        shapes
    }

    fn task11_run_in_ui<R>(
        ctx: &Context,
        input: RawInput,
        mut run: impl FnMut(&mut egui::Ui) -> R,
    ) -> R {
        let mut result = None;
        let mut output = ctx.run_ui(input, |ui| {
            result = Some(run(ui));
        });
        output.textures_delta.clear();
        result.expect("run_ui must invoke the closure exactly once")
    }

    fn task11_visit_shape(shape: &egui::Shape, visit: &mut impl FnMut(&egui::Shape)) {
        visit(shape);
        if let egui::Shape::Vec(children) = shape {
            for child in children {
                task11_visit_shape(child, visit);
            }
        }
    }

    fn task11_text_positions(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Pos2, Vec2)> {
        let mut out = Vec::new();
        for clipped in shapes {
            task11_visit_shape(&clipped.shape, &mut |shape| {
                if let egui::Shape::Text(text) = shape {
                    out.push((text.galley.text().to_owned(), text.pos, text.galley.size()));
                }
            });
        }
        out
    }

    fn task11_key_event(key: Key, pressed: bool, repeat: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat,
            modifiers,
        }
    }

    fn task11_key_press(key: Key, modifiers: Modifiers) -> Vec<Event> {
        vec![
            task11_key_event(key, true, false, modifiers),
            task11_key_event(key, false, false, modifiers),
        ]
    }

    fn task11_pointer_button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn task11_click_app_label(
        ctx: &Context,
        app: &mut GridMapApp,
        label: &str,
    ) -> Vec<egui::epaint::ClippedShape> {
        let _ = task11_app_frame(ctx, app, task11_screen_input(Vec::new()));
        let shapes = task11_app_frame(ctx, app, task11_screen_input(Vec::new()));
        let target = task11_text_positions(&shapes)
            .into_iter()
            .find(|(text, _, _)| text == label)
            .map(|(_, pos, size)| pos + size * 0.5)
            .unwrap_or_else(|| panic!("App frame must paint «{label}»"));
        let now = ctx.input(|input| input.time);
        let mut press = task11_screen_input(vec![
            Event::PointerMoved(target),
            task11_pointer_button(target, true),
        ]);
        press.time = Some(now + 1.0);
        let _ = task11_app_frame(ctx, app, press);
        let mut release = task11_screen_input(vec![task11_pointer_button(target, false)]);
        release.time = Some(now + 1.05);
        task11_app_frame(ctx, app, release)
    }

    fn task11_chrome_frame(
        ctx: &Context,
        tabs: &TabSet,
        state: &AppUiState,
        input: RawInput,
    ) -> (ChromeAction, Vec<egui::epaint::ClippedShape>) {
        let mut action = ChromeAction::None;
        let mut output = ctx.run_ui(input, |ui| {
            action = window_chrome(ui, tabs, state);
        });
        let shapes = std::mem::take(&mut output.shapes);
        output.textures_delta.clear();
        (action, shapes)
    }

    fn task11_click_plus(ctx: &Context, tabs: &TabSet, state: &AppUiState) -> ChromeAction {
        let _ = task11_chrome_frame(ctx, tabs, state, task11_screen_input(Vec::new()));
        let _ = task11_chrome_frame(ctx, tabs, state, task11_screen_input(Vec::new()));
        // Только три кнопки окна справа (138 px), «+» центрирована в w-155.
        let target = Pos2::new(1440.0 - 155.0, 19.0);
        let now = ctx.input(|input| input.time);
        let mut press = task11_screen_input(vec![
            Event::PointerMoved(target),
            task11_pointer_button(target, true),
        ]);
        press.time = Some(now + 1.0);
        let (press_action, _) = task11_chrome_frame(ctx, tabs, state, press);
        assert_eq!(press_action, ChromeAction::None);
        let mut release = task11_screen_input(vec![task11_pointer_button(target, false)]);
        release.time = Some(now + 1.05);
        let (action, _) = task11_chrome_frame(ctx, tabs, state, release);
        action
    }

    fn task11_encode_image(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        image
            .write_to(&mut cursor, format)
            .unwrap_or_else(|error| panic!("test image must encode as {format:?}: {error}"));
        cursor.into_inner()
    }

    fn task11_rgb_fixture(format: ImageFormat) -> Vec<u8> {
        let image = RgbImage::from_pixel(8, 6, Rgb([220, 40, 90]));
        task11_encode_image(&DynamicImage::ImageRgb8(image), format)
    }

    fn task11_jpeg_bytes() -> Vec<u8> {
        task11_rgb_fixture(ImageFormat::Jpeg)
    }

    fn task11_webp_bytes() -> Vec<u8> {
        task11_rgb_fixture(ImageFormat::WebP)
    }

    fn task11_bmp_bytes() -> Vec<u8> {
        task11_rgb_fixture(ImageFormat::Bmp)
    }

    fn task11_gif_bytes() -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
            encoder
                .encode_frame(image::Frame::new(RgbaImage::from_pixel(
                    6,
                    4,
                    Rgba([220, 30, 30, 255]),
                )))
                .expect("GIF frame must encode");
        }
        bytes
    }

    fn task11_svg_bytes() -> Vec<u8> {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="24"
            viewBox="0 0 32 24"><rect width="32" height="24" fill="#336699"/></svg>"##;
        svg.to_vec()
    }

    fn task11_avif_bytes() -> Vec<u8> {
        encode_avif_rgba(&[180u8; 8 * 8 * 4], 8, 8, AVIF_QUALITY)
            .expect("AVIF encoding must succeed in tests")
    }

    // ------------------------------------------------------------------
    // Q11-01 / Q11-04: headless App::ui, модалки, глобальные Ctrl+S/O/N.
    // ------------------------------------------------------------------

    #[test]
    fn task11_app_ui_renders_demo_tab_headless_without_panicking() {
        let ctx = task11_frame_ctx();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let project_before = app.tabs.get(demo_id).expect("demo tab").project.clone();
        let _ = task11_app_frame(&ctx, &mut app, task11_screen_input(Vec::new()));
        let shapes = task11_app_frame(&ctx, &mut app, task11_screen_input(Vec::new()));
        let texts: Vec<String> = task11_text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        for expected in [DEMO_TITLE, "Сохранить", "Загрузить", "Инспектор"]
        {
            assert!(
                texts.iter().any(|text| text == expected),
                "App::ui must paint «{expected}», painted: {texts:?}"
            );
        }
        assert!(app.last_viewport.width() > 0.0 && app.last_viewport.height() > 0.0);
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project,
            project_before
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").history.undo_len(),
            0
        );
        assert!(app.toasts.is_empty());
    }

    #[test]
    fn task11_app_ui_modal_blocks_keyboard_and_restores_input_after_close() {
        let ctx = task11_frame_ctx();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            tab.selection = Selection::Location(LocationId::from(DEMO_PASS_ID));
            tab.tool = Tool::Select;
        }
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Грязный атлас"
        ));
        let project_before = app.tabs.get(demo_id).expect("demo tab").project.clone();
        let selection_before = app.tabs.get(demo_id).expect("demo tab").selection.clone();
        let undo_before = app.tabs.get(demo_id).expect("demo tab").history.undo_len();
        let redo_before = app.tabs.get(demo_id).expect("demo tab").history.redo_len();

        app.open_save_dialog();
        assert!(app.save_dialog.open);
        let keys: [(Key, Modifiers); 15] = [
            (Key::Delete, Modifiers::NONE),
            (Key::Backspace, Modifiers::NONE),
            (Key::Z, Modifiers::CTRL),
            (Key::G, Modifiers::CTRL),
            (Key::F, Modifiers::NONE),
            (Key::V, Modifiers::NONE),
            (Key::H, Modifiers::NONE),
            (Key::P, Modifiers::NONE),
            (Key::R, Modifiers::NONE),
            (Key::T, Modifiers::NONE),
            (Key::OpenBracket, Modifiers::NONE),
            (Key::CloseBracket, Modifiers::NONE),
            (Key::Plus, Modifiers::NONE),
            (Key::Minus, Modifiers::NONE),
            (Key::Z, Modifiers::CTRL),
        ];
        for (key, modifiers) in keys {
            let input = task11_screen_input(task11_key_press(key, modifiers));
            let _ = task11_app_frame(&ctx, &mut app, input);
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(
                tab.project, project_before,
                "{key:?} must not edit under save dialog"
            );
            assert_eq!(
                tab.selection, selection_before,
                "{key:?} must not change selection"
            );
            assert_eq!(tab.tool, Tool::Select, "{key:?} must not switch tool");
            assert_eq!(tab.history.undo_len(), undo_before);
            assert_eq!(tab.history.redo_len(), redo_before);
            assert!(app.save_dialog.open);
            assert_eq!(app.tabs.len(), 1);
            assert!(app.confirm.is_none());
            assert!(!app.exit_requested);
        }

        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        assert!(!app.save_dialog.open);
        app.request_exit(&ctx);
        assert!(app.confirm.is_some());
        for (key, modifiers) in [
            (Key::Delete, Modifiers::NONE),
            (Key::Z, Modifiers::CTRL),
            (Key::P, Modifiers::NONE),
            (Key::F, Modifiers::NONE),
        ] {
            let input = task11_screen_input(task11_key_press(key, modifiers));
            let _ = task11_app_frame(&ctx, &mut app, input);
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(
                tab.project, project_before,
                "{key:?} must not edit under confirm"
            );
            assert_eq!(tab.selection, selection_before);
            assert_eq!(tab.tool, Tool::Select);
            assert_eq!(tab.history.undo_len(), undo_before);
            assert!(app.confirm.is_some());
            assert!(!app.exit_requested);
        }
        app.resolve_confirm(&ctx, ConfirmChoice::Cancel);
        assert!(app.confirm.is_none());

        // After the modals are closed the canvas receives input again.
        let input = task11_screen_input(task11_key_press(Key::P, Modifiers::NONE));
        let _ = task11_app_frame(&ctx, &mut app, input);
        assert_eq!(app.tabs.get(demo_id).expect("demo tab").tool, Tool::Point);
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project,
            project_before
        );
        let input = task11_screen_input(task11_key_press(Key::Z, Modifiers::CTRL));
        let _ = task11_app_frame(&ctx, &mut app, input);
        let tab = app.tabs.get(demo_id).expect("demo tab");
        assert_eq!(
            tab.project.title, DEMO_TITLE,
            "Ctrl+Z works after modal closes"
        );
        assert_eq!(tab.history.undo_len(), 0);
    }

    #[test]
    fn task11_app_ui_ctrl_n_creates_tab_and_ctrl_s_opens_save_dialog() {
        let ctx = task11_frame_ctx();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let _ = task11_app_frame(&ctx, &mut app, task11_screen_input(Vec::new()));
        let input = task11_screen_input(task11_key_press(Key::N, Modifiers::CTRL));
        let _ = task11_app_frame(&ctx, &mut app, input);
        assert_eq!(app.tabs.len(), 2);
        let new_id = app.tabs.active_id().expect("new tab");
        assert_ne!(new_id, demo_id);
        assert_eq!(
            app.tabs.active().expect("new tab").project.title,
            "Новый атлас"
        );
        let input = task11_screen_input(task11_key_press(Key::S, Modifiers::CTRL));
        let _ = task11_app_frame(&ctx, &mut app, input);
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(new_id));
        assert_eq!(app.save_dialog.title, "Новый атлас");
        assert_eq!(app.save_dialog.mode, SaveMode::NewFile);
    }

    #[test]
    fn task11_take_global_shortcuts_consumes_ctrl_s_o_n_and_ignores_other_events() {
        let ctx = Context::default();
        let alt_ctrl = Modifiers {
            ctrl: true,
            alt: true,
            ..Modifiers::NONE
        };
        let events = vec![
            task11_key_event(Key::S, true, false, Modifiers::CTRL),
            task11_key_event(Key::O, true, false, Modifiers::CTRL),
            task11_key_event(Key::N, true, false, Modifiers::COMMAND),
            task11_key_event(Key::Z, true, false, Modifiers::CTRL),
            task11_key_event(Key::S, true, false, Modifiers::NONE),
            task11_key_event(Key::S, true, false, alt_ctrl),
        ];
        let (shortcuts, remaining) = task11_run_in_ui(&ctx, task11_screen_input(events), |ui| {
            let shortcuts = take_global_shortcuts(ui.ctx());
            let again = take_global_shortcuts(ui.ctx());
            assert_eq!(again, GlobalShortcuts::default());
            let remaining = ui.ctx().input(|input| input.events.clone());
            (shortcuts, remaining)
        });
        assert_eq!(
            shortcuts,
            GlobalShortcuts {
                save: true,
                open: true,
                new_tab: true,
            }
        );
        assert!(!shortcuts.is_empty());
        assert_eq!(
            remaining.len(),
            3,
            "only unrelated key events stay unconsumed"
        );

        let repeat = vec![task11_key_event(Key::S, true, true, Modifiers::CTRL)];
        let (shortcuts, remaining) = task11_run_in_ui(&ctx, task11_screen_input(repeat), |ui| {
            let shortcuts = take_global_shortcuts(ui.ctx());
            let remaining = ui.ctx().input(|input| input.events.clone());
            (shortcuts, remaining)
        });
        assert_eq!(shortcuts, GlobalShortcuts::default());
        assert!(shortcuts.is_empty());
        assert_eq!(remaining.len(), 1, "auto-repeat events are not consumed");
    }

    #[test]
    fn task11_handle_global_shortcuts_commits_inline_and_gates_under_modal() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let pass_id = LocationId::from(DEMO_PASS_ID);
        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            assert!(begin_inline_edit(
                tab,
                InlineTarget::LocationTitle(pass_id.clone())
            ));
            assert!(update_inline_edit(tab, "Новое имя перевала"));
            assert_eq!(
                task11_location(tab, DEMO_PASS_ID).title,
                "Новое имя перевала"
            );
            assert!(tab.inline_edit.is_some());
            assert!(tab.history.in_transaction());
        }
        let shortcuts = task11_run_in_ui(
            &ctx,
            task11_screen_input(task11_key_press(Key::S, Modifiers::CTRL)),
            |ui| app.handle_global_shortcuts(ui.ctx()),
        );
        assert_eq!(
            shortcuts,
            GlobalShortcuts {
                save: true,
                open: false,
                new_tab: false,
            }
        );
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        assert_eq!(app.save_dialog.title, DEMO_TITLE);
        assert_eq!(app.save_dialog.file_name, "zemli-semi-vetrov");
        assert_eq!(app.save_dialog.mode, SaveMode::NewFile);
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert!(tab.inline_edit.is_none());
            assert!(!tab.history.in_transaction());
            assert_eq!(tab.history.undo_len(), 1);
            assert_eq!(
                task11_location(tab, DEMO_PASS_ID).title,
                "Новое имя перевала"
            );
        }

        // Ctrl+N with an active inline edit commits it on the old tab, then adds a tab.
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            assert!(begin_inline_edit(tab, InlineTarget::LocationTitle(pass_id)));
            assert!(update_inline_edit(tab, "Второе имя"));
        }
        let shortcuts = task11_run_in_ui(
            &ctx,
            task11_screen_input(task11_key_press(Key::N, Modifiers::CTRL)),
            |ui| app.handle_global_shortcuts(ui.ctx()),
        );
        assert_eq!(
            shortcuts,
            GlobalShortcuts {
                save: false,
                open: false,
                new_tab: true,
            }
        );
        assert_eq!(app.tabs.len(), 2);
        let new_id = app.tabs.active_id().expect("new tab");
        assert_ne!(new_id, demo_id);
        assert_eq!(
            app.tabs.active().expect("new tab").project.title,
            "Новый атлас"
        );
        {
            let old = app.tabs.get(demo_id).expect("old tab");
            assert!(old.inline_edit.is_none());
            assert!(!old.history.in_transaction());
            assert_eq!(old.history.undo_len(), 1);
            assert_eq!(task11_location(old, DEMO_PASS_ID).title, "Второе имя");
        }

        // Under an open modal S/O/N are consumed but no action (and no rfd dialog) fires.
        let mut app = GridMapApp::new_headless_with_demo();
        app.open_save_dialog();
        app.save_dialog.error = Some("keep".to_owned());
        let events = vec![
            task11_key_event(Key::S, true, false, Modifiers::CTRL),
            task11_key_event(Key::O, true, false, Modifiers::CTRL),
            task11_key_event(Key::N, true, false, Modifiers::CTRL),
        ];
        let remaining = task11_run_in_ui(&ctx, task11_screen_input(events), |ui| {
            let _ = app.handle_global_shortcuts(ui.ctx());
            ui.ctx().input(|input| input.events.clone())
        });
        assert!(
            remaining.is_empty(),
            "shortcut events are consumed under modal"
        );
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.error.as_deref(), Some("keep"));
        assert_eq!(app.tabs.len(), 1);
        assert!(app.toasts.is_empty());
        assert!(!app.exit_requested);
    }

    #[test]
    fn task11_any_modal_open_covers_all_modal_kinds_but_not_route_calculator() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        assert!(!app.any_modal_open());
        app.open_save_dialog();
        assert!(app.any_modal_open());
        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        assert!(!app.any_modal_open());
        app.ui.shortcuts_open = true;
        assert!(app.any_modal_open());
        app.ui.shortcuts_open = false;
        app.ui.about_open = true;
        assert!(app.any_modal_open());
        app.ui.about_open = false;
        app.error = Some(ErrorDialog::new("Ошибка", "Текст"));
        assert!(app.any_modal_open());
        app.error = None;
        assert!(!app.any_modal_open());
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Грязный"
        ));
        app.request_exit(&ctx);
        assert!(app.confirm.is_some());
        assert!(app.any_modal_open());
        app.resolve_confirm(&ctx, ConfirmChoice::Cancel);
        assert!(!app.any_modal_open());
        app.toggle_route_calculator();
        assert!(!app.any_modal_open(), "route calculator is not a modal");
    }

    // ------------------------------------------------------------------
    // Q11-06: fresh-подтверждение удаления из инспектора.
    // ------------------------------------------------------------------

    #[test]
    fn task11_inspector_delete_fresh_requires_next_frame_enter_to_confirm() {
        let ctx = task11_frame_ctx();
        let mut tab = super::tab();
        let mut state = CanvasState::new();
        let location_id = super::loc_id("loc-a");
        let outcome = request_inspector_delete(
            &mut tab,
            &mut state,
            InspectorDeleteRequest::Location(location_id.clone()),
        );
        assert!(outcome.repaint);
        assert!(state.pending_delete.is_some());
        assert!(
            state.pending_delete_fresh,
            "inspector delete must mark pending as fresh"
        );
        let project_before = tab.project.clone();

        // Enter in the same frame is ignored: the first call only consumes the fresh flag.
        let same_frame = task11_run_in_ui(
            &ctx,
            task11_screen_input(vec![task11_key_event(
                Key::Enter,
                true,
                false,
                Modifiers::NONE,
            )]),
            |ui| show_delete_confirmation(ui.ctx(), &mut tab, &mut state),
        );
        assert_eq!(same_frame, InputOutcome::default());
        assert!(!state.pending_delete_fresh);
        assert!(state.pending_delete.is_some());
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.history.undo_len(), 0);

        // Key release alone does nothing.
        let release = task11_run_in_ui(
            &ctx,
            task11_screen_input(vec![task11_key_event(
                Key::Enter,
                false,
                false,
                Modifiers::NONE,
            )]),
            |ui| show_delete_confirmation(ui.ctx(), &mut tab, &mut state),
        );
        assert_eq!(release, InputOutcome::default());
        assert!(state.pending_delete.is_some());
        assert_eq!(tab.project, project_before);

        // A separate Enter press in the next frame confirms the deletion.
        let confirmed = task11_run_in_ui(
            &ctx,
            task11_screen_input(vec![task11_key_event(
                Key::Enter,
                true,
                false,
                Modifiers::NONE,
            )]),
            |ui| show_delete_confirmation(ui.ctx(), &mut tab, &mut state),
        );
        assert!(confirmed.repaint);
        assert!(confirmed.toast.is_some());
        assert!(state.pending_delete.is_none());
        assert!(
            tab.project
                .locations
                .iter()
                .all(|location| location.id != location_id)
        );
        assert_eq!(tab.history.undo_len(), 1);

        // Anchor with an attached path uses the same fresh contract (Space confirms next).
        let mut tab = super::tab();
        let mut state = CanvasState::new();
        let anchor_id = super::pin("pin-a");
        let outcome = request_inspector_delete(
            &mut tab,
            &mut state,
            InspectorDeleteRequest::Anchor(anchor_id.clone()),
        );
        assert!(outcome.repaint);
        assert!(state.pending_delete_fresh);
        let project_before = tab.project.clone();
        let same_frame = task11_run_in_ui(
            &ctx,
            task11_screen_input(vec![task11_key_event(
                Key::Space,
                true,
                false,
                Modifiers::NONE,
            )]),
            |ui| show_delete_confirmation(ui.ctx(), &mut tab, &mut state),
        );
        assert_eq!(same_frame, InputOutcome::default());
        assert!(state.pending_delete.is_some());
        assert_eq!(tab.project, project_before);
        let release = task11_run_in_ui(
            &ctx,
            task11_screen_input(vec![task11_key_event(
                Key::Space,
                false,
                false,
                Modifiers::NONE,
            )]),
            |ui| show_delete_confirmation(ui.ctx(), &mut tab, &mut state),
        );
        assert_eq!(release, InputOutcome::default());
        assert!(state.pending_delete.is_some());
        assert_eq!(tab.project, project_before);
        let confirmed = task11_run_in_ui(
            &ctx,
            task11_screen_input(vec![task11_key_event(
                Key::Space,
                true,
                false,
                Modifiers::NONE,
            )]),
            |ui| show_delete_confirmation(ui.ctx(), &mut tab, &mut state),
        );
        assert!(confirmed.repaint);
        assert!(state.pending_delete.is_none());
        assert!(
            tab.project
                .locations
                .iter()
                .flat_map(|location| location.anchors.iter())
                .all(|anchor| anchor.id != anchor_id)
        );
        assert!(tab.project.paths.is_empty());
        assert_eq!(tab.history.undo_len(), 1);
    }

    // ------------------------------------------------------------------
    // Q11-02: multi-dirty цикл сохранения при выходе.
    // ------------------------------------------------------------------

    fn task11_save_to(
        ctx: &Context,
        app: &mut GridMapApp,
        tab_id: TabId,
        path: PathBuf,
        name: &str,
        title: &str,
    ) {
        let target = SaveTarget {
            path,
            mode: SaveMode::NewFile,
            name: name.to_owned(),
            format: FileFormat::V2Cbor,
        };
        app.handle_save_action(
            ctx,
            SaveDialogAction::Save {
                tab_id,
                target,
                title: title.to_owned(),
            },
        );
    }

    #[test]
    fn task11_request_exit_saves_all_dirty_tabs_one_by_one_then_exits() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless_with_demo();
        let first_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(first_id).expect("first tab"),
            "Первый"
        ));
        app.new_tab();
        let second_id = app.tabs.active_id().expect("second tab");
        assert!(set_project_title(
            app.tabs.get_mut(second_id).expect("second tab"),
            "Второй"
        ));
        app.new_tab();
        let third_id = app.tabs.active_id().expect("third tab");
        assert!(set_project_title(
            app.tabs.get_mut(third_id).expect("third tab"),
            "Третий"
        ));
        assert_eq!(app.tabs.len(), 3);

        app.request_exit(&ctx);
        let dialog = app.confirm.clone().expect("dirty tabs must ask");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec![
                    "Третий".to_owned(),
                    "Первый".to_owned(),
                    "Второй".to_owned()
                ],
            }
        );
        assert!(!app.exit_requested);

        // Save active «Третий».
        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(third_id));
        assert_eq!(app.save_dialog.title, "Третий");
        let third_path = dir.path().join("third.gridmap");
        task11_save_to(
            &ctx,
            &mut app,
            third_id,
            third_path.clone(),
            "third.gridmap",
            "Третий",
        );
        assert!(third_path.is_file());
        assert!(
            !app.exit_requested,
            "remaining dirty tabs must be confirmed again"
        );
        assert!(!app.save_dialog.open);
        let dialog = app.confirm.clone().expect("remaining dirty tabs must ask");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Первый".to_owned(), "Второй".to_owned()],
            }
        );
        assert!(app.save_dialog.tab_id.is_some());
        assert!(
            app.tabs
                .get(third_id)
                .expect("third tab")
                .current_path
                .is_some()
        );
        assert!(!app.tabs.get(third_id).expect("third tab").dirty());

        // Second step saves the first remaining dirty tab «Первый».
        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        assert_eq!(app.tabs.active_id(), Some(first_id));
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(first_id));
        assert_eq!(app.save_dialog.title, "Первый");
        let first_path = dir.path().join("first.gridmap");
        task11_save_to(
            &ctx,
            &mut app,
            first_id,
            first_path.clone(),
            "first.gridmap",
            "Первый",
        );
        assert!(first_path.is_file());
        assert!(!app.exit_requested);
        let dialog = app.confirm.clone().expect("last dirty tab must ask");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Второй".to_owned()],
            }
        );

        // Third step saves «Второй»; no dirty tabs remain, so the app finally exits.
        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        assert_eq!(app.tabs.active_id(), Some(second_id));
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(second_id));
        assert_eq!(app.save_dialog.title, "Второй");
        let second_path = dir.path().join("second.gridmap");
        task11_save_to(
            &ctx,
            &mut app,
            second_id,
            second_path.clone(),
            "second.gridmap",
            "Второй",
        );
        assert!(second_path.is_file(), "all three dirty tabs must be saved");
        assert!(app.exit_requested);
        assert!(app.confirm.is_none());
        assert!(!app.save_dialog.open);
        assert!(app.pending_after_save.is_none());
        assert_eq!(app.tabs.len(), 3);
        for (tab_id, title) in [
            (first_id, "Первый"),
            (second_id, "Второй"),
            (third_id, "Третий"),
        ] {
            let tab = app.tabs.get(tab_id).expect("saved tab");
            assert_eq!(tab.project.title, title);
            assert_eq!(tab.save_state(), SaveState::Saved);
            assert!(!tab.dirty());
            assert!(tab.current_path.is_some());
        }
        assert_eq!(
            read_project_file(&first_path)
                .expect("first loads")
                .project
                .title,
            "Первый"
        );
        assert_eq!(
            read_project_file(&second_path)
                .expect("second loads")
                .project
                .title,
            "Второй"
        );
        assert_eq!(
            read_project_file(&third_path)
                .expect("third loads")
                .project
                .title,
            "Третий"
        );
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Атлас сохранён: second.gridmap"))
        );
    }

    #[test]
    fn task11_request_exit_cancel_on_second_confirmation_keeps_remaining_dirty_tabs() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Первый"
        ));
        app.new_tab();
        let second_id = app.tabs.active_id().expect("second tab");
        assert!(set_project_title(
            app.tabs.get_mut(second_id).expect("second tab"),
            "Второй"
        ));
        app.request_exit(&ctx);
        let dialog = app.confirm.clone().expect("dirty tabs must ask");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Второй".to_owned(), "Первый".to_owned()],
            }
        );
        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        let second_path = dir.path().join("second.gridmap");
        task11_save_to(
            &ctx,
            &mut app,
            second_id,
            second_path.clone(),
            "second.gridmap",
            "Второй",
        );
        assert!(second_path.is_file());
        assert!(!app.exit_requested);
        let dialog = app.confirm.clone().expect("remaining dirty must ask");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Первый".to_owned()],
            }
        );

        app.resolve_confirm(&ctx, ConfirmChoice::Cancel);
        assert!(app.confirm.is_none());
        assert!(
            !app.exit_requested,
            "Cancel on the second step must not exit"
        );
        assert!(!app.save_dialog.open);
        assert_eq!(app.tabs.len(), 2);
        let demo = app.tabs.get(demo_id).expect("demo tab");
        assert!(demo.dirty(), "unsaved tab stays dirty");
        assert_eq!(demo.current_path, None);
        let second = app.tabs.get(second_id).expect("second tab");
        assert!(!second.dirty());
        assert_eq!(second.current_path, Some(second_path));

        app.request_exit(&ctx);
        let dialog = app
            .confirm
            .clone()
            .expect("only remaining dirty tab is listed");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Первый".to_owned()],
            }
        );
        app.resolve_confirm(&ctx, ConfirmChoice::Cancel);
        assert!(!app.exit_requested);
    }

    #[test]
    fn task11_request_exit_confirm_on_second_confirmation_exits_without_saving_rest() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Первый"
        ));
        app.new_tab();
        let second_id = app.tabs.active_id().expect("second tab");
        assert!(set_project_title(
            app.tabs.get_mut(second_id).expect("second tab"),
            "Второй"
        ));
        app.request_exit(&ctx);
        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        let second_path = dir.path().join("second.gridmap");
        task11_save_to(
            &ctx,
            &mut app,
            second_id,
            second_path.clone(),
            "second.gridmap",
            "Второй",
        );
        assert!(second_path.is_file());
        assert!(!app.exit_requested);
        let dialog = app.confirm.clone().expect("remaining dirty must ask");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Первый".to_owned()],
            }
        );

        app.resolve_confirm(&ctx, ConfirmChoice::Confirm);
        assert!(app.exit_requested);
        assert!(app.confirm.is_none());
        assert!(!app.save_dialog.open);
        let demo = app.tabs.get(demo_id).expect("demo tab");
        assert!(demo.dirty());
        assert_eq!(demo.current_path, None, "remaining tab was not saved");
        assert!(!dir.path().join("first.gridmap").exists());
        let entries: Vec<_> = std::fs::read_dir(dir.path())
            .expect("tempdir readable")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("second.gridmap")]);
    }

    // ------------------------------------------------------------------
    // Q11-03: ограниченное чтение файла изображения.
    // ------------------------------------------------------------------

    #[test]
    fn task11_read_image_file_bounded_rejects_oversized_sparse_file_before_reading() {
        let dir = tempfile::tempdir().expect("tempdir");
        let huge_path = dir.path().join("huge.png");
        let file = std::fs::File::create(&huge_path).expect("sparse file must be created");
        file.set_len((MAX_IMAGE_BYTES + 1) as u64)
            .expect("sparse file must extend");
        drop(file);
        assert_eq!(
            std::fs::metadata(&huge_path).expect("metadata").len(),
            (MAX_IMAGE_BYTES + 1) as u64
        );
        let error = read_image_file_bounded(&huge_path)
            .expect_err("oversized file must be rejected by metadata before reading");
        assert!(error.contains("превышает лимит"));
        assert!(error.contains(&MAX_IMAGE_BYTES.to_string()));
        assert!(error.contains(&(MAX_IMAGE_BYTES + 1).to_string()));

        let mut app = GridMapApp::new_headless_with_demo();
        let report = app.import_image_files(std::slice::from_ref(&huge_path));
        assert_eq!(report.queued, 0);
        assert_eq!(report.errors.len(), 1);
        assert!(report.has_errors());
        assert!(report.errors[0].contains("huge.png"));
        assert!(report.errors[0].contains("превышает лимит"));
        assert!(app.pending_imports.is_empty());
        assert_eq!(app.worker_pool.active_jobs(), 0);
        assert_eq!(app.tabs.active().expect("demo").assets.len(), 3);
        assert_eq!(app.tabs.active().expect("demo").project.locations.len(), 3);
        assert!(app.toasts.is_empty());
        assert!(app.error.is_none());

        let small_path = dir.path().join("small.png");
        let bytes = task11_png_bytes();
        std::fs::write(&small_path, &bytes).expect("small PNG must be written");
        assert_eq!(
            read_image_file_bounded(&small_path).expect("small file must be read"),
            bytes
        );
        let missing = dir.path().join("missing.png");
        assert!(read_image_file_bounded(&missing).is_err());

        let bad_path = dir.path().join("bad.bin");
        std::fs::write(&bad_path, b"not an image").expect("bad file must be written");
        let report = app.import_image_files(&[bad_path, small_path]);
        assert_eq!(report.queued, 1);
        assert_eq!(report.errors.len(), 1);
        assert!(report.has_errors());
        assert!(report.errors[0].contains("bad.bin"));
        assert!(report.errors[0].contains("неподдерживаемый формат"));
        assert_eq!(app.pending_imports.len(), 1);
        assert_eq!(app.tabs.active().expect("demo").project.locations.len(), 3);
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
    }

    // ------------------------------------------------------------------
    // Q11-05 / Q11-15: канонический sniff и импорт всех форматов.
    // ------------------------------------------------------------------

    #[test]
    fn task11_sniff_image_media_type_recognizes_supported_formats_and_rejects_garbage() {
        assert_eq!(
            sniff_image_media_type(&task11_png_bytes()),
            Some("image/png")
        );
        assert_eq!(
            sniff_image_media_type(&task11_jpeg_bytes()),
            Some("image/jpeg")
        );
        assert_eq!(
            sniff_image_media_type(&task11_webp_bytes()),
            Some("image/webp")
        );
        assert_eq!(
            sniff_image_media_type(&task11_gif_bytes()),
            Some("image/gif")
        );
        assert_eq!(
            sniff_image_media_type(&task11_bmp_bytes()),
            Some("image/bmp")
        );
        assert_eq!(
            sniff_image_media_type(&task11_svg_bytes()),
            Some("image/svg+xml")
        );
        let mut svg_with_bom = b"\xEF\xBB\xBF  ".to_vec();
        svg_with_bom.extend_from_slice(&task11_svg_bytes());
        assert_eq!(sniff_image_media_type(&svg_with_bom), Some("image/svg+xml"));
        assert_eq!(
            sniff_image_media_type(&task11_avif_bytes()),
            Some("image/avif")
        );
        assert_eq!(sniff_image_media_type(b"GIF87a"), Some("image/gif"));
        assert_eq!(sniff_image_media_type(b"GIF89a"), Some("image/gif"));
        assert_eq!(
            sniff_image_media_type(b"RIFF\0\0\0\0WEBP"),
            Some("image/webp")
        );
        assert_eq!(sniff_image_media_type(b"BM"), Some("image/bmp"));
        assert_eq!(sniff_image_media_type(&[]), None);
        assert_eq!(sniff_image_media_type(b"not an image at all"), None);
        assert_eq!(
            sniff_image_media_type(b"<html><body>no svg</body></html>"),
            None
        );
    }

    #[test]
    fn task11_import_image_bytes_accepts_all_supported_formats_with_matching_data_urls() {
        let ctx = Context::default();
        let formats = [
            ("PNG", task11_png_bytes(), "data:image/png;base64,"),
            ("JPEG", task11_jpeg_bytes(), "data:image/jpeg;base64,"),
            ("WebP", task11_webp_bytes(), "data:image/webp;base64,"),
            ("GIF", task11_gif_bytes(), "data:image/gif;base64,"),
            ("BMP", task11_bmp_bytes(), "data:image/bmp;base64,"),
            ("SVG", task11_svg_bytes(), "data:image/svg+xml;base64,"),
            ("AVIF", task11_avif_bytes(), "data:image/avif;base64,"),
        ];
        for (name, bytes, prefix) in formats {
            let mut app = GridMapApp::new_headless_with_demo();
            let demo_id = app.tabs.active_id().expect("demo tab");
            let location_id = app
                .import_image_bytes(&bytes, name)
                .unwrap_or_else(|error| panic!("{name} import failed: {error}"));
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project.locations.len(), 4, "{name} adds a location");
            assert_eq!(
                tab.history.undo_len(),
                1,
                "{name} records one history entry"
            );
            let location = tab
                .project
                .locations
                .iter()
                .find(|location| location.id == location_id)
                .expect("imported location");
            assert_eq!(location.title, name);
            let asset_id = location.image.clone();
            {
                let asset = tab.assets.get(&asset_id).expect("imported asset");
                assert!(
                    asset.original_data_url.starts_with(prefix),
                    "{name} data URL prefix, got {}",
                    asset.original_data_url.chars().take(40).collect::<String>()
                );
                assert!(
                    asset.width > 0 && asset.height > 0,
                    "{name} decoded dimensions"
                );
                if name == "AVIF" {
                    assert_eq!(asset.status, AssetStatus::Ready);
                    assert_eq!(
                        asset.avif_data_url.as_deref(),
                        Some(asset.original_data_url.as_str())
                    );
                } else {
                    assert_eq!(asset.status, AssetStatus::Encoding);
                    assert_eq!(asset.avif_data_url, None);
                }
            }
            if name == "AVIF" {
                assert_eq!(app.active_encoding(), None);
                assert_eq!(app.encoding.get(&demo_id), None);
                assert_eq!(app.worker_pool.active_jobs(), 0);
            } else {
                assert_eq!(
                    app.active_encoding(),
                    Some((0, 1)),
                    "{name} starts encoding"
                );
                assert!(
                    app.worker_pool.wait_idle(Duration::from_secs(30)),
                    "{name} AVIF encoding must finish"
                );
                app.poll_worker_events(&ctx);
                let asset = app
                    .tabs
                    .get(demo_id)
                    .expect("demo tab")
                    .assets
                    .get(&asset_id)
                    .expect("imported asset")
                    .clone();
                assert_eq!(asset.status, AssetStatus::Ready, "{name} becomes Ready");
                assert!(
                    asset
                        .avif_data_url
                        .as_deref()
                        .is_some_and(|url| url.starts_with("data:image/avif;base64,")),
                    "{name} AVIF data URL"
                );
                assert!(asset.thumbnail.is_some(), "{name} thumbnail");
                assert_eq!(app.active_encoding(), None);
                assert_eq!(app.encoding.get(&demo_id), None);
            }
        }
    }

    // ------------------------------------------------------------------
    // Q11-14: строгий tab_id в handle_save_action / show_modals.
    // ------------------------------------------------------------------

    #[test]
    fn task11_handle_save_action_missing_tab_id_does_not_save_active_tab() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Активная вкладка"
        ));
        app.recent_folders = vec![dir.path().to_path_buf()];
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        app.pending_after_save = Some(ConfirmAction::CloseTab(demo_id));
        let project_before = app.tabs.get(demo_id).expect("demo tab").project.clone();
        let history_before = app.tabs.get(demo_id).expect("demo tab").history.undo_len();
        let target = SaveTarget {
            path: dir.path().join("missing-tab.gridmap"),
            mode: SaveMode::NewFile,
            name: "missing-tab.gridmap".to_owned(),
            format: FileFormat::V2Cbor,
        };
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: TabId::new(9999),
                target: target.clone(),
                title: "Чужое имя".to_owned(),
            },
        );
        assert!(
            !target.path.exists(),
            "missing tab_id must not write a file"
        );
        assert!(!app.save_dialog.open, "dialog closes for missing tab");
        assert_eq!(app.save_dialog.error, None);
        assert!(app.pending_after_save.is_none());
        assert_eq!(app.tabs.len(), 1);
        let tab = app.tabs.get(demo_id).expect("demo tab");
        assert_eq!(tab.project, project_before, "active tab stays untouched");
        assert_eq!(tab.current_path, None);
        assert_eq!(tab.saved_snapshot, None);
        assert_eq!(tab.history.undo_len(), history_before);
        assert!(tab.dirty());
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Alert, "Вкладка для сохранения больше не открыта"))
        );
        assert!(app.error.is_none());
        assert_eq!(app.recent_folders.first(), Some(&dir.path().to_path_buf()));
    }

    #[test]
    fn task11_show_modals_closes_save_dialog_for_missing_or_none_tab_id() {
        let ctx = task11_frame_ctx();
        let mut app = GridMapApp::new_headless_with_demo();
        let _ = task11_app_frame(&ctx, &mut app, task11_screen_input(Vec::new()));
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        app.save_dialog.tab_id = Some(TabId::new(9999));
        let _ = task11_app_frame(&ctx, &mut app, task11_screen_input(Vec::new()));
        assert!(!app.save_dialog.open, "dialog for missing tab closes");
        assert!(app.toasts.is_empty());
        assert!(app.error.is_none());

        app.open_save_dialog();
        assert!(app.save_dialog.open);
        app.save_dialog.tab_id = None;
        let _ = task11_app_frame(&ctx, &mut app, task11_screen_input(Vec::new()));
        assert!(!app.save_dialog.open, "dialog without tab_id closes");
        assert_eq!(app.tabs.len(), 1);
        assert!(app.toasts.is_empty());
    }

    #[test]
    fn task11_show_modals_saves_tab_by_save_dialog_tab_id_not_active_tab() {
        let ctx = task11_frame_ctx();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Фоновая"
        ));
        app.new_tab();
        let active_id = app.tabs.active_id().expect("new active tab");
        assert_ne!(active_id, demo_id);
        let active_project_before = app.tabs.get(active_id).expect("active tab").project.clone();
        let folder = dir.path().to_path_buf();
        app.save_dialog.open_for(
            app.tabs.get(demo_id).expect("demo tab"),
            std::slice::from_ref(&folder),
            None,
        );
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        assert_eq!(app.save_dialog.mode, SaveMode::NewFile);
        app.save_dialog.file_name = "background-modal".to_owned();

        let _ = task11_click_app_label(&ctx, &mut app, "Создать и сохранить");
        let saved_path = folder.join("background-modal.gridmap");
        assert!(
            saved_path.is_file(),
            "modal must save its own tab by tab_id"
        );
        assert!(!app.save_dialog.open);
        {
            let demo = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(demo.project.title, "Фоновая");
            assert_eq!(demo.current_path, Some(saved_path.clone()));
            assert_eq!(demo.save_state(), SaveState::Saved);
            assert!(!demo.dirty());
        }
        {
            let active = app.tabs.get(active_id).expect("active tab");
            assert_eq!(active.project, active_project_before);
            assert_eq!(active.current_path, None);
            assert_eq!(active.saved_snapshot, None);
        }
        assert_eq!(
            app.tabs.active_id(),
            Some(active_id),
            "active tab stays active"
        );
        let loaded = read_project_file(&saved_path).expect("saved background tab loads");
        assert_eq!(loaded.project.title, "Фоновая");
    }

    // ------------------------------------------------------------------
    // Q11-07: асинхронный импорт (Pending → Decoded → AVIF).
    // ------------------------------------------------------------------

    #[test]
    fn task11_register_pending_and_async_import_decode_then_encode_flow() {
        let ctx = Context::default();
        let mut store = AssetStore::default();
        let bytes = task11_png_bytes();
        let data_url = encode_data_url("image/png", &bytes);
        let asset_id = register_pending_image_from_bytes(&mut store, &data_url, &bytes)
            .expect("pending PNG must register without decoding");
        assert_eq!(asset_id, asset_id_for_bytes(&bytes));
        {
            let asset = store.get(&asset_id).expect("pending asset");
            assert_eq!(asset.status, AssetStatus::Pending);
            assert_eq!((asset.width, asset.height), (0, 0));
            assert_eq!(asset.thumbnail, None);
            assert_eq!(asset.avif_data_url, None);
            assert_eq!(asset.original_data_url, data_url);
        }
        assert_eq!(
            register_pending_image_from_bytes(&mut store, &data_url, &bytes)
                .expect("dedup returns existing id"),
            asset_id
        );
        assert_eq!(store.len(), 1, "identical bytes reuse pending asset");
        assert!(matches!(
            register_pending_image_from_bytes(&mut store, "data:image/png;base64,", &[]),
            Err(DecodeError::Empty)
        ));
        assert!(matches!(
            register_pending_image_from_bytes(
                &mut store,
                "data:image/png;base64,",
                b"not an image"
            ),
            Err(DecodeError::UnsupportedFormat(_))
        ));
        let huge = vec![0u8; MAX_IMAGE_BYTES + 1];
        assert!(matches!(
            register_pending_image_from_bytes(&mut store, "data:image/png;base64,", &huge),
            Err(DecodeError::TooLarge { size, max })
                if size == MAX_IMAGE_BYTES + 1 && max == MAX_IMAGE_BYTES
        ));
        drop(huge);

        let mut app = GridMapApp::new_headless_with_demo();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let token = app
            .import_image_bytes_async(&bytes, "Асинхронная карта")
            .expect("async PNG import must queue");
        assert_eq!(token.tab_id, tab_id);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(
                tab.project.locations.len(),
                3,
                "location is not added synchronously"
            );
            assert_eq!(tab.history.undo_len(), 0);
            assert_eq!(tab.assets.len(), 4);
            let asset = tab.assets.get(&asset_id).expect("pending asset in tab");
            assert_eq!(asset.status, AssetStatus::Pending);
            assert_eq!((asset.width, asset.height), (0, 0));
            assert_eq!(asset.thumbnail, None);
            assert_eq!(asset.avif_data_url, None);
            assert_eq!(asset.original_data_url, data_url);
        }
        assert_eq!(app.pending_imports.len(), 1);
        let pending = app
            .pending_imports
            .get(&token)
            .expect("pending import entry");
        assert!(pending.created_asset);
        assert_eq!(pending.tab_id, tab_id);
        assert_eq!(pending.asset_id, asset_id);
        assert_eq!(pending.title, "Асинхронная карта");
        task11_assert_close(pending.width, 340.0);
        assert!(pending.x.is_finite() && pending.y.is_finite());
        let pending_x = pending.x;
        let pending_y = pending.y;
        assert_eq!(
            app.active_encoding(),
            None,
            "no AVIF encoding before decode completes"
        );

        // First wait: background decode event creates the location and starts AVIF encoding.
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(tab.project.locations.len(), 4);
            let location = tab.project.locations.last().expect("async location");
            assert_eq!(location.title, "Асинхронная карта");
            assert_eq!(location.image, asset_id);
            assert_eq!(tab.selection, Selection::Location(location.id.clone()));
            assert_eq!(tab.history.undo_len(), 1);
            task11_assert_close(location.aspect, 1.0);
            task11_assert_close(location.width, 340.0);
            task11_assert_close(location.x, pending_x);
            task11_assert_close(location.y, pending_y);
            let asset = tab.assets.get(&asset_id).expect("decoded asset");
            assert_eq!((asset.width, asset.height), (4, 4));
            let thumbnail = asset
                .thumbnail
                .as_ref()
                .expect("thumbnail set after decode");
            assert_eq!((thumbnail.width, thumbnail.height), (4, 4));
            assert_eq!(asset.status, AssetStatus::Encoding);
            assert_eq!(asset.avif_data_url, None);
        }
        assert!(app.pending_imports.is_empty());
        assert_eq!(
            app.active_encoding(),
            Some((0, 1)),
            "only EncodeAvif is counted in AVIF progress"
        );
        assert_eq!(
            app.encoding.get(&tab_id).copied(),
            Some(EncodingProgress {
                completed: 0,
                total: 1,
            })
        );

        // Second wait: AVIF encoding completes.
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            let asset = tab.assets.get(&asset_id).expect("encoded asset");
            assert_eq!(asset.status, AssetStatus::Ready);
            assert!(
                asset
                    .avif_data_url
                    .as_deref()
                    .is_some_and(|url| url.starts_with("data:image/avif;base64,"))
            );
            assert!(asset.thumbnail.is_some());
        }
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.encoding.get(&tab_id), None);
        assert!(app.encoding.is_empty());
        assert!(app.toasts.is_empty());

        // Async import validation errors do not touch the tab or pending map.
        let before = app.tabs.get(tab_id).expect("demo tab").project.clone();
        assert_eq!(
            app.import_image_bytes_async(&[], "Пусто")
                .expect_err("empty"),
            "файл пуст"
        );
        let error = app
            .import_image_bytes_async(b"not an image", "Мусор")
            .expect_err("garbage");
        assert!(error.contains("неподдерживаемый формат"));
        assert!(app.pending_imports.is_empty());
        assert_eq!(app.tabs.get(tab_id).expect("demo tab").project, before);
        assert_eq!(app.tabs.get(tab_id).expect("demo tab").assets.len(), 4);
    }

    #[test]
    fn task11_async_import_avif_ready_without_encode_and_decode_failure_cleans_up() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let avif = task11_avif_bytes();
        let avif_id = asset_id_for_bytes(&avif);
        let _token = app
            .import_image_bytes_async(&avif, "AVIF-карта")
            .expect("AVIF async queue");
        assert_eq!(app.pending_imports.len(), 1);
        assert_eq!(
            app.tabs
                .get(tab_id)
                .expect("demo tab")
                .assets
                .get(&avif_id)
                .expect("pending AVIF")
                .status,
            AssetStatus::Pending
        );
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(tab.project.locations.len(), 4);
            let location = tab.project.locations.last().expect("AVIF location");
            assert_eq!(location.title, "AVIF-карта");
            assert_eq!(location.image, avif_id);
            assert_eq!(tab.history.undo_len(), 1);
            let asset = tab.assets.get(&avif_id).expect("AVIF asset");
            assert_eq!(asset.status, AssetStatus::Ready);
            assert_eq!(
                asset.avif_data_url.as_deref(),
                Some(asset.original_data_url.as_str())
            );
            assert!(
                asset
                    .original_data_url
                    .starts_with("data:image/avif;base64,")
            );
            assert_eq!((asset.width, asset.height), (8, 8));
            assert!(asset.thumbnail.is_some());
        }
        assert!(app.pending_imports.is_empty());
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.encoding.get(&tab_id), None);
        assert_eq!(app.worker_pool.active_jobs(), 0);

        // Corrupt PNG shell: sniff passes, background decode fails.
        let mut bad = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        bad.extend_from_slice(b"broken-not-a-real-png-payload");
        assert_eq!(sniff_image_media_type(&bad), Some("image/png"));
        let bad_id = asset_id_for_bytes(&bad);
        let mut app = GridMapApp::new_headless_with_demo();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let _token = app
            .import_image_bytes_async(&bad, "Битый PNG")
            .expect("sniff-valid corrupt PNG is queued");
        assert!(
            app.tabs
                .get(tab_id)
                .expect("demo tab")
                .assets
                .contains_key(&bad_id)
        );
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(
                tab.project.locations.len(),
                3,
                "failed decode adds no location"
            );
            assert_eq!(tab.history.undo_len(), 0);
            assert_eq!(tab.assets.len(), 3);
            assert!(
                !tab.assets.contains_key(&bad_id),
                "unused failed asset is removed from the store"
            );
        }
        assert!(app.pending_imports.is_empty());
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.encoding.get(&tab_id), None);
        assert!(app.error.is_none());
        let toast = app.toasts.last().expect("decode failure must show a toast");
        assert_eq!(toast.kind, ToastKind::Alert);
        assert!(
            toast
                .message
                .contains("Не удалось декодировать изображение")
        );
        assert!(toast.message.contains("Битый PNG"));
    }

    #[test]
    fn task11_async_import_cancel_tab_ignores_late_decoded_and_decode_failed() {
        let ctx = Context::default();
        let bytes = task11_png_bytes();
        let asset_id = asset_id_for_bytes(&bytes);
        let mut app = GridMapApp::new_headless_with_demo();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let _token = app
            .import_image_bytes_async(&bytes, "Отменённая")
            .expect("queue");
        let new_generation = app.worker_pool.cancel_tab(tab_id);
        assert!(!app.worker_pool.is_current(tab_id, new_generation - 1));
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(tab.project.locations.len(), 3, "late Decoded is ignored");
            assert_eq!(tab.history.undo_len(), 0);
            let asset = tab
                .assets
                .get(&asset_id)
                .expect("pending asset stays after cancel");
            assert_eq!(asset.status, AssetStatus::Pending);
            assert_eq!((asset.width, asset.height), (0, 0));
            assert_eq!(asset.thumbnail, None);
        }
        assert!(app.toasts.is_empty());
        assert_eq!(app.active_encoding(), None);

        let mut bad = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        bad.extend_from_slice(b"broken-not-a-real-png-payload");
        let bad_id = asset_id_for_bytes(&bad);
        let mut app = GridMapApp::new_headless_with_demo();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let _token = app
            .import_image_bytes_async(&bad, "Отменённый битый")
            .expect("queue corrupt PNG");
        let new_generation = app.worker_pool.cancel_tab(tab_id);
        assert!(!app.worker_pool.is_current(tab_id, new_generation - 1));
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(
                tab.project.locations.len(),
                3,
                "late DecodeFailed is ignored"
            );
            assert_eq!(tab.history.undo_len(), 0);
            assert_eq!(
                tab.assets.get(&bad_id).expect("asset stays pending").status,
                AssetStatus::Pending
            );
        }
        assert!(app.toasts.is_empty(), "stale failure must not toast");
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.worker_pool.active_jobs(), 0);
    }

    // ------------------------------------------------------------------
    // Q11-08 / Q11-09: полоса вкладок с 12–15 вкладками.
    // ------------------------------------------------------------------

    #[test]
    fn task11_chrome_tab_strip_keeps_plus_clickable_and_active_last_tab_visible() {
        for count in [12usize, 15usize] {
            let ctx = task11_frame_ctx();
            let state = AppUiState::default();
            let mut tabs = TabSet::new();
            let mut ids = Vec::new();
            for index in 0..count {
                let id = tabs.new_tab();
                tabs.get_mut(id).expect("tab").project.title = format!("Атлас {:02}", index + 1);
                ids.push(id);
            }
            let active_id = tabs.active_id().expect("active tab");
            assert_eq!(active_id, *ids.last().expect("last tab"));
            for _ in 0..3 {
                let (action, _) =
                    task11_chrome_frame(&ctx, &tabs, &state, task11_screen_input(Vec::new()));
                assert_eq!(action, ChromeAction::None);
            }
            let (action, shapes) =
                task11_chrome_frame(&ctx, &tabs, &state, task11_screen_input(Vec::new()));
            assert_eq!(action, ChromeAction::None);
            let active_title = format!("Атлас {count:02}");
            let (_, pos, size) = task11_text_positions(&shapes)
                .into_iter()
                .find(|(text, _, _)| text == &active_title)
                .unwrap_or_else(|| panic!("{count} tabs: active title must be painted"));
            let center_x = pos.x + size.x * 0.5;
            assert!(
                (250.0..1260.0).contains(&center_x),
                "{count} tabs: active last tab must be scrolled into view, center_x={center_x}"
            );
            let action = task11_click_plus(&ctx, &tabs, &state);
            assert_eq!(
                action,
                ChromeAction::NewProject,
                "{count} tabs: + must stay visible and clickable"
            );
        }
    }

    #[test]
    fn task11_chrome_tab_strip_wheel_scroll_reveals_late_tabs() {
        let ctx = task11_frame_ctx();
        let state = AppUiState::default();
        let mut tabs = TabSet::new();
        let mut ids = Vec::new();
        for index in 0..15 {
            let id = tabs.new_tab();
            tabs.get_mut(id).expect("tab").project.title = format!("Атлас {:02}", index + 1);
            ids.push(id);
        }
        assert!(tabs.activate(ids[0]));
        for _ in 0..3 {
            let _ = task11_chrome_frame(&ctx, &tabs, &state, task11_screen_input(Vec::new()));
        }
        let (_, shapes) = task11_chrome_frame(&ctx, &tabs, &state, task11_screen_input(Vec::new()));
        let before_x = task11_text_positions(&shapes)
            .into_iter()
            .find(|(text, _, _)| text == "Атлас 15")
            .map(|(_, pos, size)| pos.x + size.x * 0.5)
            .unwrap_or(f32::INFINITY);
        assert!(
            before_x > 1260.0,
            "15th tab must start offscreen, center_x={before_x}"
        );

        for _ in 0..8 {
            let events = vec![
                Event::PointerMoved(Pos2::new(600.0, 19.0)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -120.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: Modifiers::NONE,
                },
            ];
            let _ = task11_chrome_frame(&ctx, &tabs, &state, task11_screen_input(events));
        }
        let (_, shapes) = task11_chrome_frame(&ctx, &tabs, &state, task11_screen_input(Vec::new()));
        let (_, pos, size) = task11_text_positions(&shapes)
            .into_iter()
            .find(|(text, _, _)| text == "Атлас 15")
            .expect("15th tab text shape");
        let after_x = pos.x + size.x * 0.5;
        assert!(
            (250.0..1260.0).contains(&after_x),
            "wheel must scroll late tabs into view, center_x={after_x}"
        );
        assert_eq!(
            tabs.active_id(),
            Some(ids[0]),
            "wheel scroll does not switch tabs"
        );
    }

    // ------------------------------------------------------------------
    // F-04: запрет сохранения в файл, открытый в другой вкладке.
    // ------------------------------------------------------------------

    #[test]
    fn task11_path_collision_helpers_and_plan_save_for_tabs() {
        let dir = tempfile::tempdir().expect("tempdir");
        let shared = dir.path().join("shared.gridmap");
        std::fs::write(&shared, "x").expect("shared file must be written");
        let shared_dot = dir.path().join(".").join("shared.gridmap");
        let canonical = std::fs::canonicalize(&shared).expect("shared canonical path");
        let canonical_dir = std::fs::canonicalize(dir.path()).expect("dir canonical path");
        assert_eq!(path_identity(&shared), Some(canonical.clone()));
        assert_eq!(path_identity(&shared_dot), Some(canonical));
        assert_eq!(path_identity(Path::new("")), None);
        assert!(paths_refer_to_same_file(&shared, &shared_dot));
        let fresh = dir.path().join("fresh.gridmap");
        let fresh_dot = dir.path().join(".").join("fresh.gridmap");
        assert!(paths_refer_to_same_file(&fresh, &fresh_dot));
        assert!(!paths_refer_to_same_file(&shared, &fresh));
        assert_eq!(
            path_identity(&fresh),
            Some(canonical_dir.join("fresh.gridmap"))
        );

        let mut tabs = TabSet::new();
        let first = tabs.new_tab();
        {
            let tab = tabs.get_mut(first).expect("first tab");
            tab.current_path = Some(shared.clone());
            tab.project.title = "Первый".to_owned();
        }
        let second = tabs.new_tab();
        tabs.get_mut(second).expect("second tab").project.title = "Второй".to_owned();

        let target = SaveTarget {
            path: shared.clone(),
            mode: SaveMode::NewFile,
            name: "shared.gridmap".to_owned(),
            format: FileFormat::V2Cbor,
        };
        let error = check_target_not_open_elsewhere(&target, second, &tabs)
            .expect_err("other tab owns the file");
        assert_eq!(error, SaveDialogError::PathAlreadyOpen(shared.clone()));
        let expected = format!(
            concat!(
                "Этот файл уже открыт в другой вкладке: «{}». ",
                "Закройте ту вкладку или выберите другое имя или папку."
            ),
            shared.display()
        );
        assert_eq!(error.message(), expected);
        assert_eq!(error.to_string(), error.message());
        assert_eq!(
            check_target_not_open_elsewhere(&target, first, &tabs),
            Ok(())
        );
        let canonical_target = SaveTarget {
            path: shared_dot,
            mode: SaveMode::NewFile,
            name: "shared.gridmap".to_owned(),
            format: FileFormat::V2Cbor,
        };
        assert_eq!(
            check_target_not_open_elsewhere(&canonical_target, second, &tabs),
            Err(SaveDialogError::PathAlreadyOpen(shared.clone()))
        );
        let other_target = SaveTarget {
            path: fresh.clone(),
            mode: SaveMode::NewFile,
            name: "fresh.gridmap".to_owned(),
            format: FileFormat::V2Cbor,
        };
        assert_eq!(
            check_target_not_open_elsewhere(&other_target, second, &tabs),
            Ok(())
        );

        let mut state = SaveDialogState {
            folder: Some(dir.path().to_path_buf()),
            file_name: "shared".to_owned(),
            ..SaveDialogState::default()
        };
        assert!(
            plan_save(&state, tabs.get(second).expect("second tab")).is_ok(),
            "legacy plan_save does not know about other tabs"
        );
        assert_eq!(
            plan_save_for_tabs(&state, tabs.get(second).expect("second tab"), &tabs),
            Err(SaveDialogError::PathAlreadyOpen(shared.clone()))
        );
        state.file_name = "fresh".to_owned();
        let planned = plan_save_for_tabs(&state, tabs.get(second).expect("second tab"), &tabs)
            .expect("unique target must plan");
        assert_eq!(planned.path, fresh);
        assert_eq!(planned.mode, SaveMode::NewFile);

        let mut own_state = SaveDialogState::default();
        own_state.open_for(tabs.get(first).expect("first tab"), &[], None);
        assert_eq!(own_state.mode, SaveMode::Current);
        let own = plan_save_for_tabs(&own_state, tabs.get(first).expect("first tab"), &tabs)
            .expect("own current path is allowed");
        assert_eq!(own.path, shared);
        assert_eq!(own.mode, SaveMode::Current);
        tabs.get_mut(second).expect("second tab").current_path = Some(shared.clone());
        assert_eq!(
            plan_save_for_tabs(&own_state, tabs.get(first).expect("first tab"), &tabs),
            Err(SaveDialogError::PathAlreadyOpen(shared.clone())),
            "Current mode cannot overwrite a file claimed by another tab"
        );
    }

    #[test]
    fn task11_save_dialog_and_app_refuse_path_open_in_another_tab() {
        let ctx = task11_frame_ctx();
        let dir = tempfile::tempdir().expect("tempdir");
        let shared = dir.path().join("shared.gridmap");
        std::fs::write(&shared, "original-F-content").expect("existing target must be written");
        let mut app = GridMapApp::new_headless_with_demo();
        let first_id = app.tabs.active_id().expect("demo tab");
        app.tabs.get_mut(first_id).expect("first tab").current_path = Some(shared.clone());
        app.new_tab();
        let second_id = app.tabs.active_id().expect("second tab");
        assert_ne!(second_id, first_id);
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.other_open_paths, vec![shared.clone()]);
        app.save_dialog.folder = Some(dir.path().to_path_buf());
        app.save_dialog.file_name = "shared".to_owned();
        let second_project_before = app.tabs.get(second_id).expect("second tab").project.clone();
        let expected = SaveDialogError::PathAlreadyOpen(shared.clone()).message();

        // Inline error from clicking «Создать и сохранить» in the dialog.
        let _ = task11_click_app_label(&ctx, &mut app, "Создать и сохранить");
        assert!(app.save_dialog.open, "dialog stays open on path collision");
        assert_eq!(app.save_dialog.error.as_deref(), Some(expected.as_str()));
        assert!(
            app.save_dialog
                .error
                .as_deref()
                .is_some_and(|error| error.contains("уже открыт в другой вкладке"))
        );
        assert!(!app.save_dialog.overwrite_pending);
        assert_eq!(
            std::fs::read_to_string(&shared).expect("shared file readable"),
            "original-F-content"
        );
        {
            let tab = app.tabs.get(second_id).expect("second tab");
            assert_eq!(tab.project, second_project_before);
            assert_eq!(tab.current_path, None);
            assert_eq!(tab.saved_snapshot, None);
            assert_eq!(tab.history.undo_len(), 0);
        }
        assert_eq!(
            app.tabs.get(first_id).expect("first tab").current_path,
            Some(shared.clone())
        );

        // Hard protection in handle_save_action: no write, dialog remains open with error.
        app.save_dialog.error = None;
        let target = SaveTarget {
            path: shared.clone(),
            mode: SaveMode::NewFile,
            name: "shared.gridmap".to_owned(),
            format: FileFormat::V2Cbor,
        };
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: second_id,
                target,
                title: "Вторая".to_owned(),
            },
        );
        assert!(app.save_dialog.open);
        let error = app
            .save_dialog
            .error
            .clone()
            .expect("inline collision error");
        assert_eq!(error, expected);
        assert!(!app.save_dialog.overwrite_pending);
        assert_eq!(
            std::fs::read_to_string(&shared).expect("shared file readable"),
            "original-F-content",
            "colliding file must not be overwritten"
        );
        {
            let tab = app.tabs.get(second_id).expect("second tab");
            assert_eq!(tab.project, second_project_before);
            assert_eq!(tab.current_path, None);
            assert_eq!(tab.saved_snapshot, None);
            assert_eq!(tab.history.undo_len(), 0);
        }
        assert_eq!(
            app.tabs.get(first_id).expect("first tab").current_path,
            Some(shared.clone())
        );
        assert!(app.toasts.is_empty());
        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        assert!(!app.save_dialog.open);

        // Current mode of the first tab also cannot overwrite a path claimed by the second.
        app.tabs
            .get_mut(second_id)
            .expect("second tab")
            .current_path = Some(shared.clone());
        app.activate_tab(first_id);
        let first_project_before = app.tabs.get(first_id).expect("first tab").project.clone();
        app.open_save_dialog();
        assert_eq!(app.save_dialog.mode, SaveMode::Current);
        assert_eq!(app.save_dialog.other_open_paths, vec![shared.clone()]);
        let current_target = SaveTarget {
            path: shared.clone(),
            mode: SaveMode::Current,
            name: "shared.gridmap".to_owned(),
            format: FileFormat::V2Cbor,
        };
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: first_id,
                target: current_target,
                title: "Первая".to_owned(),
            },
        );
        assert!(app.save_dialog.open);
        assert!(
            app.save_dialog
                .error
                .as_deref()
                .is_some_and(|error| error.contains("уже открыт в другой вкладке"))
        );
        assert!(!app.save_dialog.overwrite_pending);
        assert_eq!(
            std::fs::read_to_string(&shared).expect("shared file readable"),
            "original-F-content"
        );
        assert_eq!(
            app.tabs.get(first_id).expect("first tab").project,
            first_project_before
        );
        assert_eq!(
            app.tabs.get(first_id).expect("first tab").current_path,
            Some(shared)
        );
        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        assert!(!app.save_dialog.open);
    }

    // ------------------------------------------------------------------
    // F-06: сессии калькулятора маршрутов на вкладку.
    // ------------------------------------------------------------------

    #[test]
    fn task11_route_calculator_sessions_follow_tabs_and_close_everywhere() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(app.route_dialogs.is_empty());
        assert!(app.route_dialog.is_none());
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        assert!(app.ui.route_calculator_open);
        assert!(app.route_dialog.is_some());
        let from = RouteNodeId::location(LocationId::from(DEMO_PASS_ID));
        let to = RouteNodeId::location(LocationId::from(DEMO_OBSERVATORY_ID));
        let routes = {
            let graph = RouteGraph::from_project(&app.tabs.get(demo_id).expect("demo tab").project);
            alternative_routes(&graph, &from, &to).expect("demo routes")
        };
        assert_eq!(routes.len(), 2);
        let selected_index = 1usize;
        let selected_ids = routes[selected_index].path_ids();
        let mut session = app.route_dialog.clone().expect("demo route dialog");
        session.tab = RouteTab::Matrix;
        session.mode = RouteNodeMode::Locations;
        session.from = Some(from);
        session.to = Some(to);
        session.routes = routes;
        session.selected = Some(selected_index);
        session.calculated = true;
        app.route_dialog = Some(session.clone());
        app.tabs
            .get_mut(demo_id)
            .expect("demo tab")
            .set_route_highlight(selected_ids.clone());

        // New project keeps the calculator open and stores the demo session per tab.
        app.apply_chrome_action(&ctx, ChromeAction::NewProject);
        let new_id = app.tabs.active_id().expect("new tab");
        assert_ne!(new_id, demo_id);
        assert!(app.ui.route_calculator_open);
        {
            let fresh = app.route_dialog.as_ref().expect("fresh dialog for new tab");
            assert_eq!(fresh.tab, RouteTab::Routes);
            assert_eq!(fresh.from, None);
            assert_eq!(fresh.to, None);
            assert!(fresh.routes.is_empty());
            assert_eq!(fresh.selected, None);
            assert!(!fresh.calculated);
        }
        assert!(app.route_dialogs.contains_key(&demo_id));
        assert!(!app.route_dialogs.contains_key(&new_id));
        {
            let highlight = app
                .tabs
                .get(demo_id)
                .expect("demo tab")
                .route_highlight
                .as_ref()
                .expect("demo highlight must stay while demo is inactive");
            assert_eq!(highlight.len(), selected_ids.len());
            for path_id in &selected_ids {
                assert!(highlight.contains(path_id));
            }
        }

        // Returning to demo restores its session and highlight, saving the new tab session.
        app.apply_chrome_action(&ctx, ChromeAction::ActivateTab(demo_id));
        assert_eq!(app.tabs.active_id(), Some(demo_id));
        assert!(app.ui.route_calculator_open);
        assert_eq!(app.route_dialog.as_ref(), Some(&session));
        assert!(!app.route_dialogs.contains_key(&demo_id));
        assert!(app.route_dialogs.contains_key(&new_id));
        let expected_highlight: std::collections::HashSet<PathId> =
            selected_ids.iter().cloned().collect();
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").route_highlight,
            Some(expected_highlight)
        );

        // Moving back to the new tab keeps demo's session stored and demo's highlight intact.
        app.apply_chrome_action(&ctx, ChromeAction::ActivateTab(new_id));
        assert_eq!(app.tabs.active_id(), Some(new_id));
        assert_eq!(
            app.route_dialog.as_ref().map(|state| state.tab),
            Some(RouteTab::Routes)
        );
        assert!(app.route_dialogs.contains_key(&demo_id));
        {
            let highlight = app
                .tabs
                .get(demo_id)
                .expect("demo tab")
                .route_highlight
                .as_ref()
                .expect("demo highlight survives tab switches");
            assert_eq!(highlight.len(), selected_ids.len());
        }

        // Closing the calculator clears sessions and highlights on every tab.
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        assert!(!app.ui.route_calculator_open);
        assert!(app.route_dialog.is_none());
        assert!(app.route_dialogs.is_empty());
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").route_highlight,
            None
        );
        assert_eq!(app.tabs.get(new_id).expect("new tab").route_highlight, None);
    }

    #[test]
    fn task11_route_calculator_close_tab_keeps_sessions_for_surviving_tabs() {
        let ctx = Context::default();
        // Closing a background tab removes only its saved session.
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        {
            let demo_state = app.route_dialog.as_mut().expect("demo session");
            demo_state.from = Some(RouteNodeId::location(LocationId::from(DEMO_PASS_ID)));
            demo_state.tab = RouteTab::Matrix;
            demo_state.calculated = true;
        }
        let demo_session = app.route_dialog.clone().expect("demo session");
        app.new_tab();
        let second_id = app.tabs.active_id().expect("second tab");
        assert_ne!(second_id, demo_id);
        {
            let second_state = app.route_dialog.as_mut().expect("second session");
            second_state.from = Some(RouteNodeId::location(LocationId::from("loc-session-b")));
            second_state.tab = RouteTab::Routes;
            second_state.calculated = true;
        }
        let second_session = app.route_dialog.clone().expect("second session");
        assert_ne!(second_session, demo_session);
        assert!(app.route_dialogs.contains_key(&demo_id));
        app.request_close_tab(&ctx, demo_id);
        assert!(app.tabs.get(demo_id).is_none());
        assert_eq!(app.tabs.active_id(), Some(second_id));
        assert!(app.ui.route_calculator_open);
        assert_eq!(app.route_dialog.as_ref(), Some(&second_session));
        assert!(app.route_dialogs.is_empty());

        // Closing the active tab restores the saved session of the new active tab.
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        {
            let demo_state = app.route_dialog.as_mut().expect("demo session");
            demo_state.from = Some(RouteNodeId::location(LocationId::from(DEMO_PASS_ID)));
            demo_state.to = Some(RouteNodeId::location(LocationId::from(DEMO_OBSERVATORY_ID)));
            demo_state.tab = RouteTab::Matrix;
            demo_state.calculated = true;
        }
        let demo_session = app.route_dialog.clone().expect("demo session");
        app.new_tab();
        let second_id = app.tabs.active_id().expect("second tab");
        {
            let second_state = app.route_dialog.as_mut().expect("second session");
            second_state.from = Some(RouteNodeId::location(LocationId::from("loc-session-b")));
            second_state.tab = RouteTab::Routes;
        }
        app.request_close_tab(&ctx, second_id);
        assert!(app.tabs.get(second_id).is_none());
        assert_eq!(app.tabs.active_id(), Some(demo_id));
        assert!(app.ui.route_calculator_open);
        assert_eq!(app.route_dialog.as_ref(), Some(&demo_session));
        assert!(app.route_dialogs.is_empty());
    }

    // ------------------------------------------------------------------
    // F-07: откат импорта при лимите локаций сохраняет существовавший ассет.
    // ------------------------------------------------------------------

    fn task11_limit_location(index: usize, id: &str, title: &str, image: AssetId) -> Location {
        Location {
            id: LocationId::from(id),
            title: title.to_owned(),
            description: String::new(),
            image,
            x: index as f32 * 10.0,
            y: 0.0,
            width: 100.0,
            aspect: 1.0,
            anchors: Vec::new(),
            z_index: 0,
            group_id: None,
            hidden: false,
            locked: false,
        }
    }

    fn task11_app_with_preexisting_asset_in_undo() -> (GridMapApp, TabId, AssetId, Vec<u8>) {
        let bytes = task11_png_bytes();
        let data_url = encode_data_url("image/png", &bytes);
        let asset_id = asset_id_for_bytes(&bytes);
        let mut assets = AssetStore::default();
        insert_image_from_bytes(&mut assets, &data_url, &bytes).expect("PNG must decode");
        let mut locations: Vec<Location> = (1..MAX_LOCATIONS)
            .map(|index| {
                task11_limit_location(
                    index,
                    &format!("loc-limit-{index}"),
                    &format!("Локация {index}"),
                    AssetId::from("asset-placeholder"),
                )
            })
            .collect();
        locations.insert(
            0,
            task11_limit_location(0, "loc-import-x", "X", asset_id.clone()),
        );
        assert_eq!(locations.len(), MAX_LOCATIONS);
        let before_delete = Project {
            title: "Лимит с X".to_owned(),
            locations,
            paths: Vec::new(),
            notes: Vec::new(),
            groups: Vec::new(),
        };
        let mut project = before_delete.clone();
        project.locations.remove(0);
        project.locations.push(task11_limit_location(
            MAX_LOCATIONS,
            "loc-filler-z",
            "Z",
            AssetId::from("asset-placeholder"),
        ));
        assert_eq!(project.locations.len(), MAX_LOCATIONS);
        let mut app = GridMapApp::new_headless_with_demo();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let mut tab = AtlasTab::with_project(tab_id, project);
        tab.assets = assets;
        assert!(tab.history.record(before_delete, &tab.project));
        assert_eq!(tab.history.undo_len(), 1);
        *app.tabs.active_mut().expect("demo tab") = tab;
        (app, tab_id, asset_id, bytes)
    }

    #[test]
    fn task11_import_limit_keeps_preexisting_asset_for_undo_sync_and_async() {
        let ctx = Context::default();
        // Synchronous import path.
        let (mut app, tab_id, asset_id, bytes) = task11_app_with_preexisting_asset_in_undo();
        let error = app
            .import_image_bytes(&bytes, "X")
            .expect_err("limit must reject sync import");
        assert!(error.contains("Достигнут лимит локаций"));
        {
            let tab = app.tabs.get(tab_id).expect("limit tab");
            assert_eq!(tab.project.locations.len(), MAX_LOCATIONS);
            assert!(
                tab.assets.contains_key(&asset_id),
                "preexisting asset must survive limit rollback"
            );
            assert!(
                tab.project
                    .locations
                    .iter()
                    .all(|location| location.id.as_str() != "loc-import-x")
            );
            assert_eq!(tab.history.undo_len(), 1);
        }
        assert!(app.toasts.is_empty());
        assert_eq!(app.active_encoding(), None);
        app.undo_active();
        {
            let tab = app.tabs.get(tab_id).expect("limit tab");
            assert_eq!(tab.history.undo_len(), 0);
            let restored = tab
                .project
                .locations
                .iter()
                .find(|location| location.id.as_str() == "loc-import-x")
                .expect("Undo restores the X location");
            assert_eq!(restored.image, asset_id);
            assert!(
                tab.assets.contains_key(&asset_id),
                "restored location keeps its existing asset"
            );
        }

        // Asynchronous import path.
        let (mut app, tab_id, asset_id, bytes) = task11_app_with_preexisting_asset_in_undo();
        let token = app
            .import_image_bytes_async(&bytes, "X async")
            .expect("existing asset must still queue decode");
        assert!(
            !app.pending_imports
                .get(&token)
                .expect("pending entry")
                .created_asset
        );
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("limit tab");
            assert_eq!(tab.project.locations.len(), MAX_LOCATIONS);
            assert!(
                tab.project
                    .locations
                    .iter()
                    .all(|location| location.id.as_str() != "loc-import-x")
            );
            assert!(
                tab.assets.contains_key(&asset_id),
                "preexisting asset must survive async limit rollback"
            );
            let asset = tab.assets.get(&asset_id).expect("existing asset");
            assert_eq!((asset.width, asset.height), (4, 4));
            assert_eq!(tab.history.undo_len(), 1);
        }
        assert!(app.pending_imports.is_empty());
        assert_eq!(
            app.active_encoding(),
            None,
            "rejected import starts no encode"
        );
        assert_eq!(app.worker_pool.active_jobs(), 0);
        let toast = app.toasts.last().expect("limit toast");
        assert_eq!(toast.kind, ToastKind::Alert);
        assert!(toast.message.contains("достигнут лимит локаций"));
        assert!(toast.message.contains("X async"));
        app.undo_active();
        {
            let tab = app.tabs.get(tab_id).expect("limit tab");
            assert_eq!(tab.history.undo_len(), 0);
            let restored = tab
                .project
                .locations
                .iter()
                .find(|location| location.id.as_str() == "loc-import-x")
                .expect("Undo restores the X location");
            assert_eq!(restored.image, asset_id);
            assert!(tab.assets.contains_key(&asset_id));
        }
    }

    // ------------------------------------------------------------------
    // F-09: Undo/Redo при активном inline-редактировании.
    // ------------------------------------------------------------------

    #[test]
    fn task11_undo_redo_during_inline_edit_cancels_draft_without_committing() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let pass_id = LocationId::from(DEMO_PASS_ID);
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Завершённое действие"
        ));
        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            assert_eq!(tab.history.undo_len(), 1);
            assert!(begin_inline_edit(
                tab,
                InlineTarget::LocationTitle(pass_id.clone())
            ));
            assert!(update_inline_edit(tab, "Черновик inline"));
            assert_eq!(task11_location(tab, DEMO_PASS_ID).title, "Черновик inline");
            assert!(tab.inline_edit.is_some());
            assert!(tab.history.in_transaction());
            assert_eq!(
                tab.history.undo_len(),
                1,
                "inline transaction is not committed yet"
            );
        }

        app.apply_chrome_action(&ctx, ChromeAction::Undo);
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert!(tab.inline_edit.is_none(), "Undo closes the inline editor");
            assert!(!tab.history.in_transaction());
            assert_eq!(
                task11_location(tab, DEMO_PASS_ID).title,
                "Старый перевал",
                "inline draft must not be committed"
            );
            assert_eq!(
                tab.project.title, DEMO_TITLE,
                "previous completed action is undone"
            );
            assert_eq!(tab.history.undo_len(), 0);
            assert_eq!(tab.history.redo_len(), 1);
        }
        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            assert!(!commit_inline_edit(tab), "cancelled draft is gone for blur");
            assert_eq!(task11_location(tab, DEMO_PASS_ID).title, "Старый перевал");
            assert_eq!(tab.project.title, DEMO_TITLE);
        }

        // Redo with a non-empty stack cancels the new inline draft, then redoes.
        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            assert!(begin_inline_edit(
                tab,
                InlineTarget::LocationTitle(pass_id.clone())
            ));
            assert!(update_inline_edit(tab, "Черновик для redo"));
            assert_eq!(
                task11_location(tab, DEMO_PASS_ID).title,
                "Черновик для redo"
            );
            assert_eq!(tab.history.redo_len(), 1);
        }
        app.apply_chrome_action(&ctx, ChromeAction::Redo);
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert!(tab.inline_edit.is_none());
            assert!(!tab.history.in_transaction());
            assert_eq!(task11_location(tab, DEMO_PASS_ID).title, "Старый перевал");
            assert_eq!(tab.project.title, "Завершённое действие");
            assert_eq!(tab.history.undo_len(), 1);
            assert_eq!(tab.history.redo_len(), 0);
        }

        // Redo with an empty redo stack still cancels the draft without committing it.
        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            assert!(begin_inline_edit(tab, InlineTarget::LocationTitle(pass_id)));
            assert!(update_inline_edit(tab, "Черновик без redo"));
        }
        app.apply_chrome_action(&ctx, ChromeAction::Redo);
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert!(tab.inline_edit.is_none());
            assert!(!tab.history.in_transaction());
            assert_eq!(task11_location(tab, DEMO_PASS_ID).title, "Старый перевал");
            assert_eq!(tab.project.title, "Завершённое действие");
            assert_eq!(tab.history.undo_len(), 1);
            assert_eq!(tab.history.redo_len(), 0);
        }
    }

    // ------------------------------------------------------------------
    // Q11-16..19: прогресс только AVIF, pending_imports, дубли в пачке.
    // ------------------------------------------------------------------

    fn task11_png_bytes_with_color(color: [u8; 4]) -> Vec<u8> {
        let image = RgbaImage::from_pixel(4, 4, Rgba(color));
        let mut cursor = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut cursor, ImageFormat::Png)
            .expect("PNG encoding must succeed");
        cursor.into_inner()
    }

    fn task11_dialog_shapes_frame(
        ctx: &Context,
        state: &mut SaveDialogState,
        tab: &mut AtlasTab,
        input: RawInput,
    ) -> (SaveDialogAction, Vec<egui::epaint::ClippedShape>) {
        let mut action = SaveDialogAction::None;
        let mut output = ctx.run_ui(input, |ui| {
            action = show_save_dialog(ui.ctx(), state, tab);
        });
        let shapes = std::mem::take(&mut output.shapes);
        output.textures_delta.clear();
        (action, shapes)
    }

    fn task11_click_dialog_label(
        ctx: &Context,
        state: &mut SaveDialogState,
        tab: &mut AtlasTab,
        label: &str,
    ) -> (SaveDialogAction, Vec<egui::epaint::ClippedShape>) {
        let _ = task11_dialog_shapes_frame(ctx, state, tab, task11_screen_input(Vec::new()));
        let (_, shapes) =
            task11_dialog_shapes_frame(ctx, state, tab, task11_screen_input(Vec::new()));
        let target = task11_text_positions(&shapes)
            .into_iter()
            .find(|(text, _, _)| text == label)
            .map(|(_, pos, size)| pos + size * 0.5)
            .unwrap_or_else(|| panic!("save dialog must paint «{label}»"));
        let now = ctx.input(|input| input.time);
        let mut press = task11_screen_input(vec![
            Event::PointerMoved(target),
            task11_pointer_button(target, true),
        ]);
        press.time = Some(now + 1.0);
        let (press_action, _) = task11_dialog_shapes_frame(ctx, state, tab, press);
        assert_eq!(press_action, SaveDialogAction::None);
        let mut release = task11_screen_input(vec![task11_pointer_button(target, false)]);
        release.time = Some(now + 1.05);
        task11_dialog_shapes_frame(ctx, state, tab, release)
    }

    fn task11_app_with_location_count(count: usize, title: &str) -> (GridMapApp, TabId) {
        let mut app = GridMapApp::new_headless_with_demo();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let project = Project {
            title: title.to_owned(),
            locations: (0..count)
                .map(|index| {
                    task11_limit_location(
                        index,
                        &format!("loc-cap-{index}"),
                        &format!("Локация {index}"),
                        AssetId::from("asset-placeholder"),
                    )
                })
                .collect(),
            paths: Vec::new(),
            notes: Vec::new(),
            groups: Vec::new(),
        };
        *app.tabs.active_mut().expect("demo tab") = AtlasTab::with_project(tab_id, project);
        (app, tab_id)
    }

    #[test]
    fn task11_encoding_status_for_uses_only_avif_progress_entries() {
        let app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let tab = app.tabs.get(demo_id).expect("demo tab");
        let mut progress = std::collections::HashMap::new();
        assert_eq!(encoding_status_for(tab, &progress), None);
        progress.insert(
            demo_id,
            EncodingProgress {
                completed: 0,
                total: 0,
            },
        );
        assert_eq!(encoding_status_for(tab, &progress), None);
        progress.insert(
            demo_id,
            EncodingProgress {
                completed: 0,
                total: 3,
            },
        );
        assert_eq!(encoding_status_for(tab, &progress), Some((0, 3)));
        progress.insert(
            demo_id,
            EncodingProgress {
                completed: 1,
                total: 3,
            },
        );
        assert_eq!(encoding_status_for(tab, &progress), Some((1, 3)));
        progress.insert(
            demo_id,
            EncodingProgress {
                completed: 2,
                total: 3,
            },
        );
        assert_eq!(encoding_status_for(tab, &progress), Some((2, 3)));
        progress.insert(
            demo_id,
            EncodingProgress {
                completed: 3,
                total: 3,
            },
        );
        assert_eq!(encoding_status_for(tab, &progress), None);
        progress.insert(
            demo_id,
            EncodingProgress {
                completed: 4,
                total: 3,
            },
        );
        assert_eq!(encoding_status_for(tab, &progress), None);
        progress.clear();
        progress.insert(
            TabId::new(999),
            EncodingProgress {
                completed: 1,
                total: 2,
            },
        );
        assert_eq!(
            encoding_status_for(tab, &progress),
            None,
            "entry of another tab is ignored"
        );
        assert!(
            tab.assets
                .values()
                .all(|asset| asset.status != AssetStatus::Encoding),
            "demo assets are not encoding; only the progress map matters"
        );
    }

    #[test]
    fn task11_async_batch_of_three_pngs_reports_encode_only_progress() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let colors = [
            [210u8, 120, 60, 255],
            [60, 180, 90, 255],
            [40, 90, 220, 255],
        ];
        let bytes: Vec<Vec<u8>> = colors
            .into_iter()
            .map(task11_png_bytes_with_color)
            .collect();
        let asset_ids: Vec<AssetId> = bytes.iter().map(|data| asset_id_for_bytes(data)).collect();
        let mut tokens = Vec::new();
        for (index, data) in bytes.iter().enumerate() {
            let token = app
                .import_image_bytes_async(data, &format!("Пакет {index}"))
                .expect("async PNG must queue");
            tokens.push(token);
        }
        assert_eq!(tokens.len(), 3);
        assert_eq!(app.pending_imports.len(), 3);
        assert_eq!(
            app.encoding.get(&tab_id),
            None,
            "decode queue is not AVIF progress"
        );
        assert_eq!(app.active_encoding(), None);
        assert_eq!(
            app.tabs
                .get(tab_id)
                .expect("demo tab")
                .project
                .locations
                .len(),
            3
        );

        // First wait: all three decode events add locations and enqueue three AVIF encodes.
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(tab.project.locations.len(), 6);
            assert_eq!(tab.history.undo_len(), 3);
            for asset_id in &asset_ids {
                let asset = tab.assets.get(asset_id).expect("imported asset");
                assert_eq!(asset.status, AssetStatus::Encoding);
                assert_eq!(asset.avif_data_url, None);
            }
        }
        assert!(app.pending_imports.is_empty());
        assert_eq!(app.active_encoding(), Some((0, 3)));
        assert_eq!(
            app.encoding.get(&tab_id).copied(),
            Some(EncodingProgress {
                completed: 0,
                total: 3,
            }),
            "decode jobs do not increment AVIF completed/total"
        );

        // Poll as encode events arrive: completed grows by one per finished encode,
        // total stays 3, and the entry is removed after the third completion.
        let mut seen = Vec::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            app.poll_worker_events(&ctx);
            if let Some(progress) = app.active_encoding()
                && seen.last().copied() != Some(progress)
            {
                seen.push(progress);
            }
            let all_ready = asset_ids.iter().all(|asset_id| {
                app.tabs
                    .get(tab_id)
                    .expect("demo tab")
                    .assets
                    .get(asset_id)
                    .is_some_and(|asset| asset.status == AssetStatus::Ready)
            });
            if all_ready
                && app.worker_pool.active_jobs() == 0
                && !app.encoding.contains_key(&tab_id)
            {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "AVIF batch did not finish in time"
            );
            std::thread::yield_now();
        }
        for (completed, total) in &seen {
            assert_eq!(*total, 3, "AVIF total must count only encode jobs");
            assert!(
                *completed < 3,
                "completed == total must remove the entry instead of reporting it"
            );
        }
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.encoding.get(&tab_id), None);
        assert!(app.encoding.is_empty());
        assert_eq!(app.worker_pool.active_jobs(), 0);
        for asset_id in &asset_ids {
            let asset = app
                .tabs
                .get(tab_id)
                .expect("demo tab")
                .assets
                .get(asset_id)
                .expect("imported asset")
                .clone();
            assert_eq!(asset.status, AssetStatus::Ready);
            assert!(asset.avif_data_url.is_some());
        }
    }

    #[test]
    fn task11_save_blocked_while_import_decodes_then_while_avif_encodes() {
        let ctx = task11_frame_ctx();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless_with_demo();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let bytes = task11_png_bytes_with_color([15, 140, 220, 255]);
        let _token = app
            .import_image_bytes_async(&bytes, "Импорт")
            .expect("async queue");
        assert_eq!(app.pending_imports.len(), 1);
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(tab_id));
        assert_eq!(app.save_dialog.pending_imports, 1);
        let expected_import = SaveDialogError::ImportInProgress.message();
        assert_eq!(
            expected_import,
            concat!(
                "Идёт импорт изображений: декодирование ещё не завершено. ",
                "Дождитесь окончания — сохранение пока недоступно."
            )
        );
        assert_eq!(
            SaveDialogError::ImportInProgress.to_string(),
            expected_import
        );
        {
            let tab = app.tabs.active().expect("demo tab");
            assert_eq!(
                plan_save(&app.save_dialog, tab),
                Err(SaveDialogError::ImportInProgress)
            );
            assert_eq!(
                plan_save_for_tabs(&app.save_dialog, tab, &app.tabs),
                Err(SaveDialogError::ImportInProgress)
            );
        }
        app.save_dialog.folder = Some(dir.path().to_path_buf());
        app.save_dialog.file_name = "blocked-import".to_owned();
        let target_path = dir.path().join("blocked-import.gridmap");
        let project_before = app.tabs.get(tab_id).expect("demo tab").project.clone();

        // Hard protection in handle_save_action even with a stale dialog state.
        app.save_dialog.overwrite_pending = true;
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id,
                target: SaveTarget {
                    path: target_path.clone(),
                    mode: SaveMode::NewFile,
                    name: "blocked-import.gridmap".to_owned(),
                    format: FileFormat::V2Cbor,
                },
                title: DEMO_TITLE.to_owned(),
            },
        );
        assert!(!target_path.exists(), "pending import must block the write");
        assert!(app.save_dialog.open);
        assert!(!app.save_dialog.overwrite_pending);
        assert_eq!(
            app.save_dialog.error.as_deref(),
            Some(expected_import.as_str())
        );
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(tab.project, project_before);
            assert_eq!(tab.current_path, None);
            assert_eq!(tab.saved_snapshot, None);
        }
        assert!(app.toasts.is_empty());

        // The dialog renders the import info box and the primary click reports the error.
        app.save_dialog.error = None;
        {
            let GridMapApp {
                save_dialog, tabs, ..
            } = &mut app;
            let tab = tabs.active_mut().expect("demo tab");
            let _ =
                task11_dialog_shapes_frame(&ctx, save_dialog, tab, task11_screen_input(Vec::new()));
            let (_, shapes) =
                task11_dialog_shapes_frame(&ctx, save_dialog, tab, task11_screen_input(Vec::new()));
            let texts: Vec<String> = task11_text_positions(&shapes)
                .into_iter()
                .map(|(text, _, _)| text)
                .collect();
            assert!(
                texts
                    .iter()
                    .any(|text| text.contains("осталось декодировать файлов — 1")),
                "import info box must be painted: {texts:?}"
            );
            let (action, _) =
                task11_click_dialog_label(&ctx, save_dialog, tab, "Создать и сохранить");
            assert_eq!(action, SaveDialogAction::None);
            let expected = format!("{expected_import} (осталось файлов: 1)");
            assert_eq!(save_dialog.error.as_deref(), Some(expected.as_str()));
            assert!(save_dialog.open);
            assert!(!save_dialog.overwrite_pending);
        }
        assert!(!target_path.exists());

        // Decode completes: pending imports end, but AVIF encoding now blocks saving.
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        assert!(app.pending_imports.is_empty());
        assert_eq!(
            app.tabs
                .get(tab_id)
                .expect("demo tab")
                .project
                .locations
                .len(),
            4
        );
        assert_eq!(app.active_encoding(), Some((0, 1)));
        app.open_save_dialog();
        assert_eq!(app.save_dialog.pending_imports, 0);
        assert_eq!(
            (
                app.save_dialog.encoding_completed,
                app.save_dialog.encoding_total
            ),
            (0, 1)
        );
        app.save_dialog.folder = Some(dir.path().to_path_buf());
        app.save_dialog.file_name = "blocked-import".to_owned();
        {
            let tab = app.tabs.active().expect("demo tab");
            assert_eq!(
                plan_save(&app.save_dialog, tab),
                Err(SaveDialogError::EncodingInProgress)
            );
        }
        {
            let GridMapApp {
                save_dialog, tabs, ..
            } = &mut app;
            let tab = tabs.active_mut().expect("demo tab");
            let (action, _) =
                task11_click_dialog_label(&ctx, save_dialog, tab, "Создать и сохранить");
            assert_eq!(action, SaveDialogAction::None);
            let error = save_dialog.error.clone().expect("encoding inline error");
            assert!(error.contains("Идёт кодирование изображений в AVIF"));
            assert!(
                error.contains("(0 из 1)"),
                "progress suffix expected: {error}"
            );
            assert!(save_dialog.open);
        }
        assert!(!target_path.exists());

        // AVIF encoding completes: saving is available again.
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        assert_eq!(app.active_encoding(), None);
        assert!(app.encoding.is_empty());
        app.open_save_dialog();
        assert_eq!(app.save_dialog.pending_imports, 0);
        assert_eq!(
            (
                app.save_dialog.encoding_completed,
                app.save_dialog.encoding_total
            ),
            (0, 0)
        );
        app.save_dialog.folder = Some(dir.path().to_path_buf());
        app.save_dialog.file_name = "blocked-import".to_owned();
        let action = {
            let GridMapApp {
                save_dialog, tabs, ..
            } = &mut app;
            let tab = tabs.active_mut().expect("demo tab");
            assert!(
                plan_save(save_dialog, tab).is_ok(),
                "saving must be allowed after import and encode complete"
            );
            let (action, _) =
                task11_click_dialog_label(&ctx, save_dialog, tab, "Создать и сохранить");
            action
        };
        let SaveDialogAction::Save { target, title, .. } = action else {
            panic!("expected Save after imports finish, got {action:?}");
        };
        assert_eq!(target.path, target_path);
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id,
                target,
                title,
            },
        );
        assert!(
            target_path.is_file(),
            "saving must succeed after progress finishes"
        );
        assert!(!app.save_dialog.open);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(tab.current_path, Some(target_path.clone()));
            assert_eq!(tab.save_state(), SaveState::Saved);
            assert_eq!(tab.project.locations.len(), 4);
        }
    }

    #[test]
    fn task11_duplicate_pending_imports_at_limit_keep_asset_until_last_failure() {
        let ctx = Context::default();
        let (mut app, tab_id) = task11_app_with_location_count(MAX_LOCATIONS, "Лимит");
        let bytes = task11_png_bytes_with_color([12, 200, 80, 255]);
        let asset_id = asset_id_for_bytes(&bytes);
        let first = app
            .import_image_bytes_async(&bytes, "Первая X")
            .expect("first queue");
        let second = app
            .import_image_bytes_async(&bytes, "Вторая X")
            .expect("second queue");
        assert_ne!(first, second);
        assert_eq!(app.pending_imports.len(), 2);
        assert!(
            app.pending_imports
                .values()
                .all(|pending| pending.asset_id == asset_id)
        );
        assert_eq!(
            app.pending_imports
                .values()
                .filter(|pending| pending.created_asset)
                .count(),
            1,
            "only the first of two identical pending imports created the asset"
        );
        {
            let tab = app.tabs.get(tab_id).expect("limit tab");
            assert_eq!(tab.project.locations.len(), MAX_LOCATIONS);
            assert_eq!(
                tab.assets.get(&asset_id).expect("pending asset").status,
                AssetStatus::Pending
            );
        }
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("limit tab");
            assert_eq!(
                tab.project.locations.len(),
                MAX_LOCATIONS,
                "both imports are rejected at the limit"
            );
            assert_eq!(tab.history.undo_len(), 0);
            assert!(
                !tab.assets.contains_key(&asset_id),
                "created asset is removed only after the last pending import fails"
            );
        }
        assert!(app.pending_imports.is_empty());
        assert!(app.encoding.is_empty());
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.worker_pool.active_jobs(), 0);
        let messages: Vec<&str> = app
            .toasts
            .iter()
            .map(|toast| toast.message.as_str())
            .collect();
        assert_eq!(messages.len(), 2, "both failures must toast: {messages:?}");
        assert!(
            messages
                .iter()
                .all(|message| message.contains("достигнут лимит локаций"))
        );
        assert!(messages.iter().any(|message| message.contains("Первая X")));
        assert!(messages.iter().any(|message| message.contains("Вторая X")));
        assert!(
            app.toasts
                .iter()
                .all(|toast| toast.kind == ToastKind::Alert)
        );
    }

    #[test]
    fn task11_duplicate_pending_imports_with_one_free_slot_keep_referenced_asset() {
        let ctx = Context::default();
        let (mut app, tab_id) = task11_app_with_location_count(MAX_LOCATIONS - 1, "Почти лимит");
        let bytes = task11_png_bytes_with_color([20, 30, 200, 255]);
        let asset_id = asset_id_for_bytes(&bytes);
        let _first = app
            .import_image_bytes_async(&bytes, "Первая X")
            .expect("first queue");
        let _second = app
            .import_image_bytes_async(&bytes, "Вторая X")
            .expect("second queue");
        assert_eq!(app.pending_imports.len(), 2);
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("limit tab");
            assert_eq!(
                tab.project.locations.len(),
                MAX_LOCATIONS,
                "exactly one duplicate fits into the free slot"
            );
            assert_eq!(tab.history.undo_len(), 1);
            let added = tab.project.locations.last().expect("added location");
            assert!(added.title == "Первая X" || added.title == "Вторая X");
            assert_eq!(added.image, asset_id);
            let asset = tab.assets.get(&asset_id).expect("referenced asset stays");
            assert_eq!(
                asset.status,
                AssetStatus::Encoding,
                "added location starts AVIF encoding"
            );
        }
        assert!(app.pending_imports.is_empty());
        assert_eq!(app.active_encoding(), Some((0, 1)));
        let limit_toast = app.toasts.last().expect("failed duplicate toast");
        assert_eq!(limit_toast.kind, ToastKind::Alert);
        assert!(limit_toast.message.contains("достигнут лимит локаций"));
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        let asset = app
            .tabs
            .get(tab_id)
            .expect("limit tab")
            .assets
            .get(&asset_id)
            .expect("asset")
            .clone();
        assert_eq!(asset.status, AssetStatus::Ready);
        assert!(asset.avif_data_url.is_some());
        assert_eq!(app.active_encoding(), None);
        assert!(app.encoding.is_empty());
    }

    #[test]
    fn task11_async_import_missing_asset_toasts_unavailable() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let bytes = task11_png_bytes_with_color([90, 90, 90, 255]);
        let asset_id = asset_id_for_bytes(&bytes);
        let token = app
            .import_image_bytes_async(&bytes, "Пропавший")
            .expect("queue");
        assert!(app.pending_imports.contains_key(&token));
        {
            let tab = app.tabs.get_mut(tab_id).expect("demo tab");
            let removed = tab.assets.remove(&asset_id);
            assert!(removed.is_some(), "asset existed before forced removal");
        }
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(
                tab.project.locations.len(),
                3,
                "no location is added for the unavailable asset"
            );
            assert_eq!(tab.history.undo_len(), 0);
            assert!(!tab.assets.contains_key(&asset_id));
        }
        assert!(app.pending_imports.is_empty());
        assert_eq!(app.active_encoding(), None);
        assert!(app.encoding.is_empty());
        assert_eq!(app.worker_pool.active_jobs(), 0);
        let toast = app.toasts.last().expect("missing asset must alert");
        assert_eq!(toast.kind, ToastKind::Alert);
        assert!(toast.message.contains("изображение недоступно"));
        assert!(toast.message.contains("Пропавший"));
    }

    // ------------------------------------------------------------------
    // Строгий тёмный редизайн: раскладка, панели, статус-бар, прогресс
    // ------------------------------------------------------------------

    fn task11_raw_size(width: f32, height: f32, events: Vec<Event>, time: Option<f64>) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, height))),
            events,
            time,
            ..RawInput::default()
        }
    }

    fn task11_rects_with_fill(
        shapes: &[egui::epaint::ClippedShape],
        fill: egui::Color32,
    ) -> Vec<Rect> {
        let mut out = Vec::new();
        for clipped in shapes {
            task11_visit_shape(&clipped.shape, &mut |shape| {
                if let egui::Shape::Rect(rect) = shape
                    && rect.fill == fill
                {
                    out.push(rect.rect);
                }
            });
        }
        out
    }

    fn task11_app_click_with(
        ctx: &Context,
        app: &mut GridMapApp,
        width: f32,
        height: f32,
        pos: Pos2,
    ) -> Vec<egui::epaint::ClippedShape> {
        let now = ctx.input(|input| input.time);
        let press = task11_raw_size(
            width,
            height,
            vec![Event::PointerMoved(pos), task11_pointer_button(pos, true)],
            Some(now + 1.0),
        );
        let _ = task11_app_frame(ctx, app, press);
        let release = task11_raw_size(
            width,
            height,
            vec![task11_pointer_button(pos, false)],
            Some(now + 1.05),
        );
        task11_app_frame(ctx, app, release)
    }

    fn task11_click_app_text_with(
        ctx: &Context,
        app: &mut GridMapApp,
        width: f32,
        height: f32,
        label: &str,
        y_min: f32,
        y_max: f32,
    ) -> Vec<egui::epaint::ClippedShape> {
        let input = || task11_raw_size(width, height, Vec::new(), None);
        let _ = task11_app_frame(ctx, app, input());
        let shapes = task11_app_frame(ctx, app, input());
        let target = task11_text_positions(&shapes)
            .into_iter()
            .find(|(text, pos, size)| {
                text == label && {
                    let center_y = pos.y + size.y * 0.5;
                    center_y >= y_min && center_y <= y_max
                }
            })
            .map(|(_, pos, size)| pos + size * 0.5)
            .unwrap_or_else(|| panic!("App frame must paint «{label}» in band {y_min}..{y_max}"));
        task11_app_click_with(ctx, app, width, height, target)
    }

    #[test]
    fn redesign_app_ui_layout_matches_three_window_sizes_and_hides_inspector() {
        let palette = crate::theme::palette();
        for (width, height, inspector_w) in [
            (1440.0_f32, 900.0_f32, 360.0_f32),
            (1280.0, 800.0, 320.0),
            (1100.0, 700.0, 320.0),
        ] {
            let ctx = task11_frame_ctx();
            let mut app = GridMapApp::new_headless_with_demo();
            assert!(
                app.app_icon.is_none(),
                "headless app must not need an icon texture"
            );
            let input = || task11_raw_size(width, height, Vec::new(), None);
            let _ = task11_app_frame(&ctx, &mut app, input());
            let shapes = task11_app_frame(&ctx, &mut app, input());

            // Canvas viewport: top bars 32+48, dock 48, status bar 28, inspector 360/320.
            let expected =
                Rect::from_min_max(pos2(48.0, 80.0), pos2(width - inspector_w, height - 28.0));
            assert_eq!(
                app.last_viewport, expected,
                "canvas viewport at {width}x{height}"
            );
            assert!(app.ui.inspector_open);
            assert_eq!(app.ui.encoding, None);

            let chrome = task11_rects_with_fill(&shapes, palette.chrome);
            assert!(
                chrome.iter().any(|rect| {
                    rect.top().abs() <= 0.5
                        && (rect.height() - 32.0).abs() <= 0.5
                        && (rect.width() - width).abs() <= 0.5
                }),
                "window chrome must be a {width}x32 surface: {chrome:?}"
            );
            assert!(
                chrome.iter().any(|rect| {
                    (rect.top() - 32.0).abs() <= 0.5
                        && (rect.height() - 48.0).abs() <= 0.5
                        && (rect.width() - width).abs() <= 0.5
                }),
                "document bar must be a {width}x48 surface: {chrome:?}"
            );

            let panel = task11_rects_with_fill(&shapes, palette.panel);
            let body_height = height - 108.0;
            assert!(
                panel.iter().any(|rect| {
                    rect.left().abs() <= 0.5
                        && (rect.top() - 80.0).abs() <= 0.5
                        && (rect.width() - 48.0).abs() <= 0.5
                        && (rect.height() - body_height).abs() <= 0.5
                }),
                "tool dock must be a 48x{body_height} panel at (0,80): {panel:?}"
            );
            assert!(
                panel.iter().any(|rect| {
                    rect.left().abs() <= 0.5
                        && (rect.top() - (height - 28.0)).abs() <= 0.5
                        && (rect.width() - width).abs() <= 0.5
                        && (rect.height() - 28.0).abs() <= 0.5
                }),
                "status bar must be a {width}x28 panel at the bottom: {panel:?}"
            );
            assert!(
                panel.iter().any(|rect| {
                    (rect.left() - (width - inspector_w)).abs() <= 0.5
                        && (rect.top() - 80.0).abs() <= 0.5
                        && (rect.width() - inspector_w).abs() <= 0.5
                        && (rect.height() - body_height).abs() <= 0.5
                }),
                "inspector must be a {inspector_w}x{body_height} panel at the right: {panel:?}"
            );
            let viewport_rects = task11_rects_with_fill(&shapes, palette.viewport);
            assert!(
                viewport_rects
                    .iter()
                    .any(|rect| rect.min.distance(expected.min) <= 1.0
                        && rect.max.distance(expected.max) <= 1.0),
                "canvas viewport surface must match {expected:?}: {viewport_rects:?}"
            );

            let texts = task11_text_positions(&shapes);
            let find_band = |predicate: &dyn Fn(&str) -> bool, y_min: f32, y_max: f32| {
                texts.iter().find(|(text, pos, size)| {
                    predicate(text) && {
                        let center_y = pos.y + size.y * 0.5;
                        center_y >= y_min && center_y <= y_max
                    }
                })
            };
            let top_band = (32.0, 80.0);
            let bottom_band = (height - 28.0, height);
            let status_label = status_text(app.tabs.active().expect("demo tab"));
            let title = find_band(
                &|text| text.starts_with("Земли Семи"),
                top_band.0,
                top_band.1,
            )
            .expect("top bar must paint the atlas title");
            let status = find_band(&|text| text == status_label, top_band.0, top_band.1)
                .expect("top bar must paint the save status");
            let load = find_band(&|text| text == "Загрузить", top_band.0, top_band.1)
                .expect("top bar must paint «Загрузить»");
            let save = find_band(&|text| text == "Сохранить", top_band.0, top_band.1)
                .expect("top bar must paint «Сохранить»");
            for (label, (_, pos, size)) in [
                ("title", title),
                ("status", status),
                ("Загрузить", load),
                ("Сохранить", save),
            ] {
                let center_y = pos.y + size.y * 0.5;
                assert!(
                    (32.0..=80.0).contains(&center_y),
                    "top bar «{label}» must sit in the 48 px document bar, got center y {center_y}"
                );
            }
            assert!(
                title.1.x + title.2.x <= status.1.x - 6.0,
                "title must not overlap the status pill at {width}px: title={:?} status={:?}",
                (title.1, title.2),
                (status.1, status.2)
            );
            assert!(
                status.1.x + status.2.x <= load.1.x - 6.0,
                "status pill must not overlap «Загрузить» at {width}px"
            );
            assert!(
                save.1.x >= 0.0 && save.1.x + save.2.x <= width,
                "«Сохранить» must stay inside the window at {width}px"
            );
            // Compact (< 1240 px) hides the toggle labels but keeps action labels.
            let inspector_in_top_bar = texts.iter().any(|(text, pos, size)| {
                text == "Инспектор" && {
                    let center_y = pos.y + size.y * 0.5;
                    (32.0..=80.0).contains(&center_y)
                }
            });
            if width >= 1240.0 {
                assert!(
                    inspector_in_top_bar,
                    "wide top bar must paint the «Инспектор» toggle label"
                );
                assert!(
                    find_band(&|text| text == "Калькулятор", top_band.0, top_band.1).is_some(),
                    "wide top bar must paint the «Калькулятор» toggle label"
                );
            } else {
                assert!(
                    !inspector_in_top_bar,
                    "compact top bar must hide the toggle labels"
                );
            }
            // Zoom readout stays inside the bottom 28 px status bar.
            let zoom_text = format!(
                "{}%",
                (app.tabs.active().expect("demo tab").camera.zoom * 100.0).round() as i32
            );
            let zoom = find_band(&|text| text == zoom_text, bottom_band.0, bottom_band.1)
                .unwrap_or_else(|| panic!("status bar must paint zoom {zoom_text}"));
            let zoom_center_y = zoom.1.y + zoom.2.y * 0.5;
            assert!(
                zoom_center_y >= height - 28.0 && zoom_center_y <= height,
                "zoom readout must be inside the 28 px status bar, got y {zoom_center_y}"
            );
            let hint = find_band(
                &|text| text.starts_with("Тяните карточки"),
                bottom_band.0,
                bottom_band.1,
            )
            .expect("status bar must paint the active tool hint");
            let hint_center_y = hint.1.y + hint.2.y * 0.5;
            assert!(
                hint_center_y >= height - 28.0 && hint_center_y <= height,
                "tool hint must be inside the status bar, got y {hint_center_y}"
            );
            assert!(
                hint.1.x + hint.2.x <= zoom.1.x,
                "tool hint must not overlap zoom controls"
            );

            // Hiding the inspector returns its width to the canvas.
            app.apply_chrome_action(&ctx, ChromeAction::ToggleInspector);
            assert!(!app.ui.inspector_open);
            let _ = task11_app_frame(&ctx, &mut app, input());
            assert_eq!(
                app.last_viewport,
                Rect::from_min_max(pos2(48.0, 80.0), pos2(width, height - 28.0)),
                "hidden inspector must expand the canvas to the right edge at {width}px"
            );
            app.apply_chrome_action(&ctx, ChromeAction::ToggleInspector);
            let _ = task11_app_frame(&ctx, &mut app, input());
            assert_eq!(app.last_viewport, expected);
        }
    }

    #[test]
    fn redesign_app_ui_status_bar_shows_avif_progress_and_hides_it_from_top_bar() {
        let ctx = task11_frame_ctx();
        let mut app = GridMapApp::new_headless_with_demo();
        let tab_id = app.tabs.active_id().expect("demo tab");
        app.encoding.insert(
            tab_id,
            EncodingProgress {
                completed: 2,
                total: 5,
            },
        );
        let _ = task11_app_frame(&ctx, &mut app, task11_screen_input(Vec::new()));
        let shapes = task11_app_frame(&ctx, &mut app, task11_screen_input(Vec::new()));
        let texts = task11_text_positions(&shapes);
        let progress = texts
            .iter()
            .find(|(text, _, _)| text == "AVIF 2 из 5")
            .expect("status bar must paint AVIF progress");
        let progress_center_y = progress.1.y + progress.2.y * 0.5;
        assert!(
            (872.0..=900.0).contains(&progress_center_y),
            "AVIF progress must sit in the 28 px bottom status bar, got {progress_center_y}"
        );
        assert!(
            !texts.iter().any(|(text, pos, size)| {
                text.contains("AVIF")
                    && pos.y + size.y * 0.5 >= 32.0
                    && pos.y + size.y * 0.5 <= 80.0
            }),
            "AVIF progress must not be painted in the document bar: {texts:?}"
        );
        let zoom_text = format!(
            "{}%",
            (app.tabs.active().expect("demo tab").camera.zoom * 100.0).round() as i32
        );
        let zoom = texts
            .iter()
            .find(|(text, _, _)| text == &zoom_text)
            .expect("zoom readout must be painted");
        assert!(
            progress.1.x + progress.2.x <= zoom.1.x,
            "AVIF progress must stay left of the zoom readout"
        );
        let hint = texts
            .iter()
            .find(|(text, _, _)| text.starts_with("Тяните карточки"))
            .expect("tool hint must be painted");
        assert!(
            hint.1.x + hint.2.x <= progress.1.x - 6.0,
            "tool hint must be clipped before AVIF progress: hint right {}, progress left {}",
            hint.1.x + hint.2.x,
            progress.1.x
        );
        let status = status_text(app.tabs.active().expect("demo tab"));
        assert!(
            texts.iter().any(|(text, _, _)| &**text == status),
            "save status must stay in the document bar"
        );
        assert_eq!(app.tabs.active().expect("demo tab").history.undo_len(), 0);
    }

    #[test]
    fn redesign_app_ui_toggles_and_inspector_hide_commits_draft() {
        let ctx = task11_frame_ctx();
        let palette = crate::theme::palette();
        let mut app = GridMapApp::new_headless_with_demo();
        let width = 1440.0_f32;
        let height = 900.0_f32;
        {
            let tab = app.tabs.active_mut().expect("demo tab");
            tab.selection = Selection::Location(LocationId::from(DEMO_PASS_ID));
        }
        let input = || task11_raw_size(width, height, Vec::new(), None);
        let _ = task11_app_frame(&ctx, &mut app, input());
        let initial_shapes = task11_app_frame(&ctx, &mut app, input());
        let field_rects: Vec<Rect> = {
            let mut rects = task11_rects_with_fill(&initial_shapes, palette.input_bg);
            rects.retain(|rect| {
                rect.width() > 100.0
                    && ((rect.height() - crate::theme::FIELD_HEIGHT).abs() <= 0.5
                        || rect.height() >= 60.0)
            });
            rects.sort_by(|a, b| a.top().total_cmp(&b.top()));
            rects
        };
        assert!(!field_rects.is_empty(), "inspector title field must render");
        let title_rect = field_rects[0];

        // Top bar toggle opens the calculator without changing the canvas viewport.
        let _ =
            task11_click_app_text_with(&ctx, &mut app, width, height, "Калькулятор", 32.0, 80.0);
        assert!(app.ui.route_calculator_open);
        assert!(app.route_dialog.is_some());
        let shapes = task11_app_frame(&ctx, &mut app, input());
        let texts: Vec<String> = task11_text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        assert!(
            texts.iter().any(|text| text == "Калькулятор маршрутов"),
            "calculator floating window must be painted: {texts:?}"
        );
        assert_eq!(
            app.last_viewport,
            Rect::from_min_max(pos2(48.0, 80.0), pos2(1080.0, 872.0)),
            "floating calculator must not change the canvas viewport"
        );

        // Click the location title field and type a draft.
        let _ = task11_app_click_with(&ctx, &mut app, width, height, title_rect.center());
        let now = ctx.input(|input| input.time);
        let select_all = task11_raw_size(
            width,
            height,
            vec![task11_key_event(Key::A, true, false, Modifiers::COMMAND)],
            Some(now + 2.0),
        );
        let _ = task11_app_frame(&ctx, &mut app, select_all);
        let typed = task11_raw_size(
            width,
            height,
            vec![Event::Text("Свёрнутый перевал".to_owned())],
            Some(now + 2.05),
        );
        let _ = task11_app_frame(&ctx, &mut app, typed);
        assert_eq!(
            task11_location(app.tabs.active().expect("demo tab"), DEMO_PASS_ID).title,
            "Старый перевал",
            "draft must not commit until blur/collapse"
        );
        assert_eq!(app.tabs.active().expect("demo tab").history.undo_len(), 0);

        // Hide-inspector button in its 40 px header commits the draft and hides the panel.
        let density = crate::theme::InspectorDensity::for_window_width(width);
        let hide_pos = pos2(
            width - (density.side_padding - 8.0).max(4.0) - 16.0,
            80.0 + 20.0,
        );
        let _ = task11_app_click_with(&ctx, &mut app, width, height, hide_pos);
        assert!(
            !app.ui.inspector_open,
            "collapse button must hide the inspector"
        );
        assert_eq!(
            task11_location(app.tabs.active().expect("demo tab"), DEMO_PASS_ID).title,
            "Свёрнутый перевал",
            "hide_requested must commit the pending title draft"
        );
        assert_eq!(app.tabs.active().expect("demo tab").history.undo_len(), 1);
        let shapes = task11_app_frame(&ctx, &mut app, input());
        assert_eq!(
            app.last_viewport,
            Rect::from_min_max(pos2(48.0, 80.0), pos2(width, height - 28.0)),
            "hidden inspector must give its width to the canvas"
        );
        assert!(
            !task11_text_positions(&shapes)
                .iter()
                .any(|(text, _, _)| text == "Название и описание"),
            "hidden inspector must not paint its sections"
        );

        // Reopening the inspector from the top bar restores the 360 px panel.
        let _ = task11_click_app_text_with(&ctx, &mut app, width, height, "Инспектор", 32.0, 80.0);
        assert!(app.ui.inspector_open);
        let _ = task11_app_frame(&ctx, &mut app, input());
        assert_eq!(
            app.last_viewport,
            Rect::from_min_max(pos2(48.0, 80.0), pos2(1080.0, 872.0)),
            "reopened inspector must reserve its width again"
        );
    }
}

// ======================================================================
// QA (ресурсный ресайз заметок): действия, история и отмена
// ======================================================================

mod note_resize_qa_tests {
    use super::*;

    fn long_text() -> String {
        "Длинный текст заметки для проверки переносов и требуемой высоты. ".repeat(10)
    }

    #[test]
    fn qa_resize_note_clamps_validates_noop_and_single_history() {
        let mut tab = self::tab();
        let id = note_id("note-1");
        let original = find_note(&tab, "note-1").clone();
        let original_required = note_height(&original);
        tab.selection = Selection::Note(id.clone());
        tab.history.clear();

        // Явный ресайз: ширина и высота меняются, позиция и текст — нет.
        assert!(resize_note(&mut tab, &id, 360.0, Some(260.0)));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, 360.0);
            assert_eq!(note.height, Some(260.0));
            assert_eq!((note.x, note.y), (original.x, original.y));
            assert_eq!(note.title, original.title);
            assert_eq!(note.text, original.text);
            assert_close(note_height(note), 260.0);
        }
        assert_eq!(tab.history.undo_len(), 1);
        assert_eq!(tab.history.redo_len(), 0);

        // Повтор тех же размеров — no-op без записи истории.
        assert!(!resize_note(&mut tab, &id, 360.0, Some(260.0)));
        assert_eq!(tab.history.undo_len(), 1);

        // Клампы min/max для ширины и явной высоты.
        assert!(resize_note(&mut tab, &id, 10.0, Some(10.0)));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, MIN_NOTE_WIDTH);
            assert_eq!(note.height, Some(MIN_NOTE_HEIGHT));
            assert!(
                note_height(note) >= original_required - 1.0e-3,
                "эффективная высота не ниже требуемой"
            );
            assert_close(note_height(note), original_required.max(MIN_NOTE_HEIGHT));
        }
        assert_eq!(tab.history.undo_len(), 2);

        assert!(resize_note(&mut tab, &id, 10_000.0, Some(10_000.0)));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, MAX_NOTE_WIDTH);
            assert_eq!(note.height, Some(MAX_NOTE_HEIGHT));
            assert_close(note_height(note), MAX_NOTE_HEIGHT);
        }
        assert_eq!(tab.history.undo_len(), 3);

        // Явная высота меньше требуемой: карточка всё равно не ниже требуемой.
        assert!(resize_note(
            &mut tab,
            &id,
            NOTE_DEFAULT_WIDTH,
            Some(MIN_NOTE_HEIGHT)
        ));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.height, Some(MIN_NOTE_HEIGHT));
            assert_close(note_height(note), original_required.max(MIN_NOTE_HEIGHT));
        }
        assert_eq!(tab.history.undo_len(), 4);

        // None возвращает автоматическую высоту.
        assert!(resize_note(&mut tab, &id, NOTE_DEFAULT_WIDTH, None));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, NOTE_DEFAULT_WIDTH);
            assert_eq!(note.height, None);
            assert_eq!(*note, original);
        }
        assert_eq!(tab.history.undo_len(), 5);

        // Неконечные значения и отсутствующая заметка отклоняются без истории.
        for (width, height) in [
            (f32::NAN, None),
            (f32::INFINITY, None),
            (f32::NEG_INFINITY, None),
            (300.0, Some(f32::NAN)),
            (300.0, Some(f32::INFINITY)),
            (300.0, Some(f32::NEG_INFINITY)),
        ] {
            assert!(
                !resize_note(&mut tab, &id, width, height),
                "width={width}, height={height:?} must be rejected"
            );
        }
        assert!(!resize_note(&mut tab, &note_id("missing"), 300.0, None));
        assert_eq!(tab.history.undo_len(), 5);
        assert_eq!(*find_note(&tab, "note-1"), original);

        // Undo/Redo — по одной записи на ресайз.
        assert!(tab.undo());
        assert_eq!(find_note(&tab, "note-1").height, Some(MIN_NOTE_HEIGHT));
        assert_eq!(find_note(&tab, "note-1").width, NOTE_DEFAULT_WIDTH);
        assert_eq!(tab.history.undo_len(), 4);
        assert_eq!(tab.history.redo_len(), 1);
        assert!(tab.undo());
        assert_eq!(find_note(&tab, "note-1").width, MAX_NOTE_WIDTH);
        assert_eq!(find_note(&tab, "note-1").height, Some(MAX_NOTE_HEIGHT));
        assert!(tab.redo());
        assert_eq!(find_note(&tab, "note-1").height, Some(MIN_NOTE_HEIGHT));
        assert!(tab.redo());
        assert_eq!(*find_note(&tab, "note-1"), original);
        assert_eq!(tab.history.redo_len(), 0);
    }

    #[test]
    fn qa_begin_note_resize_drag_clamps_required_height_and_is_one_history_entry() {
        let mut tab = self::tab();
        let id = note_id("note-1");
        tab.project.notes[0].text = long_text();
        let original = find_note(&tab, "note-1").clone();
        let start_height = note_height(&original);
        let initial_required = note_height(&original);
        assert_eq!(original.height, None);
        tab.selection = Selection::Note(id.clone());
        tab.history.clear();

        assert!(begin_note_resize(&mut tab, &id, start_height));
        {
            let session = tab.drag.as_ref().expect("drag session");
            assert_eq!(session.kind, DragKind::ResizeNote(id.clone()));
            assert_close(session.start_height, start_height);
            assert!(!session.moved);
        }
        assert!(tab.history.in_transaction());

        // Второй begin во время активного drag отклоняется.
        assert!(!begin_note_resize(&mut tab, &id, start_height));
        assert!(!begin_drag(&mut tab, DragKind::ResizeNote(id.clone())));

        // Суммарная дельта: ширина от исходной, высота — от start_height, не ниже требуемой.
        assert!(update_drag(&mut tab, 100.0, 50.0));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, NOTE_DEFAULT_WIDTH + 100.0);
            assert_eq!(note.height, Some(start_height + 50.0));
            assert_eq!((note.x, note.y), (original.x, original.y));
            let auto = Note {
                width: note.width,
                height: None,
                ..note.clone()
            };
            assert!(note_height(note) >= note_height(&auto) - 1.0e-3);
        }
        // Повтор с той же суммарной дельтой не накапливает дрейф.
        assert!(update_drag(&mut tab, 100.0, 50.0));
        assert_eq!(find_note(&tab, "note-1").width, NOTE_DEFAULT_WIDTH + 100.0);
        assert_eq!(find_note(&tab, "note-1").height, Some(start_height + 50.0));

        // Сильное сужение: ширина clamp MIN, высота вырастает до требуемой.
        assert!(update_drag(&mut tab, -10_000.0, -10_000.0));
        let narrow_required = {
            let mut auto = original.clone();
            auto.width = MIN_NOTE_WIDTH;
            auto.height = None;
            note_height(&auto)
        };
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, MIN_NOTE_WIDTH);
            assert!(
                note.height.expect("explicit height") >= narrow_required - 1.0e-3,
                "height {} must be at least required {}",
                note.height.unwrap(),
                narrow_required
            );
            assert!(
                narrow_required > initial_required,
                "narrow note needs more lines"
            );
            assert_close(note_height(note), narrow_required);
        }

        // Сильное расширение/растяжение: клампы MAX_NOTE_WIDTH/MAX_NOTE_HEIGHT.
        assert!(update_drag(&mut tab, 10_000.0, 10_000.0));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, MAX_NOTE_WIDTH);
            assert_eq!(note.height, Some(MAX_NOTE_HEIGHT));
        }

        // Возврат к минимуму: высота снова не ниже требуемой для узкой ширины.
        assert!(update_drag(&mut tab, -10_000.0, -10_000.0));
        let final_width = find_note(&tab, "note-1").width;
        let final_height = find_note(&tab, "note-1").height;
        assert_eq!(final_width, MIN_NOTE_WIDTH);
        assert_close(final_height.expect("explicit height"), narrow_required);

        // Конец drag: ровно одна запись истории на всю сессию.
        assert!(end_drag(&mut tab));
        assert!(tab.drag.is_none());
        assert!(!tab.history.in_transaction());
        assert_eq!(tab.history.undo_len(), 1);
        assert_eq!(tab.history.redo_len(), 0);

        assert!(tab.undo());
        assert_eq!(*find_note(&tab, "note-1"), original);
        assert_eq!(tab.history.undo_len(), 0);
        assert!(tab.redo());
        assert_eq!(find_note(&tab, "note-1").width, final_width);
        assert_eq!(find_note(&tab, "note-1").height, final_height);
        assert_eq!(tab.history.undo_len(), 1);
        assert!(!end_drag(&mut tab), "no active drag after end");
    }

    #[test]
    fn qa_begin_note_resize_rejects_invalid_state_and_cancel_restores() {
        let mut tab = self::tab();
        let id = note_id("note-1");
        let original = tab.project.clone();
        tab.selection = Selection::Note(id.clone());
        tab.history.clear();

        // Неконечная стартовая высота / отсутствующая заметка / чужой drag.
        assert!(!begin_note_resize(&mut tab, &id, f32::NAN));
        assert!(!begin_note_resize(&mut tab, &id, f32::INFINITY));
        assert!(!begin_note_resize(&mut tab, &note_id("missing"), 120.0));
        assert!(tab.drag.is_none());
        assert!(!tab.history.in_transaction());
        assert_eq!(tab.history.undo_len(), 0);

        // Активное inline-редактирование блокирует начало ресайза заметки.
        assert!(begin_inline_edit(
            &mut tab,
            InlineTarget::NoteTitle(id.clone())
        ));
        assert!(!begin_note_resize(&mut tab, &id, 120.0));
        assert!(tab.drag.is_none());
        assert!(tab.inline_edit.is_some());
        let _ = cancel_inline_edit(&mut tab);
        assert!(tab.inline_edit.is_none());
        assert!(!tab.history.in_transaction());

        // Drag без движения завершается no-op и не пишет историю.
        let estimated_height = note_height(find_note(&tab, "note-1"));
        assert!(begin_note_resize(&mut tab, &id, estimated_height));
        assert!(!end_drag(&mut tab));
        assert_eq!(tab.history.undo_len(), 0);
        assert_eq!(tab.project, original);

        // Esc/cancel_drag после изменения восстанавливает проект и не пишет историю.
        assert!(begin_note_resize(&mut tab, &id, estimated_height));
        assert!(update_drag(&mut tab, 80.0, 40.0));
        assert_ne!(tab.project, original);
        assert!(cancel_drag(&mut tab));
        assert_eq!(tab.project, original);
        assert!(tab.drag.is_none());
        assert!(!tab.history.in_transaction());
        assert_eq!(tab.history.undo_len(), 0);
        assert_eq!(tab.history.redo_len(), 0);
        assert!(!cancel_drag(&mut tab), "double cancel is a no-op");

        // begin_drag(ResizeNote) тоже работает и берёт стартовую высоту из геометрии.
        let estimated = note_height(find_note(&tab, "note-1"));
        assert!(begin_drag(&mut tab, DragKind::ResizeNote(id.clone())));
        assert_close(tab.drag.as_ref().expect("drag").start_height, estimated);
        assert!(update_drag(&mut tab, 20.0, 10.0));
        assert_eq!(find_note(&tab, "note-1").width, NOTE_DEFAULT_WIDTH + 20.0);
        assert!(cancel_drag(&mut tab));
        assert_eq!(tab.project, original);
        assert_eq!(tab.history.undo_len(), 0);

        // Отсутствующая заметка в begin_drag отклоняется.
        assert!(!begin_drag(
            &mut tab,
            DragKind::ResizeNote(note_id("missing"))
        ));
        assert!(!tab.history.in_transaction());
    }

    #[test]
    fn qa_update_drag_with_note_metrics_uses_measured_required_height() {
        let mut tab = self::tab();
        let id = note_id("note-1");
        let project_before = tab.project.clone();
        let original = find_note(&tab, "note-1").clone();
        tab.selection = Selection::Note(id.clone());
        tab.history.clear();

        // Нулевая дельта при измеренной требуемой высоте ниже start_height — no-op:
        // автоматическая высота Note не превращается в Some.
        assert!(begin_note_resize(&mut tab, &id, 130.0));
        let low = |_: &str, _: f32| 100.0_f32;
        assert!(!update_drag_with_note_metrics(
            &mut tab,
            0.0,
            0.0,
            Some(&low)
        ));
        let note = find_note(&tab, "note-1");
        assert_eq!(note.height, None, "no-op drag must keep auto height");
        assert_eq!(note.width, NOTE_DEFAULT_WIDTH);
        let _ = cancel_drag(&mut tab);
        assert!(tab.drag.is_none());
        assert!(!tab.history.in_transaction());

        // Измеренная метрика: высота = max(start_height + dy, measured_required).
        assert!(begin_note_resize(&mut tab, &id, 130.0));
        let calls = std::cell::RefCell::new(Vec::<(String, f32)>::new());
        let measured = |text: &str, width: f32| -> f32 {
            calls.borrow_mut().push((text.to_owned(), width));
            300.0
        };
        assert!(update_drag_with_note_metrics(
            &mut tab,
            40.0,
            0.0,
            Some(&measured)
        ));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, NOTE_DEFAULT_WIDTH + 40.0);
            assert_eq!(
                note.height,
                Some(300.0),
                "measured required height 300 must win over start_height 130"
            );
        }
        assert_eq!(
            calls.borrow().clone(),
            vec![(original.text.clone(), NOTE_DEFAULT_WIDTH + 40.0)],
            "metric closure receives the note text and the new width"
        );

        // start_height + dy = 180 < 300: высота остаётся измеренной требуемой.
        assert!(update_drag_with_note_metrics(
            &mut tab,
            40.0,
            50.0,
            Some(&measured)
        ));
        assert_eq!(find_note(&tab, "note-1").height, Some(300.0));

        // Суммарная дельта (40, 250): start + 250 = 380 > 300 -> 380.
        assert!(update_drag_with_note_metrics(
            &mut tab,
            40.0,
            250.0,
            Some(&measured)
        ));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, NOTE_DEFAULT_WIDTH + 40.0);
            assert_eq!(note.height, Some(380.0));
            assert_eq!((note.x, note.y), (original.x, original.y));
        }
        assert!(end_drag(&mut tab));
        assert_eq!(tab.history.undo_len(), 1);
        assert!(tab.undo());
        assert_eq!(*find_note(&tab, "note-1"), original);

        // None делегирует к оценке geometry::note_height (как старый update_drag).
        assert!(begin_note_resize(&mut tab, &id, 130.0));
        assert!(update_drag_with_note_metrics(&mut tab, 20.0, 0.0, None));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, NOTE_DEFAULT_WIDTH + 20.0);
            let auto = Note {
                width: note.width,
                height: None,
                ..note.clone()
            };
            assert_eq!(note.height, Some(130.0_f32.max(note_height(&auto))));
        }
        assert!(cancel_drag(&mut tab));
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.history.undo_len(), 0);
    }
}

mod qa_templates_and_anchor_drag_tests {
    use super::*;

    use crate::canvas::CanvasState;

    #[test]
    fn qa_default_path_templates_names_and_canvas_state_match_contract() {
        let templates = default_path_templates();
        assert_eq!(PATH_TEMPLATE_NAMES, ["Дорога", "Тропа", "Тайная тропа"]);
        assert_eq!(templates[0], PathTemplate::default());
        assert_eq!(
            templates[0],
            PathTemplate {
                kind: PathKind::Road,
                shape: PathShape::Curved,
                routing: PathRouting::Over,
                bidirectional: false,
            }
        );
        assert_eq!(
            templates[1],
            PathTemplate {
                kind: PathKind::Trail,
                shape: PathShape::Flex,
                routing: PathRouting::Over,
                bidirectional: false,
            }
        );
        assert_eq!(
            templates[2],
            PathTemplate {
                kind: PathKind::Secret,
                shape: PathShape::Angular,
                routing: PathRouting::Over,
                bidirectional: false,
            }
        );
        let state = CanvasState::new();
        assert_eq!(state.path_templates, templates);
        assert_eq!(state.selected_path_template, 0);
        assert!(!state.show_hidden);
        assert_eq!(*state.active_path_template(), templates[0]);
    }

    #[test]
    fn qa_add_path_with_template_applies_all_fields_and_keeps_tool_and_edit_state() {
        let mut tab = self::tab();
        tab.tool = Tool::Road;
        let template = PathTemplate {
            kind: PathKind::Secret,
            shape: PathShape::Angular,
            routing: PathRouting::Around,
            bidirectional: true,
        };
        let id = add_path_with_template(&mut tab, &pin("pin-b"), &pin("pin-c"), &template)
            .expect("templated path must be added");
        let path = find_path(&tab, id.as_str());
        assert_eq!(path.from, pin("pin-b"));
        assert_eq!(path.to, pin("pin-c"));
        assert_eq!(path.kind, PathKind::Secret);
        assert_eq!(path.shape, PathShape::Angular);
        assert_eq!(path.routing, PathRouting::Around);
        assert!(path.bidirectional);
        assert_eq!(path.name, "Новый путь");
        assert_eq!(path.duration, "");
        assert_eq!(path.travel_hours, DEFAULT_TRAVEL_HOURS);
        assert_eq!(path.bend, DEFAULT_BEND);
        assert!(path.waypoints.is_empty());
        assert_eq!(path.description, "");
        assert_eq!(path.z_index, DEFAULT_PATH_Z);
        assert!(!path.hidden);
        assert!(!path.locked);
        assert_eq!(tab.selection, Selection::Path(id.clone()));
        assert_eq!(
            tab.tool,
            Tool::Road,
            "templated add must keep the Road tool"
        );
        assert!(
            tab.inline_edit.is_none(),
            "templated add must not open inline editing"
        );
        assert_eq!(tab.history.undo_len(), 1);

        let parallel = add_path(&mut tab, &pin("pin-b"), &pin("pin-c"))
            .expect("parallel default path must be added");
        assert_ne!(parallel, id);
        let default_path = find_path(&tab, parallel.as_str());
        assert_eq!(default_path.kind, PathKind::Road);
        assert_eq!(default_path.shape, PathShape::Curved);
        assert_eq!(default_path.routing, PathRouting::Over);
        assert!(!default_path.bidirectional);
        assert_eq!(default_path.from, pin("pin-b"));
        assert_eq!(default_path.to, pin("pin-c"));
        assert_eq!(tab.tool, Tool::Road);
        assert!(tab.inline_edit.is_none());
        assert_eq!(tab.project.paths.len(), 3);

        tab.tool = Tool::Select;
        let flex = PathTemplate {
            kind: PathKind::Trail,
            shape: PathShape::Flex,
            ..PathTemplate::default()
        };
        let third = add_path_with_template(&mut tab, &pin("pin-a"), &pin("pin-b"), &flex)
            .expect("third path must be added");
        assert_eq!(find_path(&tab, third.as_str()).shape, PathShape::Flex);
        assert_eq!(tab.tool, Tool::Select);
        assert!(tab.inline_edit.is_none());
    }

    #[test]
    fn qa_add_path_with_template_errors_are_atomic_and_keep_history() {
        let mut tab = self::tab();
        tab.tool = Tool::Road;
        tab.selection = Selection::Location(loc_id("loc-a"));
        let before = tab.project.clone();
        let undo_before = tab.history.undo_len();
        let template = PathTemplate {
            kind: PathKind::Trail,
            shape: PathShape::Flex,
            routing: PathRouting::Around,
            bidirectional: true,
        };
        assert_eq!(
            add_path_with_template(&mut tab, &pin("pin-missing"), &pin("pin-c"), &template),
            Err(PathError::AnchorNotFound(pin("pin-missing")))
        );
        assert_eq!(
            add_path_with_template(&mut tab, &pin("pin-a"), &pin("pin-missing"), &template),
            Err(PathError::AnchorNotFound(pin("pin-missing")))
        );
        assert_eq!(
            add_path_with_template(&mut tab, &pin("pin-a"), &pin("pin-a"), &template),
            Err(PathError::SameAnchor)
        );
        assert_eq!(tab.project, before);
        assert_eq!(tab.selection, Selection::Location(loc_id("loc-a")));
        assert_eq!(tab.tool, Tool::Road);
        assert!(tab.inline_edit.is_none());
        assert_eq!(tab.history.undo_len(), undo_before);
        assert!(!tab.history.in_transaction());

        let project = max_anchors_and_paths_project();
        let mut limited = AtlasTab::with_project(TabId::new(9), project);
        limited.tool = Tool::Road;
        let before = limited.project.clone();
        let from = AnchorId::from("pin-max-0");
        let to = AnchorId::from("pin-max-1");
        assert_eq!(
            add_path_with_template(&mut limited, &from, &to, &template),
            Err(PathError::TooManyPaths)
        );
        assert_eq!(
            add_path(&mut limited, &from, &to),
            Err(PathError::TooManyPaths)
        );
        assert_eq!(limited.project, before);
        assert_eq!(limited.history.undo_len(), 0);
        assert_eq!(limited.tool, Tool::Road);
        assert!(limited.inline_edit.is_none());
    }

    #[test]
    fn qa_anchor_drag_moves_uv_from_start_clamps_and_is_one_undo_transaction() {
        let mut tab = self::tab();
        let before = tab.project.clone();
        let location = loc_id("loc-a");
        let anchor = pin("pin-a");
        assert!(begin_drag(
            &mut tab,
            DragKind::Anchor {
                anchor_id: anchor.clone(),
                location_id: location.clone(),
            }
        ));
        assert!(tab.history.in_transaction());
        let session = tab.drag.as_ref().expect("anchor drag session");
        assert_eq!(
            session.kind,
            DragKind::Anchor {
                anchor_id: anchor.clone(),
                location_id: location.clone(),
            }
        );
        assert_close(session.start_u, 0.2);
        assert_close(session.start_v, 0.2);
        assert_eq!(tab.history.undo_len(), 0);

        // loc-a is 300x200 world px (width 300, aspect 1.5).
        assert!(update_drag(&mut tab, 30.0, 20.0));
        let moved = find_location(&tab, "loc-a").anchors[0].clone();
        assert_eq!(moved.id, anchor);
        assert_close(moved.u, 0.3);
        assert_close(moved.v, 0.3);
        let geometry =
            path_geometry(&tab.project, find_path(&tab, "way-1")).expect("path geometry");
        assert_point_close(geometry.start, [90.0, 60.0]);
        assert_point_close(world(&tab, "pin-a"), [90.0, 60.0]);
        assert_eq!(tab.history.undo_len(), 0);

        // Repeated updates are absolute from pointer-down: no cumulative drift.
        assert!(update_drag(&mut tab, 15.0, 10.0));
        let moved = find_location(&tab, "loc-a").anchors[0].clone();
        assert_close(moved.u, 0.25);
        assert_close(moved.v, 0.25);
        assert_eq!(tab.history.undo_len(), 0);

        // Clamp both axes to 0..=1.
        assert!(update_drag(&mut tab, 10_000.0, -10_000.0));
        let moved = find_location(&tab, "loc-a").anchors[0].clone();
        assert_eq!((moved.u, moved.v), (1.0, 0.0));
        assert_point_close(world(&tab, "pin-a"), [300.0, 0.0]);
        assert!(update_drag(&mut tab, -10_000.0, 10_000.0));
        let moved = find_location(&tab, "loc-a").anchors[0].clone();
        assert_eq!((moved.u, moved.v), (0.0, 1.0));
        assert_point_close(world(&tab, "pin-a"), [0.0, 200.0]);

        // Non-finite deltas are rejected without touching the project.
        let before_non_finite = tab.project.clone();
        assert!(!update_drag(&mut tab, f32::NAN, 10.0));
        assert!(!update_drag(&mut tab, 10.0, f32::INFINITY));
        assert_eq!(tab.project, before_non_finite);

        assert!(end_drag(&mut tab));
        assert!(tab.drag.is_none());
        assert!(!tab.history.in_transaction());
        assert_eq!(tab.history.undo_len(), 1);
        assert_eq!(tab.history.redo_len(), 0);

        assert!(tab.undo());
        assert_eq!(tab.project, before);
        assert_eq!(tab.history.undo_len(), 0);
        assert_eq!(tab.history.redo_len(), 1);
        assert!(tab.redo());
        let redone = find_location(&tab, "loc-a").anchors[0].clone();
        assert_eq!((redone.u, redone.v), (0.0, 1.0));
        assert_eq!(tab.history.undo_len(), 1);
    }

    #[test]
    fn qa_anchor_drag_cancel_and_zero_movement_restore_without_history() {
        let mut tab = self::tab();
        let before = tab.project.clone();
        let anchor = pin("pin-b");
        let location = loc_id("loc-a");
        assert!(begin_drag(
            &mut tab,
            DragKind::Anchor {
                anchor_id: anchor.clone(),
                location_id: location.clone(),
            }
        ));
        assert!(update_drag(&mut tab, 40.0, 30.0));
        assert_ne!(tab.project, before);
        assert!(cancel_drag(&mut tab));
        assert_eq!(tab.project, before);
        assert!(tab.drag.is_none());
        assert!(!tab.history.in_transaction());
        assert_eq!(tab.history.undo_len(), 0);
        assert_eq!(tab.history.redo_len(), 0);

        assert!(begin_drag(
            &mut tab,
            DragKind::Anchor {
                anchor_id: anchor.clone(),
                location_id: location.clone(),
            }
        ));
        assert!(!update_drag(&mut tab, 0.0, 0.0));
        assert!(!end_drag(&mut tab));
        assert_eq!(tab.history.undo_len(), 0);
        assert_eq!(tab.history.redo_len(), 0);
        assert_eq!(tab.project, before);

        assert!(begin_drag(
            &mut tab,
            DragKind::Anchor {
                anchor_id: anchor.clone(),
                location_id: location.clone(),
            }
        ));
        assert!(!begin_drag(
            &mut tab,
            DragKind::Anchor {
                anchor_id: pin("pin-a"),
                location_id: location.clone(),
            }
        ));
        assert!(update_drag(&mut tab, 1.0, 0.0));
        assert!(cancel_drag(&mut tab));
        assert_eq!(tab.history.undo_len(), 0);
    }

    #[test]
    fn qa_anchor_drag_rejects_hidden_locked_and_invalid_targets() {
        let mut tab = self::tab();
        let location = loc_id("loc-a");
        let anchor = pin("pin-a");
        let kind = DragKind::Anchor {
            anchor_id: anchor.clone(),
            location_id: location.clone(),
        };
        let before = tab.project.clone();
        assert!(!begin_drag(
            &mut tab,
            DragKind::Anchor {
                anchor_id: anchor.clone(),
                location_id: loc_id("loc-missing"),
            }
        ));
        assert!(!begin_drag(
            &mut tab,
            DragKind::Anchor {
                anchor_id: pin("pin-missing"),
                location_id: location.clone(),
            }
        ));
        assert!(!begin_drag(
            &mut tab,
            DragKind::Anchor {
                anchor_id: pin("pin-c"),
                location_id: location.clone(),
            }
        ));
        assert!(set_location_hidden(&mut tab, &location, true));
        assert!(!begin_drag(&mut tab, kind.clone()));
        assert!(set_location_hidden(&mut tab, &location, false));
        assert!(set_location_locked(&mut tab, &location, true));
        assert!(!begin_drag(&mut tab, kind.clone()));
        assert!(set_location_locked(&mut tab, &location, false));
        tab.history.clear();
        assert_eq!(tab.project, before);
        assert_eq!(tab.history.undo_len(), 0);
        assert!(begin_drag(&mut tab, kind.clone()));
        assert!(update_drag(&mut tab, 5.0, 0.0));
        assert!(cancel_drag(&mut tab));
        assert_eq!(tab.history.undo_len(), 0);
        assert_eq!(tab.project, before);

        // Lock inherited from the group blocks the anchor drag as well.
        let group = group_blocks(
            &mut tab,
            &[
                BlockRef::Location(location.clone()),
                BlockRef::Location(loc_id("loc-b")),
            ],
        )
        .expect("group must be created");
        tab.history.clear();
        assert!(set_group_locked(&mut tab, &group, true));
        assert!(!begin_drag(&mut tab, kind.clone()));
        assert!(set_group_locked(&mut tab, &group, false));
        tab.history.clear();
        assert!(begin_drag(&mut tab, kind.clone()));
        assert!(update_drag(&mut tab, 5.0, 0.0));
        assert!(cancel_drag(&mut tab));
        tab.history.clear();

        // Open inline editing blocks a new drag.
        let target = InlineTarget::LocationTitle(loc_id("loc-b"));
        assert!(begin_inline_edit(&mut tab, target));
        assert!(!begin_drag(&mut tab, kind));
        let _ = cancel_inline_edit(&mut tab);
        assert!(tab.inline_edit.is_none());
        assert!(tab.drag.is_none());
        assert!(!tab.history.in_transaction());
    }
}

mod qa_clipboard_tests {
    use super::*;

    use crate::demo::{
        DEMO_GROUP_ID, DEMO_HARBOR_ID, DEMO_PASS_ID, DEMO_RUMOR_NOTE_ID, DEMO_SALT_ROAD_ID,
        DEMO_SMUGGLERS_TRAIL_ID, demo_tab,
    };

    fn qa_asset(id: &str, hash: &str) -> ImageAsset {
        ImageAsset {
            id: AssetId::from(id),
            content_hash: hash.to_owned(),
            original_data_url: test_png_data_url(),
            avif_data_url: None,
            width: 2,
            height: 2,
            thumbnail: None,
            status: AssetStatus::Pending,
        }
    }

    fn qa_empty_tab(id: u64, title: &str) -> AtlasTab {
        AtlasTab::with_project(
            TabId::new(id),
            Project {
                title: title.to_owned(),
                locations: Vec::new(),
                paths: Vec::new(),
                notes: Vec::new(),
                groups: Vec::new(),
            },
        )
    }

    #[test]
    fn qa_clipboard_location_paste_cross_tab_transfers_asset_and_mints_new_ids() {
        let source = demo_tab(TabId::new(1));
        let source_loc = source
            .project
            .locations
            .iter()
            .find(|l| l.id.as_str() == DEMO_HARBOR_ID)
            .expect("harbor")
            .clone();
        let source_asset = source
            .assets
            .get(&source_loc.image)
            .expect("harbor asset")
            .clone();
        let clipboard = copy_selection(
            &source.project,
            &source.assets,
            &Selection::Location(source_loc.id.clone()),
        )
        .expect("clipboard");
        assert!(!clipboard.is_empty());

        let mut target = qa_empty_tab(2, "Цель");
        let before = target.project.clone();
        let selection =
            paste_clipboard(&mut target, &clipboard, (24.0, 24.0)).expect("paste must succeed");
        let Selection::Location(new_id) = selection.clone() else {
            panic!("expected new location selection, got {selection:?}");
        };
        assert_ne!(new_id, source_loc.id);
        assert_eq!(target.selection, selection);
        assert_eq!(target.project.locations.len(), 1);
        let pasted = target
            .project
            .locations
            .iter()
            .find(|l| l.id == new_id)
            .expect("pasted location");
        assert_eq!(pasted.title, format!("{} (копия)", source_loc.title));
        assert_eq!(pasted.description, source_loc.description);
        assert_close(pasted.x, source_loc.x + 24.0);
        assert_close(pasted.y, source_loc.y + 24.0);
        assert_eq!(pasted.width, source_loc.width);
        assert_eq!(pasted.aspect, source_loc.aspect);
        assert_eq!(pasted.z_index, source_loc.z_index);
        assert_eq!(pasted.group_id, None);
        assert!(!pasted.hidden && !pasted.locked);
        assert_eq!(pasted.anchors.len(), source_loc.anchors.len());
        let old_anchor_ids: HashSet<_> = source_loc.anchors.iter().map(|a| a.id.clone()).collect();
        let new_anchor_ids: HashSet<_> = pasted.anchors.iter().map(|a| a.id.clone()).collect();
        assert_eq!(new_anchor_ids.len(), pasted.anchors.len());
        assert!(new_anchor_ids.is_disjoint(&old_anchor_ids));
        for (new_anchor, old_anchor) in pasted.anchors.iter().zip(&source_loc.anchors) {
            assert_eq!(new_anchor.name, old_anchor.name);
            assert_close(new_anchor.u, old_anchor.u);
            assert_close(new_anchor.v, old_anchor.v);
        }
        let target_asset = target
            .assets
            .get(&pasted.image)
            .expect("pasted image must exist in target assets");
        assert_eq!(target_asset.content_hash, source_asset.content_hash);
        assert_eq!(
            target_asset.original_data_url,
            source_asset.original_data_url
        );
        assert_eq!(target.assets.len(), 1);
        assert_eq!(target.history.undo_len(), 1);
        assert!(!target.history.in_transaction());
        assert!(target.project.paths.is_empty() && target.project.notes.is_empty());
        assert!(target.project.groups.is_empty());

        let second = paste_clipboard(&mut target, &clipboard, (48.0, 48.0)).expect("second paste");
        let Selection::Location(second_id) = second else {
            panic!("expected location selection");
        };
        assert_ne!(second_id, new_id);
        let second_loc = target
            .project
            .locations
            .iter()
            .find(|l| l.id == second_id)
            .expect("second location");
        assert_close(second_loc.x, source_loc.x + 48.0);
        assert_close(second_loc.y, source_loc.y + 48.0);
        assert_eq!(target.project.locations.len(), 2);
        assert_eq!(
            target.assets.len(),
            1,
            "same image bytes must not duplicate the asset"
        );
        assert_eq!(target.history.undo_len(), 2);

        assert!(target.undo());
        assert_eq!(target.project.locations.len(), 1);
        assert!(target.undo());
        assert_eq!(target.project, before);
        assert!(target.redo());
        assert!(target.redo());
        assert_eq!(target.project.locations.len(), 2);
    }

    #[test]
    fn qa_clipboard_location_paste_avoids_asset_id_collision_and_reuses_matching_hash() {
        let source = demo_tab(TabId::new(1));
        let source_loc = source
            .project
            .locations
            .iter()
            .find(|l| l.id.as_str() == DEMO_HARBOR_ID)
            .unwrap()
            .clone();
        let source_asset = source.assets.get(&source_loc.image).unwrap().clone();
        let clipboard = copy_selection(
            &source.project,
            &source.assets,
            &Selection::Location(source_loc.id.clone()),
        )
        .unwrap();

        let mut collided = qa_empty_tab(2, "Коллизия");
        collided.assets.insert(
            source_asset.id.clone(),
            qa_asset(source_asset.id.as_str(), "different-hash"),
        );
        let selection = paste_clipboard(&mut collided, &clipboard, (0.0, 0.0)).expect("paste");
        let Selection::Location(new_id) = selection else {
            panic!("expected location");
        };
        let pasted = collided
            .project
            .locations
            .iter()
            .find(|l| l.id == new_id)
            .unwrap();
        assert_ne!(pasted.image, source_asset.id);
        let pasted_asset = collided.assets.get(&pasted.image).expect("pasted asset");
        assert_eq!(pasted_asset.content_hash, source_asset.content_hash);
        assert_eq!(
            collided.assets.get(&source_asset.id).unwrap().content_hash,
            "different-hash"
        );
        assert_eq!(collided.assets.len(), 2);

        let mut dedup = qa_empty_tab(3, "Дедуп");
        let existing_id = AssetId::from("asset-existing-same-bytes");
        let mut existing = source_asset.clone();
        existing.id = existing_id.clone();
        dedup.assets.insert(existing_id.clone(), existing);
        let selection = paste_clipboard(&mut dedup, &clipboard, (0.0, 0.0)).expect("paste");
        let Selection::Location(new_id) = selection else {
            panic!("expected location");
        };
        let pasted = dedup
            .project
            .locations
            .iter()
            .find(|l| l.id == new_id)
            .unwrap();
        assert_eq!(pasted.image, existing_id);
        assert_eq!(dedup.assets.len(), 1);
    }

    #[test]
    fn qa_clipboard_note_paste_remaps_or_clears_attachment() {
        let source = demo_tab(TabId::new(1));
        let source_loc = source
            .project
            .locations
            .iter()
            .find(|l| l.id.as_str() == DEMO_PASS_ID)
            .unwrap()
            .clone();
        let source_note = source
            .project
            .notes
            .iter()
            .find(|n| n.id.as_str() == DEMO_RUMOR_NOTE_ID)
            .unwrap()
            .clone();
        let attachment = location_attachment_view(
            &source_note
                .attachment
                .clone()
                .expect("demo rumor note is attached"),
        );
        assert_eq!(attachment.location_id, source_loc.id);

        let note_clip = copy_selection(
            &source.project,
            &source.assets,
            &Selection::Note(source_note.id.clone()),
        )
        .unwrap();
        let mut tab = qa_empty_tab(2, "Заметки");
        let selection = paste_clipboard(&mut tab, &note_clip, (10.0, 20.0)).expect("note paste");
        let Selection::Note(new_note_id) = selection else {
            panic!("expected note selection");
        };
        assert_ne!(new_note_id, source_note.id);
        let pasted = tab
            .project
            .notes
            .iter()
            .find(|n| n.id == new_note_id)
            .unwrap();
        assert_eq!(pasted.title, format!("{} (копия)", source_note.title));
        assert_eq!(pasted.text, source_note.text);
        assert_eq!(pasted.tone, source_note.tone);
        assert_eq!(pasted.width, source_note.width);
        assert_eq!(pasted.height, source_note.height);
        assert_close(pasted.x, source_note.x + 10.0);
        assert_close(pasted.y, source_note.y + 20.0);
        assert_eq!(pasted.attachment, None);
        assert_eq!(pasted.group_id, None);
        assert!(tab.project.locations.is_empty());
        assert_eq!(tab.history.undo_len(), 1);

        let multi = Selection::Multi(HashSet::from([
            BlockRef::Location(source_loc.id.clone()),
            BlockRef::Note(source_note.id.clone()),
        ]));
        let multi_clip = copy_selection(&source.project, &source.assets, &multi).unwrap();
        let selection = paste_clipboard(&mut tab, &multi_clip, (24.0, 24.0)).expect("multi paste");
        let Selection::Multi(blocks) = selection else {
            panic!("expected Multi selection");
        };
        assert_eq!(blocks.len(), 2);
        let new_loc_id = blocks
            .iter()
            .find_map(|b| b.location_id().cloned())
            .expect("new location in selection");
        let new_note_id = blocks
            .iter()
            .find_map(|b| b.note_id().cloned())
            .expect("new note in selection");
        let new_loc = tab
            .project
            .locations
            .iter()
            .find(|l| l.id == new_loc_id)
            .unwrap();
        let new_note = tab
            .project
            .notes
            .iter()
            .find(|n| n.id == new_note_id)
            .unwrap();
        assert_eq!(new_loc.group_id, None);
        assert_eq!(new_note.group_id, None);
        let new_attachment = location_attachment_view(
            &new_note
                .attachment
                .clone()
                .expect("attachment must be remapped"),
        );
        assert_eq!(new_attachment.location_id, new_loc_id);
        assert_close(new_attachment.u, attachment.u);
        assert_close(new_attachment.v, attachment.v);
        assert_eq!(new_note.title, format!("{} (копия)", source_note.title));
        assert_eq!(tab.history.undo_len(), 2);

        let mut dup_tab = demo_tab(TabId::new(3));
        dup_tab.history.clear();
        let selection = duplicate_selection(
            &mut dup_tab,
            &Selection::Note(NoteId::from(DEMO_RUMOR_NOTE_ID)),
        )
        .expect("duplicate note");
        let Selection::Note(dup_id) = selection else {
            panic!("expected duplicated note");
        };
        let duplicated = dup_tab
            .project
            .notes
            .iter()
            .find(|n| n.id == dup_id)
            .unwrap();
        assert_eq!(duplicated.attachment, None);
        assert_close(duplicated.x, source_note.x + 24.0);
        assert_close(duplicated.y, source_note.y + 24.0);
        assert_eq!(dup_tab.history.undo_len(), 1);
        assert_eq!(dup_tab.project.notes.len(), 3);
    }

    #[test]
    fn qa_clipboard_path_copy_paste_and_missing_anchors_are_atomic() {
        let source = demo_tab(TabId::new(1));
        let original = source
            .project
            .paths
            .iter()
            .find(|p| p.id.as_str() == DEMO_SMUGGLERS_TRAIL_ID)
            .unwrap()
            .clone();
        let clipboard = copy_selection(
            &source.project,
            &source.assets,
            &Selection::Path(original.id.clone()),
        )
        .unwrap();
        let mut tab = demo_tab(TabId::new(2));
        tab.history.clear();
        let before_paths = tab.project.paths.len();
        let selection = paste_clipboard(&mut tab, &clipboard, (100.0, 100.0))
            .expect("path paste with existing anchors");
        let Selection::Path(new_id) = selection else {
            panic!("expected path selection");
        };
        assert_ne!(new_id, original.id);
        let pasted = tab.project.paths.iter().find(|p| p.id == new_id).unwrap();
        assert_eq!(pasted.from, original.from);
        assert_eq!(pasted.to, original.to);
        assert_eq!(pasted.name, format!("{} (копия)", original.name));
        assert_eq!(pasted.duration, original.duration);
        assert_eq!(pasted.travel_hours, original.travel_hours);
        assert_eq!(pasted.kind, original.kind);
        assert_eq!(pasted.shape, original.shape);
        assert_eq!(pasted.routing, original.routing);
        assert_eq!(pasted.bidirectional, original.bidirectional);
        assert_eq!(pasted.bend, original.bend);
        assert_eq!(pasted.waypoints, original.waypoints);
        assert_eq!(pasted.description, original.description);
        assert_eq!(pasted.z_index, original.z_index);
        assert_eq!(tab.project.paths.len(), before_paths + 1);
        assert_eq!(tab.history.undo_len(), 1);
        assert_eq!(tab.selection, Selection::Path(new_id.clone()));

        let mut empty = qa_empty_tab(3, "Пусто");
        let before_project = empty.project.clone();
        let before_selection = empty.selection.clone();
        assert_eq!(
            paste_clipboard(&mut empty, &clipboard, (0.0, 0.0)),
            Err(ClipboardError::MissingAnchors)
        );
        assert_eq!(empty.project, before_project);
        assert_eq!(empty.selection, before_selection);
        assert_eq!(empty.history.undo_len(), 0);
        assert!(empty.assets.is_empty());

        let source_tab = self::tab();
        let way_clip = copy_selection(
            &source_tab.project,
            &source_tab.assets,
            &Selection::Path(path_id("way-1")),
        )
        .unwrap();
        let mut partial_project = sample_project();
        partial_project.locations[1].anchors.clear();
        let mut partial = AtlasTab::with_project(TabId::new(4), partial_project);
        let before_partial = partial.project.clone();
        assert_eq!(
            paste_clipboard(&mut partial, &way_clip, (0.0, 0.0)),
            Err(ClipboardError::MissingAnchors)
        );
        assert_eq!(partial.project, before_partial);
        assert_eq!(partial.history.undo_len(), 0);

        assert!(copy_selection(&source.project, &source.assets, &Selection::None).is_none());
        assert!(
            copy_selection(
                &source.project,
                &source.assets,
                &Selection::Anchor(pin("pin-pass-north"))
            )
            .is_none()
        );
        assert!(
            copy_selection(
                &source.project,
                &source.assets,
                &Selection::Location(loc_id("loc-missing")),
            )
            .is_none()
        );
    }

    #[test]
    fn qa_clipboard_group_paste_copies_subtree_members_assets_and_remaps_links() {
        let mut source = self::tab();
        for (loc, hash) in [("loc-a", "hash-a"), ("loc-b", "hash-b")] {
            let image = find_location(&source, loc).image.clone();
            source
                .assets
                .insert(image.clone(), qa_asset(image.as_str(), hash));
        }
        let g_root = group_blocks(
            &mut source,
            &[
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Note(note_id("note-1")),
            ],
        )
        .unwrap();
        let g_child = group_blocks(
            &mut source,
            &[
                BlockRef::Location(loc_id("loc-b")),
                BlockRef::Note(note_id("note-2")),
            ],
        )
        .unwrap();
        assert!(set_group_parent(&mut source, &g_child, Some(&g_root)));
        assert!(attach_note(
            &mut source,
            &note_id("note-1"),
            &loc_id("loc-a")
        ));
        source.history.clear();
        let attachment = location_attachment_view(
            &find_note(&source, "note-1")
                .attachment
                .clone()
                .expect("attached"),
        );
        let root_name = find_group(&source, g_root.as_str()).name.clone();
        let child_name = find_group(&source, g_child.as_str()).name.clone();
        let clipboard = copy_selection(
            &source.project,
            &source.assets,
            &Selection::Group(g_root.clone()),
        )
        .expect("group clipboard");
        let mut target = qa_empty_tab(2, "Цель");
        let before = target.project.clone();
        let selection =
            paste_clipboard(&mut target, &clipboard, (24.0, 24.0)).expect("group paste");
        let Selection::Group(new_root) = selection.clone() else {
            panic!("expected Group selection, got {selection:?}");
        };
        assert_ne!(new_root, g_root);
        assert_eq!(target.project.groups.len(), 2);
        let new_root_group = target
            .project
            .groups
            .iter()
            .find(|g| g.id == new_root)
            .expect("new root");
        assert_eq!(new_root_group.name, format!("{root_name} (копия)"));
        assert_eq!(new_root_group.parent_id, None);
        let new_child_group = target
            .project
            .groups
            .iter()
            .find(|g| g.id != new_root)
            .expect("new child");
        assert_eq!(new_child_group.name, format!("{child_name} (копия)"));
        assert_eq!(new_child_group.parent_id, Some(new_root.clone()));

        assert_eq!(target.project.locations.len(), 2);
        assert_eq!(target.project.notes.len(), 2);
        let source_locs = [
            find_location(&source, "loc-a"),
            find_location(&source, "loc-b"),
        ];
        let new_group_for_loc = [Some(new_root.clone()), Some(new_child_group.id.clone())];
        for (index, old) in source_locs.iter().enumerate() {
            let new_loc = target.project.locations.get(index).expect("new location");
            assert_ne!(new_loc.id, old.id);
            assert_eq!(new_loc.group_id, new_group_for_loc[index]);
            assert_eq!(new_loc.title, format!("{} (копия)", old.title));
            assert_close(new_loc.x, old.x + 24.0);
            assert_close(new_loc.y, old.y + 24.0);
            let new_anchor_ids: HashSet<_> = new_loc.anchors.iter().map(|a| a.id.clone()).collect();
            let old_anchor_ids: HashSet<_> = old.anchors.iter().map(|a| a.id.clone()).collect();
            assert!(new_anchor_ids.is_disjoint(&old_anchor_ids));
            assert_eq!(new_loc.anchors.len(), old.anchors.len());
            assert!(target.assets.contains_key(&new_loc.image));
            assert_eq!(
                target.assets.get(&new_loc.image).unwrap().content_hash,
                source.assets.get(&old.image).unwrap().content_hash
            );
        }
        assert_eq!(target.assets.len(), 2);
        let note1 = target
            .project
            .notes
            .iter()
            .find(|n| n.title == "Слух из таверны (копия)")
            .expect("copied note-1");
        let note2 = target
            .project
            .notes
            .iter()
            .find(|n| n.title == "Свободная заметка (копия)")
            .expect("copied note-2");
        let copied_loc_a = target
            .project
            .locations
            .iter()
            .find(|l| l.title == "Старый перевал (копия)")
            .expect("copied loc-a");
        assert_eq!(note1.group_id, Some(new_root.clone()));
        assert_eq!(note2.group_id, Some(new_child_group.id.clone()));
        let copied_attachment =
            location_attachment_view(&note1.attachment.clone().expect("copied attachment"));
        assert_eq!(copied_attachment.location_id, copied_loc_a.id);
        assert_close(copied_attachment.u, attachment.u);
        assert_close(copied_attachment.v, attachment.v);
        assert_eq!(note2.attachment, None);
        let members = Selection::Group(new_root.clone()).blocks(&target.project);
        assert_eq!(members.len(), 4);
        assert_eq!(target.selection, Selection::Group(new_root.clone()));
        assert_eq!(target.history.undo_len(), 1);

        assert!(target.undo());
        assert_eq!(target.project, before);
        assert!(target.redo());
        assert_eq!(target.project.groups.len(), 2);
        assert_eq!(target.project.locations.len(), 2);
    }

    #[test]
    fn qa_duplicate_selection_offsets_reuses_assets_and_respects_copy_suffix_limits() {
        let mut tab = demo_tab(TabId::new(1));
        tab.history.clear();
        let harbor = tab
            .project
            .locations
            .iter()
            .find(|l| l.id.as_str() == DEMO_HARBOR_ID)
            .unwrap()
            .clone();
        let asset_count = tab.assets.len();
        let selection = duplicate_selection(&mut tab, &Selection::Location(harbor.id.clone()))
            .expect("duplicate location");
        let Selection::Location(first_id) = selection else {
            panic!("expected location");
        };
        assert_ne!(first_id, harbor.id);
        let first = tab
            .project
            .locations
            .iter()
            .find(|l| l.id == first_id)
            .unwrap()
            .clone();
        assert_eq!(first.title, format!("{} (копия)", harbor.title));
        assert_close(first.x, harbor.x + 24.0);
        assert_close(first.y, harbor.y + 24.0);
        assert_eq!(tab.assets.len(), asset_count);
        assert_eq!(first.image, harbor.image);
        let old_anchor_ids: HashSet<_> = harbor.anchors.iter().map(|a| a.id.clone()).collect();
        assert!(
            first
                .anchors
                .iter()
                .all(|a| !old_anchor_ids.contains(&a.id))
        );
        assert_eq!(tab.history.undo_len(), 1);

        let selection = duplicate_selection(&mut tab, &Selection::Location(first_id.clone()))
            .expect("duplicate again");
        let Selection::Location(second_id) = selection else {
            panic!("expected second location");
        };
        let second = tab
            .project
            .locations
            .iter()
            .find(|l| l.id == second_id)
            .unwrap();
        assert_close(second.x, harbor.x + 48.0);
        assert_close(second.y, harbor.y + 48.0);
        assert!(second.title.ends_with(" (копия)"));
        assert_eq!(tab.history.undo_len(), 2);

        let suffix_len = " (копия)".chars().count();
        let mut long_loc = harbor.clone();
        long_loc.id = loc_id("loc-long");
        long_loc.title = "Ж".repeat(MAX_TITLE_CHARS);
        let mut long_tab = AtlasTab::with_project(
            TabId::new(2),
            Project {
                title: "Лимит".to_owned(),
                locations: vec![long_loc],
                paths: Vec::new(),
                notes: Vec::new(),
                groups: Vec::new(),
            },
        );
        let selection =
            duplicate_selection(&mut long_tab, &Selection::Location(loc_id("loc-long"))).unwrap();
        let Selection::Location(long_copy) = selection else {
            panic!("expected long copy");
        };
        let copied = long_tab
            .project
            .locations
            .iter()
            .find(|l| l.id == long_copy)
            .unwrap();
        assert_eq!(copied.title.chars().count(), MAX_TITLE_CHARS);
        assert!(copied.title.ends_with(" (копия)"));
        assert_eq!(
            copied
                .title
                .chars()
                .take(MAX_TITLE_CHARS - suffix_len)
                .collect::<String>(),
            "Ж".repeat(MAX_TITLE_CHARS - suffix_len)
        );

        let mut group_tab = demo_tab(TabId::new(3));
        let demo_group = GroupId::from(DEMO_GROUP_ID);
        assert!(rename_group(
            &mut group_tab,
            &demo_group,
            "Г".repeat(MAX_GROUP_NAME_CHARS)
        ));
        group_tab.history.clear();
        let selection =
            duplicate_selection(&mut group_tab, &Selection::Group(demo_group)).expect("group");
        let Selection::Group(new_group) = selection else {
            panic!("expected copied group");
        };
        let copied_group = group_tab
            .project
            .groups
            .iter()
            .find(|g| g.id == new_group)
            .unwrap();
        assert_eq!(copied_group.name.chars().count(), MAX_GROUP_NAME_CHARS);
        assert!(copied_group.name.ends_with(" (копия)"));
        assert_eq!(group_tab.history.undo_len(), 1);
    }

    #[test]
    fn qa_clipboard_paste_respects_count_limits_atomically() {
        let source = demo_tab(TabId::new(1));
        let loc_clip = copy_selection(
            &source.project,
            &source.assets,
            &Selection::Location(LocationId::from(DEMO_HARBOR_ID)),
        )
        .unwrap();
        let mut limited = AtlasTab::with_project(TabId::new(2), max_locations_project());
        let before = limited.project.clone();
        limited.selection = Selection::Location(LocationId::from("loc-max-0"));
        let before_selection = limited.selection.clone();
        assert_eq!(
            paste_clipboard(&mut limited, &loc_clip, (0.0, 0.0)),
            Err(ClipboardError::TooManyLocations)
        );
        assert_eq!(limited.project, before);
        assert_eq!(limited.selection, before_selection);
        assert_eq!(limited.history.undo_len(), 0);
        assert!(limited.assets.is_empty());

        let note_clip = copy_selection(
            &source.project,
            &source.assets,
            &Selection::Note(NoteId::from(DEMO_RUMOR_NOTE_ID)),
        )
        .unwrap();
        let mut limited_notes = AtlasTab::with_project(TabId::new(3), max_notes_project());
        let before = limited_notes.project.clone();
        assert_eq!(
            paste_clipboard(&mut limited_notes, &note_clip, (0.0, 0.0)),
            Err(ClipboardError::TooManyNotes)
        );
        assert_eq!(limited_notes.project, before);
        assert_eq!(limited_notes.history.undo_len(), 0);

        let path_clip = copy_selection(
            &source.project,
            &source.assets,
            &Selection::Path(PathId::from(DEMO_SALT_ROAD_ID)),
        )
        .unwrap();
        let mut limited_paths =
            AtlasTab::with_project(TabId::new(4), max_anchors_and_paths_project());
        let before = limited_paths.project.clone();
        assert_eq!(
            paste_clipboard(&mut limited_paths, &path_clip, (0.0, 0.0)),
            Err(ClipboardError::TooManyPaths)
        );
        assert_eq!(limited_paths.project, before);
        assert_eq!(limited_paths.history.undo_len(), 0);

        let group_clip = copy_selection(
            &source.project,
            &source.assets,
            &Selection::Group(GroupId::from(DEMO_GROUP_ID)),
        )
        .unwrap();
        let mut limited_groups = AtlasTab::with_project(TabId::new(5), max_groups_project());
        let before = limited_groups.project.clone();
        let before_selection = limited_groups.selection.clone();
        assert_eq!(
            paste_clipboard(&mut limited_groups, &group_clip, (0.0, 0.0)),
            Err(ClipboardError::TooManyGroups)
        );
        assert_eq!(limited_groups.project, before);
        assert_eq!(limited_groups.selection, before_selection);
        assert_eq!(limited_groups.history.undo_len(), 0);
        assert!(limited_groups.assets.is_empty());

        let mut empty = qa_empty_tab(6, "Пусто");
        assert_eq!(
            paste_clipboard(&mut empty, &ObjectClipboard::default(), (0.0, 0.0)),
            Err(ClipboardError::Empty)
        );
        assert_eq!(empty.history.undo_len(), 0);
    }

    #[test]
    fn qa_app_clipboard_actions_use_progressive_offsets_and_modal_gating() {
        let ctx = egui::Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().unwrap();
        let harbor = app
            .tabs
            .active()
            .unwrap()
            .project
            .locations
            .iter()
            .find(|l| l.id.as_str() == DEMO_HARBOR_ID)
            .unwrap()
            .clone();
        app.tabs.active_mut().unwrap().selection = Selection::Location(harbor.id.clone());
        let locs_before = app.tabs.active().unwrap().project.locations.len();
        assert!(app.copy_selection_to_clipboard());
        assert_eq!(app.paste_seq, 0);
        assert!(!app.clipboard.is_empty());
        assert!(app.paste_from_clipboard());
        assert_eq!(app.paste_seq, 1);
        let Selection::Location(first) = app.tabs.active().unwrap().selection.clone() else {
            panic!("expected pasted selection");
        };
        let tab = app.tabs.active().unwrap();
        let first_loc = tab
            .project
            .locations
            .iter()
            .find(|l| l.id == first)
            .unwrap();
        assert_close(first_loc.x, harbor.x + 24.0);
        assert_close(first_loc.y, harbor.y + 24.0);
        assert!(app.paste_from_clipboard());
        assert_eq!(app.paste_seq, 2);
        let Selection::Location(second) = app.tabs.active().unwrap().selection.clone() else {
            panic!("expected second pasted selection");
        };
        let tab = app.tabs.active().unwrap();
        let second_loc = tab
            .project
            .locations
            .iter()
            .find(|l| l.id == second)
            .unwrap();
        assert_close(second_loc.x, harbor.x + 48.0);
        assert_close(second_loc.y, harbor.y + 48.0);
        assert_eq!(tab.project.locations.len(), locs_before + 2);

        app.tabs.active_mut().unwrap().selection = Selection::Location(harbor.id.clone());
        assert!(app.copy_selection_to_clipboard());
        assert_eq!(app.paste_seq, 0);
        assert!(app.paste_from_clipboard());
        let Selection::Location(third) = app.tabs.active().unwrap().selection.clone() else {
            panic!("expected third pasted selection");
        };
        let base = app
            .tabs
            .active()
            .unwrap()
            .project
            .locations
            .iter()
            .find(|l| l.id == third)
            .unwrap()
            .clone();
        assert_close(base.x, harbor.x + 24.0);
        assert!(app.duplicate_selection_in_tab());
        assert_eq!(app.paste_seq, 0);
        let Selection::Location(dup) = app.tabs.active().unwrap().selection.clone() else {
            panic!("expected duplicate selection");
        };
        let tab = app.tabs.active().unwrap();
        let dup_loc = tab.project.locations.iter().find(|l| l.id == dup).unwrap();
        assert_close(dup_loc.x, base.x + 24.0);
        assert_close(dup_loc.y, base.y + 24.0);

        app.tabs.active_mut().unwrap().selection = Selection::Location(harbor.id.clone());
        let count_before = app.tabs.active().unwrap().project.locations.len();
        app.handle_input_outcome(
            &ctx,
            InputOutcome {
                copy_requested: true,
                ..InputOutcome::default()
            },
        );
        assert!(!app.clipboard.is_empty());
        assert_eq!(app.paste_seq, 0);
        app.handle_input_outcome(
            &ctx,
            InputOutcome {
                paste_requested: true,
                ..InputOutcome::default()
            },
        );
        assert_eq!(
            app.tabs.active().unwrap().project.locations.len(),
            count_before + 1
        );
        assert_eq!(app.paste_seq, 1);
        app.handle_input_outcome(
            &ctx,
            InputOutcome {
                duplicate_requested: true,
                ..InputOutcome::default()
            },
        );
        assert_eq!(
            app.tabs.active().unwrap().project.locations.len(),
            count_before + 2
        );
        assert_eq!(app.paste_seq, 0);
        assert!(!app.ui.search_open);
        app.handle_input_outcome(
            &ctx,
            InputOutcome {
                search_requested: true,
                ..InputOutcome::default()
            },
        );
        assert!(app.ui.search_open);
        app.ui.search_open = false;

        app.ui.settings_open = true;
        let count_modal = app.tabs.active().unwrap().project.locations.len();
        app.handle_input_outcome(
            &ctx,
            InputOutcome {
                copy_requested: true,
                paste_requested: true,
                duplicate_requested: true,
                search_requested: true,
                repaint: true,
                ..InputOutcome::default()
            },
        );
        assert_eq!(
            app.tabs.active().unwrap().project.locations.len(),
            count_modal
        );
        assert!(!app.ui.search_open);
        app.ui.settings_open = false;

        // Cross-tab paste from the App clipboard transfers the asset into a fresh tab.
        app.new_tab();
        let new_tab_id = app.tabs.active_id().unwrap();
        assert_ne!(new_tab_id, demo_id);
        assert!(app.tabs.active().unwrap().assets.is_empty());
        assert!(app.paste_from_clipboard());
        {
            let tab = app.tabs.get(new_tab_id).unwrap();
            assert_eq!(tab.project.locations.len(), 1);
            let loc = &tab.project.locations[0];
            assert_eq!(loc.title, format!("{} (копия)", harbor.title));
            assert!(tab.assets.contains_key(&loc.image));
            assert_close(loc.x, harbor.x + 24.0);
            assert_close(loc.y, harbor.y + 24.0);
        }

        // Copying a path into an anchor-less tab fails with a toast and no changes.
        app.activate_tab(demo_id);
        app.tabs.get_mut(demo_id).unwrap().selection =
            Selection::Path(PathId::from(DEMO_SALT_ROAD_ID));
        assert!(app.copy_selection_to_clipboard());
        app.new_tab();
        let empty_tab_id = app.tabs.active_id().unwrap();
        let before = app.tabs.get(empty_tab_id).unwrap().project.clone();
        assert!(!app.paste_from_clipboard());
        assert_eq!(app.tabs.get(empty_tab_id).unwrap().project, before);
        assert_eq!(app.tabs.get(empty_tab_id).unwrap().history.undo_len(), 0);
        let toast = app.toasts.last().expect("failed paste must show a toast");
        assert_eq!(toast.kind, ToastKind::Alert);
        assert!(
            toast
                .message
                .contains("Не удалось вставить из буфера обмена")
        );
    }
}

mod qa_hidden_locked_and_groups_tests {
    use super::*;

    fn qa_grouped_tab() -> (AtlasTab, GroupId, GroupId) {
        let mut tab = self::tab();
        let root = group_blocks(
            &mut tab,
            &[
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Note(note_id("note-2")),
            ],
        )
        .expect("root group");
        let child = group_blocks(
            &mut tab,
            &[
                BlockRef::Location(loc_id("loc-b")),
                BlockRef::Note(note_id("note-1")),
            ],
        )
        .expect("child group");
        assert!(set_group_parent(&mut tab, &child, Some(&root)));
        tab.history.clear();
        (tab, root, child)
    }

    fn qa_group(id: &str, name: &str, color: GroupColor, parent: Option<GroupId>) -> Group {
        Group {
            id: GroupId::from(id),
            name: name.to_owned(),
            color,
            parent_id: parent,
            hidden: false,
            locked: false,
        }
    }

    fn qa_extra_location(id: &str, anchor_id: &str, x: f32, y: f32) -> Location {
        Location {
            id: LocationId::from(id),
            title: id.to_owned(),
            description: String::new(),
            image: AssetId::from(format!("asset-{id}")),
            x,
            y,
            width: 300.0,
            aspect: 1.5,
            anchors: vec![Anchor {
                id: AnchorId::from(anchor_id),
                name: anchor_id.to_owned(),
                u: 0.5,
                v: 0.5,
                size: None,
            }],
            z_index: DEFAULT_BLOCK_Z,
            group_id: None,
            hidden: false,
            locked: false,
        }
    }

    #[test]
    fn qa_hidden_actions_inherit_clear_selection_and_prune_route_highlight() {
        let (mut tab, root, child) = qa_grouped_tab();
        tab.selection = Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ]));
        tab.set_route_highlight([path_id("way-1")]);
        let undo_before = tab.history.undo_len();
        assert!(set_group_hidden(&mut tab, &root, true));
        assert_eq!(tab.history.undo_len(), undo_before + 1);
        {
            let project = &tab.project;
            assert!(effective_group_hidden(project, &root));
            assert!(effective_group_hidden(project, &child));
            for loc in ["loc-a", "loc-b"] {
                assert!(effective_location_hidden(project, find_location(&tab, loc)));
            }
            for note in ["note-1", "note-2"] {
                assert!(effective_note_hidden(project, find_note(&tab, note)));
            }
            assert!(effective_path_hidden(project, find_path(&tab, "way-1")));
        }
        assert_eq!(tab.selection, Selection::None);
        assert_eq!(tab.route_highlight, None);
        assert!(!set_group_hidden(&mut tab, &root, true));
        assert!(!set_group_hidden(&mut tab, &group_id("grp-missing"), true));
        assert!(set_group_hidden(&mut tab, &root, false));
        {
            let project = &tab.project;
            assert!(!effective_group_hidden(project, &root));
            assert!(!effective_location_hidden(
                project,
                find_location(&tab, "loc-b")
            ));
            assert!(!effective_path_hidden(project, find_path(&tab, "way-1")));
        }
        assert_eq!(tab.selection, Selection::None);

        tab.selection = Selection::Path(path_id("way-1"));
        assert!(set_location_hidden(&mut tab, &loc_id("loc-b"), true));
        assert!(effective_path_hidden(
            &tab.project,
            find_path(&tab, "way-1")
        ));
        assert_eq!(tab.selection, Selection::None);
        assert!(!set_location_hidden(&mut tab, &loc_id("loc-b"), true));
        assert!(!set_location_hidden(&mut tab, &loc_id("loc-missing"), true));
        assert!(set_location_hidden(&mut tab, &loc_id("loc-b"), false));
        assert!(!effective_path_hidden(
            &tab.project,
            find_path(&tab, "way-1")
        ));

        tab.selection = Selection::Note(note_id("note-1"));
        assert!(set_note_hidden(&mut tab, &note_id("note-1"), true));
        assert_eq!(tab.selection, Selection::None);
        assert!(!set_note_hidden(&mut tab, &note_id("note-1"), true));
        assert!(!set_note_hidden(&mut tab, &note_id("note-missing"), true));
        assert!(set_note_hidden(&mut tab, &note_id("note-1"), false));

        tab.selection = Selection::Path(path_id("way-1"));
        tab.set_route_highlight([path_id("way-1")]);
        assert!(set_path_hidden(&mut tab, &path_id("way-1"), true));
        assert_eq!(tab.selection, Selection::None);
        assert_eq!(tab.route_highlight, None);
        assert!(effective_path_hidden(
            &tab.project,
            find_path(&tab, "way-1")
        ));
        assert!(!set_path_hidden(&mut tab, &path_id("way-1"), true));
        assert!(set_path_hidden(&mut tab, &path_id("way-1"), false));

        tab.selection = Selection::Group(child.clone());
        assert!(set_group_hidden(&mut tab, &root, true));
        assert_eq!(tab.selection, Selection::None);
        assert!(set_group_hidden(&mut tab, &root, false));
        assert!(set_note_hidden(&mut tab, &note_id("note-2"), true));
        assert!(!effective_group_hidden(&tab.project, &root));
        assert!(set_note_hidden(&mut tab, &note_id("note-2"), false));
    }

    #[test]
    fn qa_locked_location_blocks_all_mutating_actions_and_keeps_undo_available() {
        let mut tab = self::tab();
        let location = loc_id("loc-a");
        let anchor = pin("pin-a");
        assert!(set_location_locked(&mut tab, &location, true));
        assert!(!set_location_locked(&mut tab, &location, true));
        assert!(!set_location_locked(&mut tab, &loc_id("loc-missing"), true));
        tab.selection = Selection::Location(location.clone());
        let project_before = tab.project.clone();
        let undo_before = tab.history.undo_len();
        assert!(!move_selection(&mut tab, 10.0, 10.0));
        assert!(!move_location(&mut tab, &location, 10.0, 10.0));
        assert!(!set_location_position(&mut tab, &location, 1.0, 2.0));
        assert!(!set_location_title(&mut tab, &location, "Нельзя"));
        assert!(!set_location_description(&mut tab, &location, "Нельзя"));
        assert!(!resize_location(&mut tab, &location, 350.0));
        assert_eq!(add_anchor(&mut tab, &location, 0.5, 0.5), None);
        assert!(!delete_anchor(&mut tab, &anchor));
        assert!(!set_anchor_name(&mut tab, &anchor, "Нельзя"));
        assert!(!delete_location(&mut tab, &location));
        assert!(!begin_drag(&mut tab, DragKind::Resize(location.clone())));
        assert!(!begin_drag(
            &mut tab,
            DragKind::Anchor {
                anchor_id: anchor.clone(),
                location_id: location.clone(),
            }
        ));
        assert!(!begin_inline_edit(
            &mut tab,
            InlineTarget::LocationTitle(location.clone())
        ));
        assert!(!apply_z_order(&mut tab, ZOrderCommand::BringToFront));
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.history.undo_len(), undo_before);
        assert!(tab.drag.is_none());
        assert!(tab.inline_edit.is_none());
        assert!(!tab.history.in_transaction());

        assert!(tab.undo());
        assert!(!find_location(&tab, "loc-a").locked);
        assert!(tab.redo());
        assert!(find_location(&tab, "loc-a").locked);
        assert!(set_location_locked(&mut tab, &location, false));
        assert!(move_location(&mut tab, &location, 5.0, 0.0));
        assert!(set_location_title(&mut tab, &location, "Можно"));
        let new_anchor =
            add_anchor(&mut tab, &location, 0.5, 0.5).expect("anchor must be added after unlock");
        let added = find_location(&tab, "loc-a")
            .anchors
            .iter()
            .find(|anchor| anchor.id == new_anchor)
            .expect("added anchor must exist");
        assert_eq!(added.name, "Точка 3");
        assert_close(added.u, 0.5);
        assert_close(added.v, 0.5);
    }

    #[test]
    fn qa_locked_note_blocks_all_mutating_actions() {
        let mut tab = self::tab();
        assert!(attach_note(&mut tab, &note_id("note-2"), &loc_id("loc-b")));
        let note = note_id("note-2");
        assert!(set_note_locked(&mut tab, &note, true));
        assert!(!set_note_locked(&mut tab, &note, true));
        tab.selection = Selection::Note(note.clone());
        let project_before = tab.project.clone();
        let undo_before = tab.history.undo_len();
        assert!(!move_note(&mut tab, &note, 10.0, 10.0));
        assert!(!set_note_title(&mut tab, &note, "Нельзя"));
        assert!(!set_note_text(&mut tab, &note, "Нельзя"));
        assert!(!set_note_tone(&mut tab, &note, NoteTone::Wine));
        assert!(!attach_note(&mut tab, &note, &loc_id("loc-a")));
        assert!(!detach_note(&mut tab, &note));
        assert!(!delete_note(&mut tab, &note));
        assert!(!move_selection(&mut tab, 10.0, 10.0));
        assert!(!begin_drag(&mut tab, DragKind::Move));
        assert!(!begin_drag(&mut tab, DragKind::ResizeNote(note.clone())));
        assert!(!begin_note_resize(&mut tab, &note, 120.0));
        assert!(!begin_inline_edit(
            &mut tab,
            InlineTarget::NoteTitle(note.clone())
        ));
        assert!(!begin_inline_edit(
            &mut tab,
            InlineTarget::NoteText(note.clone())
        ));
        assert!(!apply_z_order(&mut tab, ZOrderCommand::SendToBack));
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.history.undo_len(), undo_before);
        assert!(tab.drag.is_none());
        assert!(tab.inline_edit.is_none());
        assert!(!tab.history.in_transaction());

        assert!(tab.undo());
        assert!(!find_note(&tab, "note-2").locked);
        assert!(tab.redo());
        assert!(find_note(&tab, "note-2").locked);
        assert!(set_note_locked(&mut tab, &note, false));
        assert!(set_note_title(&mut tab, &note, "Можно"));
        assert!(detach_note(&mut tab, &note));
    }

    #[test]
    fn qa_locked_path_blocks_all_mutating_actions_and_keeps_undo_available() {
        let mut tab = self::tab();
        let way = path_id("way-1");
        assert!(set_path_shape(&mut tab, &way, PathShape::Flex));
        assert!(set_path_bend(&mut tab, &way, 0.2));
        assert!(set_waypoint(&mut tab, &way, 0, 0.4, 0.1));
        assert!(set_path_locked(&mut tab, &way, true));
        assert!(!set_path_locked(&mut tab, &way, true));
        tab.selection = Selection::Path(way.clone());
        let project_before = tab.project.clone();
        let undo_before = tab.history.undo_len();
        assert!(!set_path_name(&mut tab, &way, "Нельзя"));
        assert!(!set_path_duration(&mut tab, &way, "2 дня"));
        assert!(!set_path_description(&mut tab, &way, "Нельзя"));
        assert!(!set_path_kind(&mut tab, &way, PathKind::Trail));
        assert!(!set_path_bend(&mut tab, &way, 0.5));
        assert!(!set_path_travel_hours(&mut tab, &way, 10.0));
        assert!(!set_path_time(&mut tab, &way, 5.0, TimeUnit::Hour));
        assert!(!set_path_bidirectional(&mut tab, &way, true));
        assert!(!set_path_shape(&mut tab, &way, PathShape::Angular));
        assert!(!set_path_routing(&mut tab, &way, PathRouting::Around));
        assert!(!add_waypoint(&mut tab, &way));
        assert!(!remove_last_waypoint(&mut tab, &way));
        assert!(!reset_waypoints(&mut tab, &way));
        assert!(!set_waypoint(&mut tab, &way, 0, 0.5, 0.5));
        assert!(!swap_path_direction(&mut tab, &way));
        assert!(!delete_path(&mut tab, &way));
        assert!(!begin_drag(
            &mut tab,
            DragKind::Waypoint {
                path_id: way.clone(),
                index: 0,
            }
        ));
        assert!(!begin_inline_edit(
            &mut tab,
            InlineTarget::PathName(way.clone())
        ));
        assert!(!begin_inline_edit(
            &mut tab,
            InlineTarget::PathDuration(way.clone())
        ));
        assert!(!apply_z_order(&mut tab, ZOrderCommand::BringToFront));
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.history.undo_len(), undo_before);
        assert!(tab.drag.is_none());
        assert!(tab.inline_edit.is_none());
        assert!(!tab.history.in_transaction());

        assert!(tab.undo());
        assert!(!find_path(&tab, "way-1").locked);
        assert!(tab.redo());
        assert!(find_path(&tab, "way-1").locked);
        assert!(set_path_locked(&mut tab, &way, false));
        assert!(set_path_name(&mut tab, &way, "Свободный путь"));
        assert!(reset_waypoints(&mut tab, &way));
    }

    #[test]
    fn qa_locked_group_inherits_lock_and_guards_group_and_member_operations() {
        let (mut tab, root, child) = qa_grouped_tab();
        assert!(set_group_locked(&mut tab, &root, true));
        assert!(effective_group_locked(&tab.project, &root));
        assert!(effective_group_locked(&tab.project, &child));
        assert!(effective_location_locked(
            &tab.project,
            find_location(&tab, "loc-a")
        ));
        assert!(effective_location_locked(
            &tab.project,
            find_location(&tab, "loc-b")
        ));
        assert!(effective_note_locked(
            &tab.project,
            find_note(&tab, "note-1")
        ));
        assert!(effective_note_locked(
            &tab.project,
            find_note(&tab, "note-2")
        ));
        let project_before = tab.project.clone();
        let undo_before = tab.history.undo_len();
        assert!(!rename_group(&mut tab, &root, "Нельзя"));
        assert!(!rename_group(&mut tab, &child, "Нельзя"));
        assert!(!set_group_color(&mut tab, &root, GroupColor::Mint));
        assert!(!set_group_color(&mut tab, &child, GroupColor::Mint));
        assert!(!set_group_parent(&mut tab, &child, None));
        assert!(!remove_from_group(
            &mut tab,
            &root,
            &BlockRef::Location(loc_id("loc-a"))
        ));
        assert!(!ungroup(&mut tab, &root));
        assert!(!ungroup(&mut tab, &child));
        assert!(!delete_group(&mut tab, &root));
        assert!(!delete_group(&mut tab, &child));
        assert!(!move_group(&mut tab, &root, 10.0, 10.0));
        assert!(!move_group(&mut tab, &child, 10.0, 10.0));
        tab.selection = Selection::Group(child.clone());
        assert!(!move_selection(&mut tab, 10.0, 10.0));
        assert!(!begin_drag(&mut tab, DragKind::Move));
        tab.selection = Selection::Location(loc_id("loc-a"));
        assert!(!move_selection(&mut tab, 10.0, 10.0));
        assert!(!set_location_title(&mut tab, &loc_id("loc-a"), "Нельзя"));
        assert!(!delete_location(&mut tab, &loc_id("loc-a")));
        assert!(!set_note_title(&mut tab, &note_id("note-1"), "Нельзя"));
        assert!(!delete_note(&mut tab, &note_id("note-1")));
        assert!(!begin_inline_edit(
            &mut tab,
            InlineTarget::NoteTitle(note_id("note-1"))
        ));
        assert_eq!(
            group_blocks(
                &mut tab,
                &[
                    BlockRef::Location(loc_id("loc-a")),
                    BlockRef::Note(note_id("note-1")),
                ]
            ),
            Err(GroupError::Locked)
        );
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.history.undo_len(), undo_before);
        assert!(tab.drag.is_none());
        assert!(tab.inline_edit.is_none());
        assert!(!tab.history.in_transaction());

        assert!(set_group_hidden(&mut tab, &root, true));
        assert!(effective_group_hidden(&tab.project, &child));
        assert!(set_group_hidden(&mut tab, &root, false));
        assert!(set_group_locked(&mut tab, &root, false));
        assert!(move_group(&mut tab, &root, 10.0, 10.0));
        assert!(rename_group(&mut tab, &child, "Дочерняя"));

        // Locking only the child blocks subtree-wide operations on the root but not
        // edits of the unlocked root group itself.
        assert!(set_group_locked(&mut tab, &child, true));
        assert!(!effective_group_locked(&tab.project, &root));
        assert!(!ungroup(&mut tab, &root));
        assert!(!delete_group(&mut tab, &root));
        assert!(!move_group(&mut tab, &root, 5.0, 0.0));
        assert!(rename_group(&mut tab, &root, "Корень"));
        assert!(set_group_locked(&mut tab, &child, false));
    }

    #[test]
    fn qa_set_group_parent_rejects_cycles_self_missing_and_is_history_tracked() {
        let (mut tab, root, child) = qa_grouped_tab();
        let grand = group_id("grp-grand");
        tab.project.groups.push(qa_group(
            "grp-grand",
            "Внуки",
            GroupColor::Violet,
            Some(child.clone()),
        ));
        tab.project
            .notes
            .iter_mut()
            .find(|n| n.id == note_id("note-1"))
            .unwrap()
            .group_id = Some(grand.clone());
        tab.history.clear();
        let project_before = tab.project.clone();
        assert!(!set_group_parent(&mut tab, &child, Some(&child)));
        assert!(!set_group_parent(&mut tab, &root, Some(&root)));
        assert!(!set_group_parent(&mut tab, &root, Some(&child)));
        assert!(!set_group_parent(&mut tab, &root, Some(&grand)));
        assert!(!set_group_parent(&mut tab, &child, Some(&root)));
        assert!(!set_group_parent(&mut tab, &root, None));
        assert!(!set_group_parent(
            &mut tab,
            &child,
            Some(&group_id("grp-missing"))
        ));
        assert!(!set_group_parent(&mut tab, &group_id("grp-missing"), None));
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.history.undo_len(), 0);
        assert!(!tab.history.in_transaction());

        assert!(set_group_parent(&mut tab, &grand, Some(&root)));
        assert_eq!(
            find_group(&tab, grand.as_str()).parent_id,
            Some(root.clone())
        );
        assert_eq!(tab.history.undo_len(), 1);
        assert!(tab.undo());
        assert_eq!(
            find_group(&tab, grand.as_str()).parent_id,
            Some(child.clone())
        );
        assert!(tab.redo());
        assert_eq!(
            find_group(&tab, grand.as_str()).parent_id,
            Some(root.clone())
        );
        assert!(set_group_parent(&mut tab, &grand, None));
        assert_eq!(find_group(&tab, grand.as_str()).parent_id, None);
        assert_eq!(group_root_id(&tab.project, &grand), Some(grand.clone()));
        assert!(set_group_parent(&mut tab, &grand, Some(&child)));
        assert!(!set_group_parent(&mut tab, &child, Some(&grand)));
        assert!(!set_group_parent(&mut tab, &child, Some(&child)));
        assert_eq!(
            group_ancestor_ids(&tab.project, &grand),
            vec![grand.clone(), child.clone(), root.clone()]
        );
        assert_eq!(group_root_id(&tab.project, &grand), Some(root.clone()));
        assert_eq!(
            group_descendant_ids(&tab.project, &root),
            vec![root.clone(), child.clone(), grand.clone()]
        );

        assert!(set_group_locked(&mut tab, &root, true));
        assert!(!set_group_parent(&mut tab, &child, None));
        assert!(!set_group_parent(&mut tab, &grand, None));
        assert!(set_group_locked(&mut tab, &root, false));
        assert!(set_group_locked(&mut tab, &child, true));
        assert!(!set_group_parent(&mut tab, &child, None));
        assert!(!set_group_parent(&mut tab, &grand, None));
    }

    #[test]
    fn qa_move_group_moves_subtree_and_attached_notes_once_and_rejects_locked_subtree() {
        let (mut tab, root, child) = qa_grouped_tab();
        assert!(attach_note(&mut tab, &note_id("note-2"), &loc_id("loc-a")));
        tab.history.clear();
        let loc_a_before = find_location(&tab, "loc-a").clone();
        let loc_b_before = find_location(&tab, "loc-b").clone();
        let note_1_before = find_note(&tab, "note-1").clone();
        let note_2_before = find_note(&tab, "note-2").clone();
        let attachment_before = note_2_before.attachment.clone().expect("attached");
        assert!(move_group(&mut tab, &root, 15.0, 25.0));
        assert_close(find_location(&tab, "loc-a").x, loc_a_before.x + 15.0);
        assert_close(find_location(&tab, "loc-a").y, loc_a_before.y + 25.0);
        assert_close(find_location(&tab, "loc-b").x, loc_b_before.x + 15.0);
        assert_close(find_location(&tab, "loc-b").y, loc_b_before.y + 25.0);
        assert_close(find_note(&tab, "note-1").x, note_1_before.x + 15.0);
        assert_close(find_note(&tab, "note-1").y, note_1_before.y + 25.0);
        assert_close(find_note(&tab, "note-2").x, note_2_before.x + 15.0);
        assert_close(find_note(&tab, "note-2").y, note_2_before.y + 25.0);
        assert_eq!(
            find_note(&tab, "note-2").attachment,
            Some(attachment_before.clone())
        );
        assert_eq!(tab.history.undo_len(), 1);
        assert!(tab.undo());
        assert_eq!(*find_location(&tab, "loc-a"), loc_a_before);
        assert_eq!(*find_location(&tab, "loc-b"), loc_b_before);
        assert_eq!(*find_note(&tab, "note-1"), note_1_before);
        assert_eq!(*find_note(&tab, "note-2"), note_2_before);
        assert!(tab.redo());

        // Moving only the child subtree moves only its own blocks.
        let loc_a_now = find_location(&tab, "loc-a").clone();
        let note_2_now = find_note(&tab, "note-2").clone();
        let loc_b_now = find_location(&tab, "loc-b").clone();
        let note_1_now = find_note(&tab, "note-1").clone();
        assert!(move_group(&mut tab, &child, 5.0, -5.0));
        assert_eq!(*find_location(&tab, "loc-a"), loc_a_now);
        assert_eq!(*find_note(&tab, "note-2"), note_2_now);
        assert_close(find_location(&tab, "loc-b").x, loc_b_now.x + 5.0);
        assert_close(find_location(&tab, "loc-b").y, loc_b_now.y - 5.0);
        assert_close(find_note(&tab, "note-1").x, note_1_now.x + 5.0);
        assert_close(find_note(&tab, "note-1").y, note_1_now.y - 5.0);
        assert_eq!(tab.history.undo_len(), 2);

        assert!(set_group_locked(&mut tab, &child, true));
        let locked_project = tab.project.clone();
        assert!(!move_group(&mut tab, &root, 5.0, 5.0));
        assert!(!move_group(&mut tab, &child, 5.0, 5.0));
        assert_eq!(tab.project, locked_project);
        assert!(set_group_locked(&mut tab, &child, false));
        let after_unlock = tab.project.clone();
        assert!(!move_group(&mut tab, &root, 0.0, 0.0));
        assert!(!move_group(&mut tab, &root, f32::NAN, 1.0));
        assert!(!move_group(&mut tab, &group_id("grp-missing"), 5.0, 5.0));
        assert_eq!(tab.project, after_unlock);
    }

    #[test]
    fn qa_ungroup_lifts_children_and_blocks_to_parent_and_removes_only_group() {
        let (mut tab, root, child) = qa_grouped_tab();
        let grand = group_id("grp-grand");
        tab.project.groups.push(qa_group(
            "grp-grand",
            "Внуки",
            GroupColor::Violet,
            Some(child.clone()),
        ));
        tab.project
            .notes
            .iter_mut()
            .find(|n| n.id == note_id("note-1"))
            .unwrap()
            .group_id = Some(grand.clone());
        tab.history.clear();
        let groups_before = tab.project.groups.len();
        let locs_before = tab.project.locations.len();
        let notes_before = tab.project.notes.len();
        tab.selection = Selection::Group(child.clone());
        assert!(ungroup(&mut tab, &child));
        assert!(group_opt(&tab, child.as_str()).is_none());
        assert_eq!(tab.project.groups.len(), groups_before - 1);
        assert_eq!(
            find_group(&tab, grand.as_str()).parent_id,
            Some(root.clone())
        );
        assert_eq!(find_location(&tab, "loc-b").group_id, Some(root.clone()));
        assert_eq!(find_note(&tab, "note-1").group_id, Some(grand.clone()));
        assert_eq!(find_location(&tab, "loc-a").group_id, Some(root.clone()));
        assert_eq!(find_note(&tab, "note-2").group_id, Some(root.clone()));
        assert_eq!(tab.project.locations.len(), locs_before);
        assert_eq!(tab.project.notes.len(), notes_before);
        assert_eq!(tab.selection, Selection::None);
        assert_eq!(tab.history.undo_len(), 1);
        assert!(tab.undo());
        assert!(group_opt(&tab, child.as_str()).is_some());
        assert!(tab.redo());

        tab.selection = Selection::Group(root.clone());
        assert!(ungroup(&mut tab, &root));
        assert!(group_opt(&tab, root.as_str()).is_none());
        assert_eq!(find_group(&tab, grand.as_str()).parent_id, None);
        assert_eq!(find_location(&tab, "loc-a").group_id, None);
        assert_eq!(find_location(&tab, "loc-b").group_id, None);
        assert_eq!(find_note(&tab, "note-1").group_id, Some(grand.clone()));
        assert_eq!(find_note(&tab, "note-2").group_id, None);
        assert_eq!(
            tab.project
                .groups
                .iter()
                .map(|g| g.id.clone())
                .collect::<Vec<_>>(),
            vec![grand.clone()]
        );
        assert_eq!(tab.selection, Selection::None);
        assert!(!ungroup(&mut tab, &child));

        let (mut locked_tab, root2, child2) = qa_grouped_tab();
        assert!(set_group_locked(&mut locked_tab, &root2, true));
        let before = locked_tab.project.clone();
        assert!(!ungroup(&mut locked_tab, &root2));
        assert_eq!(locked_tab.project, before);
        assert!(set_group_locked(&mut locked_tab, &root2, false));
        assert!(set_location_locked(&mut locked_tab, &loc_id("loc-b"), true));
        let before = locked_tab.project.clone();
        assert!(!ungroup(&mut locked_tab, &child2));
        assert!(!ungroup(&mut locked_tab, &root2));
        assert_eq!(locked_tab.project, before);
    }

    #[test]
    fn qa_delete_group_cascades_subtree_detaches_notes_and_keeps_unrelated_paths() {
        let (mut tab, root, child) = qa_grouped_tab();
        let grand = group_id("grp-grand");
        tab.project.groups.push(qa_group(
            "grp-grand",
            "Внуки",
            GroupColor::Violet,
            Some(child.clone()),
        ));
        tab.project
            .notes
            .iter_mut()
            .find(|n| n.id == note_id("note-1"))
            .unwrap()
            .group_id = Some(grand.clone());
        let external_note = add_note(&mut tab, 20.0, 20.0).expect("extra note");
        assert!(attach_note(&mut tab, &external_note, &loc_id("loc-a")));
        let external_attachment = find_note(&tab, external_note.as_str())
            .attachment
            .clone()
            .expect("external note attached");
        tab.project
            .locations
            .push(qa_extra_location("loc-ext", "pin-ext", 1000.0, 0.0));
        tab.project
            .locations
            .push(qa_extra_location("loc-ext2", "pin-ext2", 1400.0, 0.0));
        let ext_path =
            add_path(&mut tab, &pin("pin-ext"), &pin("pin-a")).expect("path into subtree anchor");
        let keep_path =
            add_path(&mut tab, &pin("pin-ext"), &pin("pin-ext2")).expect("external path");
        tab.history.clear();
        let locs_before = tab.project.locations.len();
        let notes_before = tab.project.notes.len();
        tab.selection = Selection::Group(root.clone());
        assert!(delete_group(&mut tab, &root));
        assert_eq!(tab.history.undo_len(), 1);
        assert!(tab.project.groups.is_empty());
        assert_eq!(tab.project.locations.len(), locs_before - 2);
        assert!(
            tab.project
                .locations
                .iter()
                .all(|l| l.id == loc_id("loc-ext") || l.id == loc_id("loc-ext2"))
        );
        assert!(path_opt(&tab, "way-1").is_none());
        assert!(path_opt(&tab, ext_path.as_str()).is_none());
        assert!(path_opt(&tab, keep_path.as_str()).is_some());
        assert_eq!(tab.project.paths.len(), 1);
        assert_eq!(tab.project.notes.len(), notes_before - 2);
        let kept_note = find_note(&tab, external_note.as_str());
        assert_eq!(kept_note.attachment, None);
        assert_close(kept_note.x, 20.0);
        assert_close(kept_note.y, 20.0);
        assert_eq!(tab.selection, Selection::None);
        assert!(tab.undo());
        assert_eq!(tab.project.groups.len(), 3);
        assert_eq!(tab.project.locations.len(), locs_before);
        assert_eq!(tab.project.notes.len(), notes_before);
        assert_eq!(
            find_note(&tab, external_note.as_str()).attachment,
            Some(external_attachment)
        );
        assert!(path_opt(&tab, "way-1").is_some());
        assert!(tab.redo());
        assert!(tab.project.groups.is_empty());

        let (mut locked, root2, child2) = qa_grouped_tab();
        assert!(set_group_locked(&mut locked, &child2, true));
        let before = locked.project.clone();
        assert!(!delete_group(&mut locked, &root2));
        assert!(!delete_group(&mut locked, &child2));
        assert_eq!(locked.project, before);
        assert!(set_group_locked(&mut locked, &child2, false));
        assert!(set_path_locked(&mut locked, &path_id("way-1"), true));
        let before = locked.project.clone();
        assert!(!delete_group(&mut locked, &root2));
        assert_eq!(locked.project, before);
        assert!(set_path_locked(&mut locked, &path_id("way-1"), false));
        let ext_note = add_note(&mut locked, 10.0, 10.0).expect("note");
        assert!(attach_note(&mut locked, &ext_note, &loc_id("loc-a")));
        assert!(set_note_locked(&mut locked, &ext_note, true));
        let before = locked.project.clone();
        assert!(!delete_group(&mut locked, &root2));
        assert_eq!(locked.project, before);
        assert!(set_note_locked(&mut locked, &ext_note, false));
        assert!(delete_group(&mut locked, &root2));
        assert!(locked.project.groups.is_empty());
        assert!(locked.project.locations.is_empty());
        assert_eq!(locked.project.notes.len(), 1);
        assert_eq!(locked.project.notes[0].attachment, None);
    }

    #[test]
    fn qa_remove_from_group_removes_member_and_cleans_empty_group_chain() {
        let (mut tab, root, child) = qa_grouped_tab();
        assert!(remove_from_group(
            &mut tab,
            &root,
            &BlockRef::Location(loc_id("loc-a"))
        ));
        assert_eq!(find_location(&tab, "loc-a").group_id, None);
        assert!(group_opt(&tab, root.as_str()).is_some());
        assert_eq!(find_note(&tab, "note-2").group_id, Some(root.clone()));
        assert!(!remove_from_group(
            &mut tab,
            &root,
            &BlockRef::Location(loc_id("loc-a"))
        ));
        assert!(!remove_from_group(
            &mut tab,
            &group_id("grp-missing"),
            &BlockRef::Note(note_id("note-2"))
        ));
        assert!(!remove_from_group(
            &mut tab,
            &root,
            &BlockRef::Location(loc_id("loc-b"))
        ));
        assert_eq!(find_location(&tab, "loc-b").group_id, Some(child.clone()));
        assert!(set_group_locked(&mut tab, &child, true));
        assert!(!remove_from_group(
            &mut tab,
            &child,
            &BlockRef::Location(loc_id("loc-b"))
        ));
        assert!(set_group_locked(&mut tab, &child, false));
        assert!(set_note_locked(&mut tab, &note_id("note-1"), true));
        assert!(!remove_from_group(
            &mut tab,
            &child,
            &BlockRef::Note(note_id("note-1"))
        ));
        assert!(set_note_locked(&mut tab, &note_id("note-1"), false));
        assert!(remove_from_group(
            &mut tab,
            &child,
            &BlockRef::Note(note_id("note-1"))
        ));
        assert!(group_opt(&tab, child.as_str()).is_some());
        assert!(remove_from_group(
            &mut tab,
            &child,
            &BlockRef::Location(loc_id("loc-b"))
        ));
        assert!(group_opt(&tab, child.as_str()).is_none());
        assert!(group_opt(&tab, root.as_str()).is_some());
        assert_eq!(find_location(&tab, "loc-b").group_id, None);

        let mut cascade = self::tab();
        let r = group_id("grp-root");
        let c = group_id("grp-child");
        cascade
            .project
            .groups
            .push(qa_group("grp-root", "Корень", GroupColor::Gold, None));
        cascade.project.groups.push(qa_group(
            "grp-child",
            "Ребёнок",
            GroupColor::Mint,
            Some(r.clone()),
        ));
        for loc in &mut cascade.project.locations {
            loc.group_id = if loc.id == loc_id("loc-b") {
                Some(c.clone())
            } else {
                None
            };
        }
        for note in &mut cascade.project.notes {
            note.group_id = None;
        }
        cascade.history.clear();
        assert!(remove_from_group(
            &mut cascade,
            &c,
            &BlockRef::Location(loc_id("loc-b"))
        ));
        assert!(group_opt(&cascade, c.as_str()).is_none());
        assert!(group_opt(&cascade, r.as_str()).is_none());
    }
}

mod qa_settings_recovery_and_integration_tests {
    use super::*;

    use std::fs;
    use std::time::{Duration, Instant};

    use egui::{Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
    use serde_json::json;

    use crate::assets::{AVIF_QUALITY, encode_avif_rgba};
    use crate::demo::{
        DEMO_GROUP_ID, DEMO_HARBOR_ID, DEMO_RUMOR_NOTE_ID, DEMO_SALT_ROAD_ID, demo_tab,
    };
    use crate::ui::{
        ChromeAction, ConfirmChoice, SaveDialogAction, SaveMode, SaveTarget, capture_modal_sizes,
        restore_modal_sizes,
    };

    fn qa_screen_input(events: Vec<Event>) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
            events,
            ..RawInput::default()
        }
    }

    fn qa_app_frame(
        ctx: &Context,
        app: &mut GridMapApp,
        input: RawInput,
    ) -> Vec<egui::epaint::ClippedShape> {
        let mut output = ctx.run_ui(input, |ui| {
            let mut frame = eframe::Frame::_new_kittest();
            eframe::App::ui(app, ui, &mut frame);
        });
        let shapes = std::mem::take(&mut output.shapes);
        output.textures_delta.clear();
        shapes
    }

    fn qa_run_in_ui<R>(
        ctx: &Context,
        input: RawInput,
        mut run: impl FnMut(&mut egui::Ui) -> R,
    ) -> R {
        let mut result = None;
        let mut output = ctx.run_ui(input, |ui| {
            result = Some(run(ui));
        });
        output.textures_delta.clear();
        result.expect("run_ui must invoke the closure exactly once")
    }

    fn qa_visit_shape(shape: &egui::Shape, visit: &mut impl FnMut(&egui::Shape)) {
        visit(shape);
        if let egui::Shape::Vec(children) = shape {
            for child in children {
                qa_visit_shape(child, visit);
            }
        }
    }

    fn qa_text_positions(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Pos2, Vec2)> {
        let mut out = Vec::new();
        for clipped in shapes {
            qa_visit_shape(&clipped.shape, &mut |shape| {
                if let egui::Shape::Text(text) = shape {
                    out.push((text.galley.text().to_owned(), text.pos, text.galley.size()));
                }
            });
        }
        out
    }

    fn qa_pointer_button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn qa_key_event(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers,
        }
    }

    fn qa_click_app_label(
        ctx: &Context,
        app: &mut GridMapApp,
        label: &str,
    ) -> Vec<egui::epaint::ClippedShape> {
        let _ = qa_app_frame(ctx, app, qa_screen_input(Vec::new()));
        let shapes = qa_app_frame(ctx, app, qa_screen_input(Vec::new()));
        let target = qa_text_positions(&shapes)
            .into_iter()
            .find(|(text, _, _)| text == label)
            .map(|(_, pos, size)| pos + size * 0.5)
            .unwrap_or_else(|| panic!("App frame must paint «{label}»"));
        let now = ctx.input(|input| input.time);
        let mut press = qa_screen_input(vec![
            Event::PointerMoved(target),
            qa_pointer_button(target, true),
        ]);
        press.time = Some(now + 1.0);
        let _ = qa_app_frame(ctx, app, press);
        let mut release = qa_screen_input(vec![qa_pointer_button(target, false)]);
        release.time = Some(now + 1.05);
        qa_app_frame(ctx, app, release)
    }

    #[test]
    fn qa_settings_defaults_and_load_missing_corrupt_or_partial_returns_defaults() {
        let defaults = AppSettings::default();
        assert_eq!(defaults.window, None);
        assert_eq!(defaults.calculator, None);
        assert_eq!(defaults.modal_sizes, SavedModalSizes::default());
        assert_eq!(defaults.path_templates, default_path_templates());
        assert_eq!(defaults.selected_path_template, 0);
        assert_eq!(defaults.avif_quality, DEFAULT_AVIF_QUALITY);
        assert_eq!(DEFAULT_AVIF_QUALITY, 75);
        assert_eq!(defaults.avif_quality_f32(), 75.0);

        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("missing.json");
        assert_eq!(load_settings(&missing), defaults);

        let corrupt = dir.path().join("corrupt.json");
        fs::write(&corrupt, "{not valid json").unwrap();
        assert_eq!(load_settings(&corrupt), defaults);
        assert_eq!(fs::read_to_string(&corrupt).unwrap(), "{not valid json");

        let wrong_type = dir.path().join("wrong.json");
        fs::write(&wrong_type, r#"{"avifQuality":"high"}"#).unwrap();
        assert_eq!(load_settings(&wrong_type), defaults);

        let empty = dir.path().join("empty.json");
        fs::write(&empty, "{}").unwrap();
        assert_eq!(load_settings(&empty), defaults);

        let partial = dir.path().join("partial.json");
        fs::write(&partial, r#"{"avifQuality":42}"#).unwrap();
        let loaded = load_settings(&partial);
        assert_eq!(loaded.avif_quality, 42);
        assert_eq!(loaded.path_templates, defaults.path_templates);
        assert_eq!(loaded.selected_path_template, 0);

        let clamped = dir.path().join("clamped.json");
        fs::write(&clamped, r#"{"avifQuality":200,"selectedPathTemplate":99}"#).unwrap();
        let loaded = load_settings(&clamped);
        assert_eq!(loaded.avif_quality, MAX_AVIF_QUALITY);
        assert_eq!(loaded.selected_path_template, 2);
        fs::write(&clamped, r#"{"avifQuality":0,"selectedPathTemplate":7}"#).unwrap();
        let loaded = load_settings(&clamped);
        assert_eq!(loaded.avif_quality, MIN_AVIF_QUALITY);
        assert_eq!(loaded.selected_path_template, 2);
    }

    #[test]
    fn qa_settings_normalize_sanitize_and_window_clamping() {
        let mut settings = AppSettings {
            avif_quality: 0,
            selected_path_template: 99,
            window: Some(WindowState {
                x: f32::NAN,
                y: 0.0,
                width: 1440.0,
                height: 900.0,
                maximized: false,
            }),
            calculator: Some(RectState {
                x: 10.0,
                y: 20.0,
                width: 0.0,
                height: 300.0,
            }),
            modal_sizes: SavedModalSizes {
                save_dialog: Some([520.0, 620.0]),
                shortcuts: Some([f32::NAN, 360.0]),
                about: Some([-10.0, 260.0]),
                settings: Some([0.0, 0.0]),
                export: Some([f32::INFINITY, 320.0]),
                restore: Some([540.0, 0.0]),
            },
            ..AppSettings::default()
        };
        settings.normalize();
        assert_eq!(settings.avif_quality, 1);
        assert_eq!(settings.selected_path_template, 2);
        assert_eq!(settings.window, None);
        assert_eq!(settings.calculator, None);
        assert_eq!(settings.modal_sizes.save_dialog, Some([520.0, 620.0]));
        assert_eq!(settings.modal_sizes.shortcuts, None);
        assert_eq!(settings.modal_sizes.about, None);
        assert_eq!(settings.modal_sizes.settings, None);
        assert_eq!(settings.modal_sizes.export, None);
        assert_eq!(settings.modal_sizes.restore, None);

        let mut valid = AppSettings {
            avif_quality: 250,
            selected_path_template: 1,
            window: Some(WindowState {
                x: 100.0,
                y: 120.0,
                width: 500.0,
                height: 300.0,
                maximized: true,
            }),
            calculator: Some(RectState {
                x: 10.5,
                y: 20.5,
                width: 460.0,
                height: 420.0,
            }),
            ..AppSettings::default()
        };
        valid.normalize();
        assert_eq!(valid.avif_quality, 100);
        assert_eq!(valid.avif_quality_f32(), 100.0);
        assert_eq!(valid.selected_template_index(), 1);
        assert_eq!(
            valid.window,
            Some(WindowState {
                x: 100.0,
                y: 120.0,
                width: MIN_WINDOW_WIDTH,
                height: MIN_WINDOW_HEIGHT,
                maximized: true,
            })
        );
        assert_eq!(
            valid.calculator,
            Some(RectState {
                x: 10.5,
                y: 20.5,
                width: 460.0,
                height: 420.0,
            })
        );

        let mut raw = AppSettings {
            avif_quality: 200,
            ..AppSettings::default()
        };
        assert_eq!(raw.avif_quality_f32(), 100.0);
        raw.avif_quality = 0;
        assert_eq!(raw.avif_quality_f32(), 1.0);
        raw.selected_path_template = 12;
        assert_eq!(raw.selected_template_index(), 2);

        // A window intersecting a monitor keeps its position; only the size is clamped.
        let offscreen = WindowState {
            x: -500.0,
            y: -400.0,
            width: 300.0,
            height: 200.0,
            maximized: false,
        };
        assert_eq!(
            clamp_window_state(&offscreen, [1920.0, 1080.0]),
            WindowState {
                x: -500.0,
                y: -400.0,
                width: MIN_WINDOW_WIDTH,
                height: MIN_WINDOW_HEIGHT,
                maximized: false,
            }
        );
        let beyond = WindowState {
            x: 1500.0,
            y: 900.0,
            width: 1100.0,
            height: 700.0,
            maximized: false,
        };
        assert_eq!(clamp_window_state(&beyond, [1920.0, 1080.0]), beyond);
        let oversized = WindowState {
            x: 10.0,
            y: 10.0,
            width: 3000.0,
            height: 2000.0,
            maximized: true,
        };
        assert_eq!(
            clamp_window_state(&oversized, [1920.0, 1080.0]),
            WindowState {
                x: 10.0,
                y: 10.0,
                width: 1920.0,
                height: 1080.0,
                maximized: true,
            }
        );
        let tiny = WindowState {
            x: 5.0,
            y: 5.0,
            width: 1440.0,
            height: 900.0,
            maximized: false,
        };
        assert_eq!(
            clamp_window_state(&tiny, [800.0, 600.0]),
            WindowState {
                x: 5.0,
                y: 5.0,
                width: 800.0,
                height: 600.0,
                maximized: false,
            }
        );
        // A window outside every monitor is moved to the nearest one and centered.
        let far = WindowState {
            x: 5000.0,
            y: 5000.0,
            width: 1100.0,
            height: 700.0,
            maximized: false,
        };
        assert_eq!(
            clamp_window_state(&far, [1920.0, 1080.0]),
            WindowState {
                x: 410.0,
                y: 190.0,
                width: 1100.0,
                height: 700.0,
                maximized: false,
            }
        );
        let nan = WindowState {
            x: f32::NAN,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
            maximized: false,
        };
        assert_eq!(
            clamp_window_state(&nan, [1920.0, 1080.0]),
            WindowState::default_window()
        );
        assert_eq!(
            clamp_window_state(&tiny, [0.0, 0.0]),
            sanitize_window_state(&tiny).unwrap()
        );
        // Multi-monitor work areas: a window on a secondary monitor (positive or
        // negative origin) stays in place, and maximized keeps its restored position.
        let primary = crate::geometry::Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let secondary = crate::geometry::Rect::new(1920.0, 0.0, 1920.0, 1080.0);
        let left_secondary = crate::geometry::Rect::new(-1920.0, 0.0, 1920.0, 1080.0);
        let on_secondary = WindowState {
            x: 2100.0,
            y: 120.0,
            width: 1200.0,
            height: 800.0,
            maximized: false,
        };
        assert_eq!(
            clamp_window_state_with_monitors(&on_secondary, &[primary, secondary, left_secondary]),
            on_secondary,
            "valid secondary window must not be moved to the primary monitor"
        );
        let on_left = WindowState {
            x: -1800.0,
            y: 100.0,
            width: 1400.0,
            height: 900.0,
            maximized: false,
        };
        assert_eq!(
            clamp_window_state_with_monitors(&on_left, &[primary, secondary, left_secondary]),
            on_left
        );
        let max_on_left = WindowState {
            x: -1600.0,
            y: 50.0,
            width: 2400.0,
            height: 1400.0,
            maximized: true,
        };
        assert_eq!(
            clamp_window_state_with_monitors(&max_on_left, &[primary, left_secondary]),
            WindowState {
                x: -1600.0,
                y: 50.0,
                width: 1920.0,
                height: 1080.0,
                maximized: true,
            }
        );
        let far_right = WindowState {
            x: 5000.0,
            y: 5000.0,
            width: 1100.0,
            height: 700.0,
            maximized: false,
        };
        assert_eq!(
            clamp_window_state_with_monitors(&far_right, &[primary, secondary, left_secondary]),
            WindowState {
                x: 2330.0,
                y: 190.0,
                width: 1100.0,
                height: 700.0,
                maximized: false,
            }
        );
        assert_eq!(
            clamp_window_state_with_monitors(&on_secondary, &[]),
            sanitize_window_state(&on_secondary).unwrap()
        );
        let degenerate = crate::geometry::Rect::new(0.0, 0.0, 0.0, 0.0);
        assert_eq!(
            clamp_window_state_with_monitors(&on_secondary, &[degenerate]),
            sanitize_window_state(&on_secondary).unwrap()
        );
        assert_eq!(
            sanitize_window_state(&WindowState {
                x: 0.0,
                y: 0.0,
                width: -1.0,
                height: 900.0,
                maximized: false,
            }),
            None
        );
        assert_eq!(
            sanitize_rect_state(&RectState {
                x: 0.0,
                y: 0.0,
                width: 460.0,
                height: f32::INFINITY,
            }),
            None
        );
        assert_eq!(WindowState::default_window().width, DEFAULT_WINDOW_WIDTH);
        assert_eq!(WindowState::default_window().height, DEFAULT_WINDOW_HEIGHT);
    }

    #[test]
    fn qa_settings_save_atomic_roundtrip_templates_and_modal_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir
            .path()
            .join("nested")
            .join("GridMapHelper")
            .join("settings.json");
        let mut templates = default_path_templates();
        templates[1] = PathTemplate {
            kind: PathKind::Secret,
            shape: PathShape::Angular,
            routing: PathRouting::Around,
            bidirectional: true,
        };
        let settings = AppSettings {
            avif_quality: 42,
            selected_path_template: 2,
            path_templates: templates,
            window: Some(WindowState {
                x: 12.0,
                y: 34.0,
                width: 1440.0,
                height: 900.0,
                maximized: true,
            }),
            calculator: Some(RectState {
                x: 20.0,
                y: 30.0,
                width: 460.0,
                height: 420.0,
            }),
            modal_sizes: SavedModalSizes {
                save_dialog: Some([520.0, 620.0]),
                settings: Some([560.0, 460.0]),
                ..SavedModalSizes::default()
            },
        };
        save_settings_atomic(&path, &settings).expect("save");
        assert!(path.is_file());
        let loaded = load_settings(&path);
        assert_eq!(loaded, settings);
        assert!(loaded.path_templates[1].bidirectional);
        assert_eq!(loaded.path_templates[1].routing, PathRouting::Around);
        let json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(json["avifQuality"], 42);
        assert_eq!(json["selectedPathTemplate"], 2);
        assert_eq!(json["pathTemplates"].as_array().unwrap().len(), 3);
        assert_eq!(json["pathTemplates"][1]["kind"], "secret");
        assert_eq!(json["pathTemplates"][1]["shape"], "angular");
        assert_eq!(json["pathTemplates"][1]["routing"], "around");
        assert_eq!(json["pathTemplates"][1]["bidirectional"], true);
        assert_eq!(json["modalSizes"]["saveDialog"], json!([520.0, 620.0]));
        assert!(json["modalSizes"].get("shortcuts").is_none());
        let entries: Vec<String> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["settings.json".to_owned()]);

        let bad = AppSettings {
            avif_quality: 250,
            selected_path_template: 99,
            ..AppSettings::default()
        };
        save_settings_atomic(&path, &bad).unwrap();
        let loaded = load_settings(&path);
        assert_eq!(loaded.avif_quality, 100);
        assert_eq!(loaded.selected_path_template, 2);
    }

    #[test]
    fn qa_path_template_serde_defaults_and_settings_partial_json() {
        let template = PathTemplate {
            kind: PathKind::Trail,
            shape: PathShape::Flex,
            routing: PathRouting::Around,
            bidirectional: true,
        };
        let json = serde_json::to_string(&template).unwrap();
        assert!(json.contains("\"kind\":\"trail\""));
        assert!(json.contains("\"shape\":\"flex\""));
        assert!(json.contains("\"routing\":\"around\""));
        assert!(json.contains("\"bidirectional\":true"));
        assert_eq!(
            serde_json::from_str::<PathTemplate>(&json).unwrap(),
            template
        );
        let partial: PathTemplate = serde_json::from_str(r#"{"kind":"secret"}"#).unwrap();
        assert_eq!(
            partial,
            PathTemplate {
                kind: PathKind::Secret,
                ..PathTemplate::default()
            }
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r#"{"pathTemplates":[{"kind":"trail","shape":"angular","routing":"around","bidirectional":true},{},{"kind":"secret"}]}"#,
        )
        .unwrap();
        let loaded = load_settings(&path);
        assert_eq!(loaded.path_templates.len(), 3);
        assert_eq!(loaded.path_templates[0].kind, PathKind::Trail);
        assert_eq!(loaded.path_templates[0].shape, PathShape::Angular);
        assert_eq!(loaded.path_templates[0].routing, PathRouting::Around);
        assert!(loaded.path_templates[0].bidirectional);
        assert_eq!(loaded.path_templates[1], PathTemplate::default());
        assert_eq!(
            loaded.path_templates[2],
            PathTemplate {
                kind: PathKind::Secret,
                ..PathTemplate::default()
            }
        );
    }

    #[test]
    fn qa_recovery_write_list_restore_and_remove_snapshot_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let source_path = dir.path().join("atlas.gridmap");
        let mut tab = demo_tab(TabId::new(7));
        tab.project.title = "Восстановленный атлас".to_owned();
        tab.current_path = Some(source_path.clone());
        tab.camera = crate::geometry::Camera::from_viewport(&Viewport {
            x: 123.0,
            y: -45.0,
            zoom: 1.25,
        });
        let entry = write_recovery_snapshot(dir.path(), TabId::new(7), &tab).expect("snapshot");
        assert_eq!(entry.id, recovery_id(TabId::new(7)));
        assert_eq!(entry.title, "Восстановленный атлас");
        assert_eq!(entry.source_path, Some(source_path.clone()));
        assert!(!entry.saved_at.is_empty());
        assert!(chrono::DateTime::parse_from_rfc3339(&entry.saved_at).is_ok());
        assert!(entry.recovery_file.is_file());
        assert_eq!(
            entry.recovery_file.extension().and_then(|ext| ext.to_str()),
            Some("gridmap")
        );
        let loaded_file =
            crate::persistence::read_project_file(&entry.recovery_file).expect("valid snapshot");
        assert_eq!(loaded_file.project, tab.project);
        assert_eq!(loaded_file.viewport.map(|v| v.zoom), Some(1.25));
        let listed = list_recovery_entries(dir.path());
        assert_eq!(listed, vec![entry.clone()]);
        assert_eq!(fs::read_dir(dir.path()).unwrap().flatten().count(), 2);
        let restored = restore_tab_from_entry(&entry).expect("restore");
        assert_eq!(restored.tab_id, TabId(0));
        assert!(restored.dirty());
        assert_eq!(restored.current_path, Some(source_path.clone()));
        assert_eq!(restored.project, tab.project);
        assert_eq!(restored.history.undo_len(), 0);
        let viewport = restored.camera.to_viewport();
        assert_close(viewport.x, 123.0);
        assert_close(viewport.y, -45.0);
        assert_close(viewport.zoom, 1.25);
        for location in &restored.project.locations {
            assert!(restored.assets.contains_key(&location.image));
        }
        assert!(!source_path.exists());
        assert!(remove_recovery(dir.path(), &entry.id));
        assert!(!remove_recovery(dir.path(), &entry.id));
        assert!(list_recovery_entries(dir.path()).is_empty());
        assert!(!remove_recovery(dir.path(), "../evil"));
    }

    #[test]
    fn qa_recovery_list_skips_and_cleans_invalid_manifests_and_orphans() {
        let dir = tempfile::tempdir().unwrap();
        let valid_tab = demo_tab(TabId::new(1));
        let valid = write_recovery_snapshot(dir.path(), TabId::new(1), &valid_tab).unwrap();
        fs::write(dir.path().join("bad.recovery.json"), "{broken").unwrap();
        fs::write(dir.path().join("bad.gridmap"), "not a project").unwrap();
        let mismatch = json!({
            "id": "mismatch", "title": "Mismatch", "sourcePath": null,
            "savedAt": "2027-01-01T00:00:00Z", "recoveryFile": "other.gridmap"
        });
        fs::write(
            dir.path().join("mismatch.recovery.json"),
            mismatch.to_string(),
        )
        .unwrap();
        fs::write(dir.path().join("mismatch.gridmap"), "{}").unwrap();
        let missing = json!({
            "id": "missing", "title": "Missing", "sourcePath": null,
            "savedAt": "2027-01-01T00:00:00Z", "recoveryFile": "missing.gridmap"
        });
        fs::write(
            dir.path().join("missing.recovery.json"),
            missing.to_string(),
        )
        .unwrap();
        let corrupt = json!({
            "id": "corrupt", "title": "Corrupt", "sourcePath": null,
            "savedAt": "2027-01-01T00:00:00Z", "recoveryFile": "corrupt.gridmap"
        });
        fs::write(
            dir.path().join("corrupt.recovery.json"),
            corrupt.to_string(),
        )
        .unwrap();
        fs::write(dir.path().join("corrupt.gridmap"), "{not gridmap").unwrap();
        fs::write(dir.path().join("orphan.gridmap"), "{}").unwrap();
        fs::write(dir.path().join("notes.txt"), "keep").unwrap();
        let evil = json!({
            "id": "evil", "title": "Evil", "sourcePath": null,
            "savedAt": "2027-01-01T00:00:00Z", "recoveryFile": "../evil.gridmap"
        });
        fs::write(dir.path().join("evil.recovery.json"), evil.to_string()).unwrap();

        let listed = list_recovery_entries(dir.path());
        assert_eq!(listed, vec![valid.clone()]);
        assert!(!dir.path().join("bad.recovery.json").exists());
        assert!(!dir.path().join("bad.gridmap").exists());
        assert!(!dir.path().join("mismatch.recovery.json").exists());
        assert!(!dir.path().join("mismatch.gridmap").exists());
        assert!(!dir.path().join("missing.recovery.json").exists());
        assert!(!dir.path().join("corrupt.recovery.json").exists());
        assert!(!dir.path().join("corrupt.gridmap").exists());
        assert!(!dir.path().join("orphan.gridmap").exists());
        assert!(!dir.path().join("evil.recovery.json").exists());
        assert!(dir.path().join("notes.txt").exists());
        assert!(valid.recovery_file.exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().flatten().count(), 3);
        assert!(list_recovery_entries(&dir.path().join("does-not-exist")).is_empty());
    }

    #[test]
    fn qa_recovery_manager_tick_interval_and_clean_tab_removal() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = RecoveryManager::new(dir.path());
        assert_eq!(manager.dir(), dir.path());
        assert_eq!(manager.last_snapshot_at(), None);
        assert_eq!(manager.next_due(), None);
        let mut tabs = TabSet::new();
        let dirty_id = tabs.new_tab();
        let clean_id = tabs.new_tab();
        assert!(set_project_title(
            tabs.get_mut(dirty_id).unwrap(),
            "Грязный"
        ));
        assert!(tabs.get(dirty_id).unwrap().dirty());
        assert!(!tabs.get(clean_id).unwrap().dirty());
        let t0 = Instant::now();
        assert_eq!(manager.tick(t0, &tabs), 1);
        assert_eq!(manager.last_snapshot_at(), Some(t0));
        assert_eq!(manager.next_due(), Some(t0 + RECOVERY_INTERVAL));
        assert_eq!(manager.list().len(), 1);
        assert_eq!(manager.list()[0].id, recovery_id(dirty_id));
        assert_eq!(manager.tick(t0 + Duration::from_secs(10), &tabs), 0);
        assert_eq!(manager.tick(t0 + RECOVERY_INTERVAL, &tabs), 1);
        assert_eq!(manager.list().len(), 1);
        assert!(tabs.get_mut(dirty_id).unwrap().undo());
        assert!(!tabs.get(dirty_id).unwrap().dirty());
        assert_eq!(manager.snapshot_dirty_tabs(&tabs), 0);
        assert!(manager.list().is_empty());
        assert!(set_project_title(
            tabs.get_mut(clean_id).unwrap(),
            "Снова грязный"
        ));
        manager.reset_timer();
        assert_eq!(manager.next_due(), None);
        assert_eq!(manager.tick(t0 + Duration::from_secs(1), &tabs), 1);
        assert!(manager.remove_for_tab(clean_id));
        assert!(!manager.remove_for_tab(clean_id));
        assert!(manager.list().is_empty());
        let entry =
            write_recovery_snapshot(dir.path(), dirty_id, tabs.get(dirty_id).unwrap()).unwrap();
        assert_eq!(manager.list(), vec![entry.clone()]);
        assert!(manager.remove_entry(&entry.id));
        assert!(manager.list().is_empty());
    }

    #[test]
    fn qa_recovery_prompt_autostart_restore_and_discard_flows() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let source_path = dir.path().join("user-atlas.gridmap");
        let mut snap_tab = demo_tab(TabId::new(42));
        snap_tab.project.title = "Снимок".to_owned();
        snap_tab.current_path = Some(source_path.clone());
        let entry = write_recovery_snapshot(dir.path(), TabId::new(42), &snap_tab).unwrap();

        let mut app = GridMapApp::new_headless_with_demo();
        app.recovery = RecoveryManager::new(dir.path().to_path_buf());
        let tabs_before = app.tabs.len();
        assert_eq!(app.load_recovery_prompt(), 1);
        assert_eq!(app.recovery_prompt.clone(), Some(vec![entry.clone()]));
        assert!(app.any_modal_open());
        assert_eq!(app.tick_recovery_at(Instant::now()), 0);
        app.resolve_recovery_choice(&ctx, RecoveryChoice::None);
        assert!(app.recovery_prompt.is_some());
        assert_eq!(app.tabs.len(), tabs_before);
        app.resolve_recovery_choice(&ctx, RecoveryChoice::Restore);
        assert!(app.recovery_prompt.is_none());
        assert!(!app.any_modal_open());
        assert_eq!(app.tabs.len(), tabs_before + 1);
        let restored_id = app.tabs.active_id().unwrap();
        let restored = app.tabs.get(restored_id).unwrap();
        assert!(restored.dirty());
        assert_eq!(restored.current_path, Some(source_path.clone()));
        assert_eq!(restored.project, snap_tab.project);
        assert_eq!(restored.history.undo_len(), 0);
        assert!(restored_id.get() != 0);
        assert!(!source_path.exists());
        assert!(list_recovery_entries(dir.path()).is_empty());
        assert!(app.toasts.iter().any(|t| {
            t.kind == ToastKind::Success && t.message.contains("Восстановлено вкладок: 1")
        }));

        let discard_dir = tempfile::tempdir().unwrap();
        write_recovery_snapshot(discard_dir.path(), TabId::new(43), &snap_tab).unwrap();
        let mut discard_app = GridMapApp::new_headless_with_demo();
        discard_app.recovery = RecoveryManager::new(discard_dir.path().to_path_buf());
        assert_eq!(discard_app.load_recovery_prompt(), 1);
        let tabs_before = discard_app.tabs.len();
        discard_app.resolve_recovery_choice(&ctx, RecoveryChoice::Discard);
        assert!(discard_app.recovery_prompt.is_none());
        assert_eq!(discard_app.tabs.len(), tabs_before);
        assert!(list_recovery_entries(discard_dir.path()).is_empty());
        assert!(
            discard_app
                .toasts
                .iter()
                .any(|t| { t.kind == ToastKind::Info && t.message.contains("удалены") })
        );

        let broken_dir = tempfile::tempdir().unwrap();
        let broken = write_recovery_snapshot(broken_dir.path(), TabId::new(44), &snap_tab).unwrap();
        let mut broken_app = GridMapApp::new_headless_with_demo();
        broken_app.recovery = RecoveryManager::new(broken_dir.path().to_path_buf());
        assert_eq!(broken_app.load_recovery_prompt(), 1);
        fs::remove_file(&broken.recovery_file).unwrap();
        let tabs_before = broken_app.tabs.len();
        broken_app.resolve_recovery_choice(&ctx, RecoveryChoice::Restore);
        assert_eq!(broken_app.tabs.len(), tabs_before);
        assert!(broken_app.toasts.iter().any(|t| {
            t.kind == ToastKind::Alert && t.message.contains("Не удалось восстановить снимков: 1")
        }));
        assert!(broken_app.recovery_prompt.is_none());
        assert!(list_recovery_entries(broken_dir.path()).is_empty());
    }

    #[test]
    fn qa_recovery_snapshots_removed_after_save_clean_close_and_exit() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = GridMapApp::new_headless_with_demo();
        app.recovery = RecoveryManager::new(dir.path().to_path_buf());
        let tab_id = app.tabs.active_id().unwrap();
        assert!(set_project_title(
            app.tabs.get_mut(tab_id).unwrap(),
            "Сохранение"
        ));
        assert_eq!(app.tick_recovery_at(Instant::now()), 1);
        assert_eq!(list_recovery_entries(dir.path()).len(), 1);
        let save_path = dir.path().join("saved.gridmap");
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id,
                target: SaveTarget {
                    path: save_path.clone(),
                    mode: SaveMode::NewFile,
                    name: "saved.gridmap".to_owned(),
                    format: FileFormat::V2Cbor,
                },
                title: "Сохранение".to_owned(),
            },
        );
        assert!(save_path.is_file());
        assert!(!app.tabs.get(tab_id).unwrap().dirty());
        assert!(
            list_recovery_entries(dir.path()).is_empty(),
            "snapshot must be removed after save"
        );

        let close_dir = tempfile::tempdir().unwrap();
        let mut close_app = GridMapApp::new_headless_with_demo();
        close_app.recovery = RecoveryManager::new(close_dir.path().to_path_buf());
        let demo_id = close_app.tabs.active_id().unwrap();
        assert!(!close_app.tabs.get(demo_id).unwrap().dirty());
        write_recovery_snapshot(
            close_dir.path(),
            demo_id,
            close_app.tabs.get(demo_id).unwrap(),
        )
        .unwrap();
        assert_eq!(list_recovery_entries(close_dir.path()).len(), 1);
        close_app.request_close_tab(&ctx, demo_id);
        assert!(close_app.confirm.is_none());
        assert!(list_recovery_entries(close_dir.path()).is_empty());

        let exit_dir = tempfile::tempdir().unwrap();
        let mut exit_app = GridMapApp::new_headless_with_demo();
        exit_app.recovery = RecoveryManager::new(exit_dir.path().to_path_buf());
        let exit_tab = exit_app.tabs.active_id().unwrap();
        assert!(set_project_title(
            exit_app.tabs.get_mut(exit_tab).unwrap(),
            "Выход"
        ));
        assert_eq!(exit_app.tick_recovery_at(Instant::now()), 1);
        assert_eq!(list_recovery_entries(exit_dir.path()).len(), 1);
        exit_app.request_exit(&ctx);
        assert!(exit_app.confirm.is_some());
        exit_app.resolve_confirm(&ctx, ConfirmChoice::Cancel);
        assert!(exit_app.confirm.is_none());
        assert!(!exit_app.exit_requested);
        assert_eq!(list_recovery_entries(exit_dir.path()).len(), 1);
        exit_app.request_exit(&ctx);
        exit_app.resolve_confirm(&ctx, ConfirmChoice::Confirm);
        assert!(exit_app.exit_requested);
        assert!(
            list_recovery_entries(exit_dir.path()).is_empty(),
            "confirmed exit removes snapshots"
        );
    }

    #[test]
    fn qa_f4_modal_sizes_roundtrip_through_app_settings_and_json() {
        let ctx = Context::default();
        let sizes = SavedModalSizes {
            save_dialog: Some([520.0, 621.0]),
            shortcuts: Some([561.0, 361.0]),
            about: Some([449.0, 261.0]),
            settings: Some([600.0, 480.0]),
            export: Some([441.0, 321.0]),
            restore: Some([541.0, 361.0]),
        };
        restore_modal_sizes(&ctx, &sizes);
        assert_eq!(capture_modal_sizes(&ctx), sizes);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let settings = AppSettings {
            modal_sizes: sizes,
            ..AppSettings::default()
        };
        save_settings_atomic(&path, &settings).unwrap();
        let mut loaded = load_settings(&path);
        assert_eq!(loaded.modal_sizes, sizes);
        let second_ctx = Context::default();
        restore_modal_sizes(&second_ctx, &loaded.modal_sizes);
        assert_eq!(capture_modal_sizes(&second_ctx), sizes);
        loaded.modal_sizes.about = Some([0.0, 261.0]);
        let third_ctx = Context::default();
        restore_modal_sizes(&third_ctx, &loaded.modal_sizes);
        let captured = capture_modal_sizes(&third_ctx);
        assert_eq!(captured.about, None);
        let mut settings2 = AppSettings {
            modal_sizes: SavedModalSizes {
                about: Some([0.0, 261.0]),
                restore: Some([541.0, 361.0]),
                ..SavedModalSizes::default()
            },
            ..AppSettings::default()
        };
        settings2.normalize();
        assert_eq!(settings2.modal_sizes.about, None);
        assert_eq!(settings2.modal_sizes.restore, Some([541.0, 361.0]));
    }

    #[test]
    fn qa_f4_canvas_templates_settings_sync_survive_tabs_undo_and_persist_to_disk() {
        let ctx = Context::default();
        crate::theme::apply(&ctx);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut app = GridMapApp::new_headless_with_demo();
        app.settings_path = Some(path.clone());
        app.recovery = RecoveryManager::new(dir.path().join("recovery"));
        let demo_id = app.tabs.active_id().unwrap();
        app.tabs.get_mut(demo_id).unwrap().tool = Tool::Road;
        let _ = qa_click_app_label(&ctx, &mut app, "Тропа");
        assert_eq!(app.canvas.selected_path_template, 1);
        assert_eq!(app.settings.selected_path_template, 1);
        // Settings are persisted on the next frame (throttled save).
        let _ = qa_app_frame(&ctx, &mut app, qa_screen_input(Vec::new()));
        let saved = load_settings(&path);
        assert_eq!(saved.selected_path_template, 1);
        assert_eq!(saved.path_templates, app.settings.path_templates);

        app.settings.path_templates[1].bidirectional = true;
        app.settings.path_templates[2] = PathTemplate {
            kind: PathKind::Trail,
            shape: PathShape::Angular,
            routing: PathRouting::Around,
            bidirectional: true,
        };
        assert!(app.persist_settings_now());
        let saved = load_settings(&path);
        assert!(saved.path_templates[1].bidirectional);
        assert_eq!(saved.path_templates[2], app.settings.path_templates[2]);
        let _ = qa_app_frame(&ctx, &mut app, qa_screen_input(Vec::new()));
        assert!(app.canvas.path_templates[1].bidirectional);
        assert_eq!(app.canvas.path_templates[2], app.settings.path_templates[2]);
        assert_eq!(app.canvas.selected_path_template, 1);

        app.new_tab();
        assert_eq!(app.canvas.selected_path_template, 1);
        assert!(app.canvas.path_templates[1].bidirectional);
        assert_eq!(app.canvas.path_templates[2], app.settings.path_templates[2]);
        let active = app.tabs.active_id().unwrap();
        assert!(set_project_title(
            app.tabs.get_mut(active).unwrap(),
            "Изменено"
        ));
        app.undo_active();
        assert_eq!(app.canvas.selected_path_template, 1);
        assert!(app.canvas.path_templates[1].bidirectional);
        app.redo_active();
        assert_eq!(app.canvas.selected_path_template, 1);
        assert!(app.canvas.path_templates[1].bidirectional);
        app.tabs.get_mut(active).unwrap().mark_saved();
        app.request_close_tab(&ctx, active);
        assert_eq!(app.canvas.selected_path_template, 1);
        assert!(app.canvas.path_templates[1].bidirectional);
        assert_eq!(app.canvas.path_templates[2], app.settings.path_templates[2]);

        let mut restarted = GridMapApp::new_headless_with_demo();
        restarted.settings = load_settings(&path);
        restarted.settings_path = Some(path.clone());
        let _ = qa_app_frame(&ctx, &mut restarted, qa_screen_input(Vec::new()));
        assert_eq!(restarted.settings.selected_path_template, 1);
        assert!(restarted.settings.path_templates[1].bidirectional);
        assert_eq!(
            restarted.settings.path_templates[2],
            app.settings.path_templates[2]
        );
        assert_eq!(restarted.canvas.selected_path_template, 1);
        assert!(restarted.canvas.path_templates[1].bidirectional);
        assert_eq!(
            restarted.canvas.path_templates[2],
            restarted.settings.path_templates[2]
        );
    }

    #[test]
    fn qa_recovery_dialog_wiring_headless_restores_via_button_and_escape_keeps_prompt() {
        let ctx = Context::default();
        crate::theme::apply(&ctx);
        let dir = tempfile::tempdir().unwrap();
        let mut snap_tab = demo_tab(TabId::new(77));
        snap_tab.project.title = "Диалог".to_owned();
        write_recovery_snapshot(dir.path(), TabId::new(77), &snap_tab).unwrap();
        let mut app = GridMapApp::new_headless_with_demo();
        app.recovery = RecoveryManager::new(dir.path().to_path_buf());
        assert_eq!(app.load_recovery_prompt(), 1);
        let tabs_before = app.tabs.len();
        let _ = qa_app_frame(&ctx, &mut app, qa_screen_input(Vec::new()));
        let shapes = qa_app_frame(&ctx, &mut app, qa_screen_input(Vec::new()));
        let texts: Vec<String> = qa_text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        assert!(
            texts
                .iter()
                .any(|t| t == "Восстановить несохранённые атласы?"),
            "recovery dialog heading must be painted: {texts:?}"
        );
        assert!(texts.iter().any(|t| t == "Восстановить все"));
        assert!(texts.iter().any(|t| t == "Удалить снимки"));
        let now = ctx.input(|input| input.time);
        let mut esc = qa_screen_input(vec![
            qa_key_event(Key::Escape, true, Modifiers::NONE),
            qa_key_event(Key::Escape, false, Modifiers::NONE),
        ]);
        esc.time = Some(now + 1.0);
        let _ = qa_app_frame(&ctx, &mut app, esc);
        assert!(app.recovery_prompt.is_some());
        assert_eq!(app.tabs.len(), tabs_before);
        let _ = qa_click_app_label(&ctx, &mut app, "Восстановить все");
        assert!(app.recovery_prompt.is_none());
        assert_eq!(app.tabs.len(), tabs_before + 1);
        let active = app.tabs.active().unwrap();
        assert!(active.dirty());
        assert_eq!(active.project, snap_tab.project);
        assert!(list_recovery_entries(dir.path()).is_empty());
    }

    #[test]
    fn qa_chrome_actions_open_search_export_settings_and_export_dialog_escape() {
        let ctx = Context::default();
        crate::theme::apply(&ctx);
        let mut app = GridMapApp::new_headless_with_demo();
        app.apply_chrome_action(&ctx, ChromeAction::OpenSearch);
        assert!(app.ui.search_open);
        assert!(!app.ui.export_open && !app.ui.settings_open);
        app.ui.search_open = false;
        app.apply_chrome_action(&ctx, ChromeAction::OpenSettings);
        assert!(app.ui.settings_open);
        assert!(app.any_modal_open());
        let _ = qa_app_frame(&ctx, &mut app, qa_screen_input(Vec::new()));
        let shapes = qa_app_frame(&ctx, &mut app, qa_screen_input(Vec::new()));
        let texts: Vec<String> = qa_text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        assert!(texts.iter().any(|t| t == "Настройки"), "got {texts:?}");
        app.ui.settings_open = false;
        app.apply_chrome_action(&ctx, ChromeAction::ExportPng);
        assert!(app.ui.export_open);
        let _ = qa_app_frame(&ctx, &mut app, qa_screen_input(Vec::new()));
        let shapes = qa_app_frame(&ctx, &mut app, qa_screen_input(Vec::new()));
        let texts: Vec<String> = qa_text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        assert!(texts.iter().any(|t| t == "Экспорт PNG"), "got {texts:?}");
        let now = ctx.input(|input| input.time);
        let mut esc = qa_screen_input(vec![qa_key_event(Key::Escape, true, Modifiers::NONE)]);
        esc.time = Some(now + 1.0);
        let _ = qa_app_frame(&ctx, &mut app, esc);
        assert!(!app.ui.export_open);
        assert!(app.error.is_none());
    }

    #[test]
    fn qa_toggle_show_hidden_chrome_action_syncs_flags_and_drops_hidden_selection() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let tab_id = app.tabs.active_id().unwrap();
        let note = note_id(DEMO_RUMOR_NOTE_ID);
        let way = path_id(DEMO_SALT_ROAD_ID);
        assert!(!app.ui.show_hidden && !app.canvas.show_hidden);
        app.apply_chrome_action(&ctx, ChromeAction::ToggleShowHidden);
        assert!(app.ui.show_hidden && app.canvas.show_hidden);
        {
            let tab = app.tabs.get_mut(tab_id).unwrap();
            assert!(set_note_hidden(tab, &note, true));
            assert!(set_path_hidden(tab, &way, true));
            tab.selection = Selection::Note(note.clone());
            tab.set_route_highlight([way.clone()]);
        }
        app.apply_chrome_action(&ctx, ChromeAction::ToggleShowHidden);
        assert!(!app.ui.show_hidden && !app.canvas.show_hidden);
        let tab = app.tabs.get(tab_id).unwrap();
        assert_eq!(tab.selection, Selection::None);
        assert_eq!(tab.route_highlight, None);
    }

    #[test]
    fn qa_search_integration_jump_selects_centers_reveals_hidden_and_opens_inspector() {
        let ctx = Context::default();
        crate::theme::apply(&ctx);
        let mut app = GridMapApp::new_headless_with_demo();
        let _ = qa_app_frame(&ctx, &mut app, qa_screen_input(Vec::new()));
        let harbor_id = LocationId::from(DEMO_HARBOR_ID);
        let results = search_project(&app.tabs.active().unwrap().project, "гавань");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].target, SearchTarget::Location(harbor_id.clone()));
        assert!(!results[0].hidden && !results[0].locked);
        assert!(set_location_hidden(
            app.tabs.active_mut().unwrap(),
            &harbor_id,
            true
        ));
        let results = search_project(&app.tabs.active().unwrap().project, "гавань");
        assert_eq!(results.len(), 1);
        assert!(results[0].hidden);
        let focus =
            target_focus(&app.tabs.active().unwrap().project, &results[0].target).expect("focus");
        app.ui.inspector_open = false;
        app.ui.show_hidden = false;
        app.canvas.show_hidden = false;
        app.jump_to_search_target(&ctx, results[0].target.clone());
        assert!(app.ui.show_hidden);
        assert!(app.canvas.show_hidden);
        assert!(app.ui.inspector_open);
        let _ = qa_app_frame(&ctx, &mut app, qa_screen_input(Vec::new()));
        let viewport = app.last_viewport;
        let screen_center = [viewport.width() * 0.5, viewport.height() * 0.5];
        let tab = app.tabs.active().unwrap();
        assert_eq!(tab.selection, Selection::Location(harbor_id));
        let center = tab.camera.screen_to_world(screen_center);
        assert_close(center[0], focus[0]);
        assert_close(center[1], focus[1]);

        let note_target = SearchTarget::Note(NoteId::from(DEMO_RUMOR_NOTE_ID));
        let note_focus = target_focus(&app.tabs.active().unwrap().project, &note_target).unwrap();
        app.jump_to_search_target(&ctx, note_target);
        assert_eq!(
            app.tabs.active().unwrap().selection,
            Selection::Note(NoteId::from(DEMO_RUMOR_NOTE_ID))
        );
        let _ = qa_app_frame(&ctx, &mut app, qa_screen_input(Vec::new()));
        let viewport = app.last_viewport;
        let note_center = app
            .tabs
            .active()
            .unwrap()
            .camera
            .screen_to_world([viewport.width() * 0.5, viewport.height() * 0.5]);
        assert_close(note_center[0], note_focus[0]);
        assert_close(note_center[1], note_focus[1]);
        let path_target = SearchTarget::Path(PathId::from(DEMO_SALT_ROAD_ID));
        app.jump_to_search_target(&ctx, path_target);
        assert_eq!(
            app.tabs.active().unwrap().selection,
            Selection::Path(PathId::from(DEMO_SALT_ROAD_ID))
        );
        let group_target = SearchTarget::Group(GroupId::from(DEMO_GROUP_ID));
        assert!(target_focus(&app.tabs.active().unwrap().project, &group_target).is_some());
        app.jump_to_search_target(&ctx, group_target);
        assert_eq!(
            app.tabs.active().unwrap().selection,
            Selection::Group(GroupId::from(DEMO_GROUP_ID))
        );
        let camera_before = app.tabs.active().unwrap().camera;
        app.jump_to_search_target(
            &ctx,
            SearchTarget::Location(LocationId::from("loc-missing")),
        );
        assert_eq!(app.tabs.active().unwrap().camera, camera_before);
    }

    #[test]
    fn qa_take_global_shortcuts_leaves_clipboard_and_search_keys_unconsumed() {
        let ctx = Context::default();
        let events = vec![
            qa_key_event(Key::C, true, Modifiers::CTRL),
            qa_key_event(Key::V, true, Modifiers::CTRL),
            qa_key_event(Key::D, true, Modifiers::CTRL),
            qa_key_event(Key::F, true, Modifiers::CTRL),
            qa_key_event(Key::S, true, Modifiers::CTRL),
        ];
        let (shortcuts, remaining) = qa_run_in_ui(&ctx, qa_screen_input(events), |ui| {
            let shortcuts = take_global_shortcuts(ui.ctx());
            let remaining = ui.ctx().input(|input| input.events.clone());
            (shortcuts, remaining)
        });
        assert_eq!(
            shortcuts,
            GlobalShortcuts {
                save: true,
                open: false,
                new_tab: false,
            }
        );
        assert_eq!(remaining.len(), 4, "C/V/D/F must remain for canvas input");
        for event in remaining {
            let Event::Key { key, .. } = event else {
                panic!("expected key event");
            };
            assert!(matches!(key, Key::C | Key::V | Key::D | Key::F));
        }
    }

    #[test]
    fn qa_input_outcome_merge_preserves_clipboard_and_search_flags() {
        let toast = Toast::success("ok");
        let mut outcome = InputOutcome {
            copy_requested: true,
            ..InputOutcome::default()
        };
        outcome.merge(InputOutcome {
            paste_requested: true,
            duplicate_requested: true,
            search_requested: true,
            reveal_inspector: true,
            toast: Some(toast.clone()),
            ..InputOutcome::default()
        });
        assert!(outcome.copy_requested);
        assert!(outcome.paste_requested);
        assert!(outcome.duplicate_requested);
        assert!(outcome.search_requested);
        assert!(outcome.reveal_inspector);
        assert_eq!(outcome.toast, Some(toast));
    }

    fn qa_noise_png(width: u32, height: u32) -> (Vec<u8>, Vec<u8>) {
        let mut state: u64 = 0x1234_5678_9ABC_DEF0;
        let mut image = RgbaImage::new(width, height);
        for pixel in image.pixels_mut() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let bytes = state.to_le_bytes();
            *pixel = Rgba([bytes[0], bytes[1], bytes[2], 255]);
        }
        let rgba = image.as_raw().clone();
        let mut cursor = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut cursor, ImageFormat::Png)
            .expect("PNG must encode");
        (cursor.into_inner(), rgba)
    }

    #[test]
    fn qa_avif_quality_setting_applies_to_new_imports_and_skips_encoded_assets() {
        let ctx = Context::default();
        let (png_bytes, rgba) = qa_noise_png(24, 24);
        let mut app = GridMapApp::new_headless_with_demo();
        app.settings.avif_quality = 40;
        let location_id = app
            .import_image_bytes(&png_bytes, "Качество 40")
            .expect("import");
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        let tab_id = app.tabs.active_id().unwrap();
        let image_id = find_location(app.tabs.get(tab_id).unwrap(), location_id.as_str())
            .image
            .clone();
        let asset = app
            .tabs
            .get(tab_id)
            .unwrap()
            .assets
            .get(&image_id)
            .expect("asset")
            .clone();
        assert_eq!(asset.status, AssetStatus::Ready);
        let expected_40 = encode_data_url(
            "image/avif",
            &encode_avif_rgba(&rgba, 24, 24, 40.0).expect("q40 AVIF"),
        );
        let expected_75 = encode_data_url(
            "image/avif",
            &encode_avif_rgba(&rgba, 24, 24, AVIF_QUALITY).expect("q75 AVIF"),
        );
        assert_eq!(asset.avif_data_url.as_deref(), Some(expected_40.as_str()));
        assert_ne!(expected_40, expected_75);
        app.settings.avif_quality = 95;
        {
            let tab = app.tabs.get_mut(tab_id).unwrap();
            assert!(
                app.worker_pool
                    .enqueue_encode_asset(tab_id, &image_id, &mut tab.assets, 95.0)
                    .is_none(),
                "already encoded asset must not be re-encoded with the new quality"
            );
        }
        app.poll_worker_events(&ctx);
        let unchanged = app.tabs.get(tab_id).unwrap().assets.get(&image_id).unwrap();
        assert_eq!(
            unchanged.avif_data_url.as_deref(),
            Some(expected_40.as_str())
        );
        assert_eq!(unchanged.status, AssetStatus::Ready);

        let (png2, rgba2) = qa_noise_png(20, 20);
        let mut async_app = GridMapApp::new_headless_with_demo();
        async_app.settings.avif_quality = 30;
        let async_tab = async_app.tabs.active_id().unwrap();
        let token = async_app
            .import_image_bytes_async(&png2, "Асинхронно")
            .expect("async import");
        assert_eq!(token.tab_id, async_tab);
        let expected_30 = encode_data_url(
            "image/avif",
            &encode_avif_rgba(&rgba2, 20, 20, 30.0).expect("q30 AVIF"),
        );
        let mut ready_url = None;
        for _ in 0..100 {
            async_app.poll_worker_events(&ctx);
            let tab = async_app.tabs.get(async_tab).unwrap();
            if let Some(location) = tab
                .project
                .locations
                .iter()
                .find(|l| l.title == "Асинхронно")
                && let Some(asset) = tab.assets.get(&location.image)
                && asset.status == AssetStatus::Ready
            {
                ready_url = asset.avif_data_url.clone();
                break;
            }
            let _ = async_app.worker_pool.wait_idle(Duration::from_secs(5));
        }
        assert_eq!(ready_url.as_deref(), Some(expected_30.as_str()));
    }

    #[cfg(windows)]
    #[test]
    fn qa_f4_recovery_manifest_write_error_preserves_previous_snapshot() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let mut tab = demo_tab(TabId::new(5));
        tab.project.title = "Первый".to_owned();
        let first =
            write_recovery_snapshot(dir.path(), TabId::new(5), &tab).expect("first snapshot");
        tab.project.title = "Второй".to_owned();
        let manifest = dir.path().join(format!("{}.recovery.json", first.id));
        let locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&manifest)
            .expect("lock manifest");
        let result = write_recovery_snapshot(dir.path(), TabId::new(5), &tab);
        assert!(result.is_err());
        drop(locked);
        assert!(
            first.recovery_file.is_file(),
            "failed manifest write must not delete the previous snapshot"
        );
        let preserved = crate::persistence::read_project_file(&first.recovery_file)
            .expect("snapshot file must remain a valid .gridmap");
        assert_eq!(preserved.project.title, "Второй");
        let listed = list_recovery_entries(dir.path());
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, first.id);
        assert_eq!(
            listed[0].title, "Первый",
            "old manifest must remain untouched"
        );
        let restored =
            restore_tab_from_entry(&listed[0]).expect("the preserved snapshot must still restore");
        assert!(restored.dirty());
        assert_eq!(restored.project.title, "Второй");
    }

    #[cfg(windows)]
    #[test]
    fn qa_f4_recovery_transient_io_error_does_not_delete_snapshot() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let tab = demo_tab(TabId::new(6));
        let entry = write_recovery_snapshot(dir.path(), TabId::new(6), &tab).expect("snapshot");
        let manifest = dir.path().join(format!("{}.recovery.json", entry.id));
        let locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&manifest)
            .expect("lock manifest");
        let listed = list_recovery_entries(dir.path());
        assert!(listed.is_empty());
        assert!(
            entry.recovery_file.is_file(),
            "transient read error must not delete the snapshot"
        );
        assert!(manifest.is_file());
        drop(locked);
        let listed = list_recovery_entries(dir.path());
        assert_eq!(listed, vec![entry]);
    }
}

mod qa_fix_round_regressions_tests {
    use super::*;

    use std::time::Duration;

    use egui::Context;

    use crate::assets::{AVIF_QUALITY, encode_avif_rgba};
    use crate::demo::{DEMO_HARBOR_ID, demo_tab};

    fn qa_group(id: &str, name: &str, color: GroupColor, parent: Option<GroupId>) -> Group {
        Group {
            id: GroupId::from(id),
            name: name.to_owned(),
            color,
            parent_id: parent,
            hidden: false,
            locked: false,
        }
    }

    fn qa_attached_tab() -> AtlasTab {
        let mut tab = self::tab();
        assert!(attach_note(&mut tab, &note_id("note-2"), &loc_id("loc-a")));
        tab.history.clear();
        tab
    }

    #[test]
    fn qa_locked_attached_note_blocks_location_moves_resizes_and_drags() {
        let mut tab = qa_attached_tab();
        let location = loc_id("loc-a");
        let note = note_id("note-2");
        assert!(set_note_locked(&mut tab, &note, true));
        let locked_project = tab.project.clone();
        tab.selection = Selection::Location(location.clone());
        let undo_before = tab.history.undo_len();

        assert!(!move_location(&mut tab, &location, 10.0, 10.0));
        assert!(!set_location_position(&mut tab, &location, 50.0, 60.0));
        assert!(!resize_location(&mut tab, &location, 400.0));
        assert!(!move_selection(&mut tab, 10.0, 10.0));
        assert!(!begin_drag(&mut tab, DragKind::Move));
        assert!(!begin_drag(&mut tab, DragKind::Resize(location.clone())));
        assert!(!begin_drag(&mut tab, DragKind::ResizeNote(note.clone())));
        assert_eq!(tab.project, locked_project);
        assert_eq!(tab.history.undo_len(), undo_before);
        assert!(tab.drag.is_none());
        assert!(!tab.history.in_transaction());

        // Group move and drag of a group containing the location are refused too.
        let group = group_blocks(
            &mut tab,
            &[
                BlockRef::Location(location.clone()),
                BlockRef::Note(note_id("note-1")),
            ],
        )
        .expect("group with unlocked members");
        let before_group_move = tab.project.clone();
        assert!(!move_group(&mut tab, &group, 10.0, 10.0));
        tab.selection = Selection::Group(group.clone());
        assert!(!begin_drag(&mut tab, DragKind::Move));
        tab.selection = Selection::Multi(HashSet::from([
            BlockRef::Location(location.clone()),
            BlockRef::Note(note_id("note-1")),
        ]));
        // The note-2 is attached to loc-a and locked; any block selection with loc-a is refused.
        assert!(!move_selection(&mut tab, 10.0, 10.0));
        assert_eq!(tab.project, before_group_move);
        assert!(tab.drag.is_none());

        // Unlocking the note allows the same operations and it follows its location again.
        assert!(set_note_locked(&mut tab, &note, false));
        assert!(move_location(&mut tab, &location, 10.0, 10.0));
        let moved = find_location(&tab, "loc-a");
        assert_close(moved.x, 10.0);
        assert_close(moved.y, 10.0);
        assert_close(find_note(&tab, "note-2").x, 410.0);
        assert_close(find_note(&tab, "note-2").y, 310.0);
        assert!(set_location_position(&mut tab, &location, 0.0, 0.0));
        assert!(resize_location(&mut tab, &location, 360.0));
        let note_after = find_note(&tab, "note-2");
        assert!(note_after.attachment.is_some());
    }

    #[test]
    fn qa_inherited_group_lock_on_attached_note_blocks_location_operations() {
        let mut tab = qa_attached_tab();
        let note = note_id("note-2");
        let location = loc_id("loc-a");
        let group = group_blocks(
            &mut tab,
            &[
                BlockRef::Note(note.clone()),
                BlockRef::Note(note_id("note-1")),
            ],
        )
        .expect("notes group");
        assert!(set_group_locked(&mut tab, &group, true));
        assert!(effective_note_locked(
            &tab.project,
            find_note(&tab, "note-2")
        ));
        let before = tab.project.clone();
        tab.selection = Selection::Location(location.clone());
        assert!(!move_location(&mut tab, &location, 5.0, 5.0));
        assert!(!set_location_position(&mut tab, &location, 1.0, 2.0));
        assert!(!resize_location(&mut tab, &location, 320.0));
        assert!(!move_selection(&mut tab, 5.0, 5.0));
        assert!(!begin_drag(&mut tab, DragKind::Move));
        assert!(!begin_drag(&mut tab, DragKind::Resize(location.clone())));
        assert_eq!(tab.project, before);
        assert!(tab.drag.is_none());
        assert!(set_group_locked(&mut tab, &group, false));
        assert!(move_location(&mut tab, &location, 5.0, 5.0));
        assert_close(find_location(&tab, "loc-a").x, 5.0);
        assert_close(find_note(&tab, "note-2").x, 405.0);
    }

    #[test]
    fn qa_undo_redo_after_placing_path_in_road_tool_keeps_road_tool() {
        let mut tab = self::tab();
        tab.tool = Tool::Road;
        let path_id = add_path(&mut tab, &pin("pin-b"), &pin("pin-c")).expect("path");
        assert_eq!(tab.tool, Tool::Road);
        assert!(tab.inline_edit.is_none());
        assert!(tab.undo());
        assert!(path_opt(&tab, path_id.as_str()).is_none());
        assert_eq!(
            tab.tool,
            Tool::Road,
            "undo after R placement must keep the Road tool active"
        );
        assert!(tab.redo());
        assert!(path_opt(&tab, path_id.as_str()).is_some());
        assert_eq!(
            tab.tool,
            Tool::Road,
            "redo after R placement must keep the Road tool active"
        );
        assert!(tab.inline_edit.is_none());
    }

    #[test]
    fn qa_set_group_parent_removes_emptied_old_parent_and_undo_restores_it() {
        let mut tab = self::tab();
        let old_parent = group_id("grp-old");
        let older = group_id("grp-older");
        let child = group_id("grp-child");
        tab.project
            .groups
            .push(qa_group("grp-older", "Старший", GroupColor::Gold, None));
        tab.project.groups.push(qa_group(
            "grp-old",
            "Старый",
            GroupColor::Mint,
            Some(older.clone()),
        ));
        tab.project.groups.push(qa_group(
            "grp-child",
            "Ребёнок",
            GroupColor::Rose,
            Some(old_parent.clone()),
        ));
        tab.project
            .locations
            .iter_mut()
            .find(|l| l.id == loc_id("loc-b"))
            .unwrap()
            .group_id = Some(child.clone());
        tab.history.clear();
        let before = tab.project.clone();
        assert!(set_group_parent(&mut tab, &child, None));
        assert!(group_opt(&tab, child.as_str()).is_some());
        assert_eq!(find_group(&tab, child.as_str()).parent_id, None);
        assert!(
            group_opt(&tab, old_parent.as_str()).is_none(),
            "emptied old parent must be removed"
        );
        assert!(
            group_opt(&tab, older.as_str()).is_none(),
            "empty ancestors must be removed up the chain"
        );
        assert_eq!(find_location(&tab, "loc-b").group_id, Some(child.clone()));
        assert_eq!(tab.history.undo_len(), 1);
        assert!(tab.undo());
        assert_eq!(
            tab.project, before,
            "undo restores groups in one history step"
        );
        assert_eq!(
            find_group(&tab, child.as_str()).parent_id,
            Some(old_parent.clone())
        );
        assert_eq!(find_group(&tab, old_parent.as_str()).parent_id, Some(older));
        assert!(tab.redo());
        assert!(group_opt(&tab, old_parent.as_str()).is_none());
    }

    #[test]
    fn qa_clipboard_paste_resets_encoding_asset_to_pending() {
        let mut source = demo_tab(TabId::new(1));
        let harbor_id = LocationId::from(DEMO_HARBOR_ID);
        let harbor = source
            .project
            .locations
            .iter()
            .find(|l| l.id == harbor_id)
            .unwrap()
            .clone();
        {
            let asset = source.assets.get_mut(&harbor.image).unwrap();
            asset.status = AssetStatus::Encoding;
            asset.avif_data_url = None;
        }
        let clipboard = copy_selection(
            &source.project,
            &source.assets,
            &Selection::Location(harbor_id.clone()),
        )
        .expect("clipboard");
        let mut target = AtlasTab::with_project(
            TabId::new(2),
            Project {
                title: "Цель".to_owned(),
                locations: Vec::new(),
                paths: Vec::new(),
                notes: Vec::new(),
                groups: Vec::new(),
            },
        );
        let selection = paste_clipboard(&mut target, &clipboard, (0.0, 0.0)).expect("paste");
        let Selection::Location(new_id) = selection else {
            panic!("expected location");
        };
        let pasted = target
            .project
            .locations
            .iter()
            .find(|l| l.id == new_id)
            .unwrap();
        let pasted_asset = target.assets.get(&pasted.image).expect("pasted asset");
        assert_eq!(pasted_asset.status, AssetStatus::Pending);
        assert_eq!(pasted_asset.avif_data_url, None);
        assert!(!pasted_asset.original_data_url.is_empty());
        // A Ready asset with a stored AVIF URL stays Ready and keeps it.

        {
            let asset = source.assets.get_mut(&harbor.image).unwrap();
            asset.status = AssetStatus::Ready;
            asset.avif_data_url = Some("data:image/avif;base64,AAAA".to_owned());
        }
        let clipboard_ready = copy_selection(
            &source.project,
            &source.assets,
            &Selection::Location(harbor_id),
        )
        .unwrap();
        let mut target_ready = AtlasTab::with_project(
            TabId::new(3),
            Project {
                title: "Цель 2".to_owned(),
                locations: Vec::new(),
                paths: Vec::new(),
                notes: Vec::new(),
                groups: Vec::new(),
            },
        );
        let selection =
            paste_clipboard(&mut target_ready, &clipboard_ready, (0.0, 0.0)).expect("paste ready");
        let Selection::Location(ready_id) = selection else {
            panic!("expected ready location");
        };
        let ready_loc = target_ready
            .project
            .locations
            .iter()
            .find(|l| l.id == ready_id)
            .unwrap();
        let pasted_ready = target_ready.assets.get(&ready_loc.image).unwrap();
        assert_eq!(pasted_ready.status, AssetStatus::Ready);
        assert_eq!(
            pasted_ready.avif_data_url.as_deref(),
            Some("data:image/avif;base64,AAAA")
        );
    }

    #[test]
    fn qa_app_paste_into_other_tab_schedules_background_encoding_for_pasted_asset() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        let demo_id = app.tabs.active_id().unwrap();
        let harbor_id = LocationId::from(DEMO_HARBOR_ID);
        {
            let tab = app.tabs.get_mut(demo_id).unwrap();
            let harbor = tab
                .project
                .locations
                .iter()
                .find(|l| l.id == harbor_id)
                .unwrap()
                .clone();
            let asset = tab.assets.get_mut(&harbor.image).unwrap();
            asset.status = AssetStatus::Encoding;
            asset.avif_data_url = None;
        }
        app.tabs.get_mut(demo_id).unwrap().selection = Selection::Location(harbor_id);
        assert!(app.copy_selection_to_clipboard());
        app.new_tab();
        let target_id = app.tabs.active_id().unwrap();
        assert_ne!(target_id, demo_id);
        assert!(app.paste_from_clipboard());
        let pasted_image = {
            let tab = app.tabs.get(target_id).unwrap();
            assert_eq!(tab.project.locations.len(), 1);
            let loc = &tab.project.locations[0];
            let asset = tab.assets.get(&loc.image).expect("pasted asset");
            assert!(
                matches!(asset.status, AssetStatus::Pending | AssetStatus::Encoding),
                "pasted asset must be re-queued, got {:?}",
                asset.status
            );
            assert_eq!(asset.avif_data_url, None);
            loc.image.clone()
        };
        let mut became_ready = false;
        for _ in 0..200 {
            app.poll_worker_events(&ctx);
            let status = app
                .tabs
                .get(target_id)
                .unwrap()
                .assets
                .get(&pasted_image)
                .map(|asset| asset.status);
            if status == Some(AssetStatus::Ready) {
                became_ready = true;
                break;
            }
            let _ = app.worker_pool.wait_idle(Duration::from_millis(500));
        }
        assert!(
            became_ready,
            "pasted Pending asset must be picked up by background AVIF encoding"
        );
        let asset = app
            .tabs
            .get(target_id)
            .unwrap()
            .assets
            .get(&pasted_image)
            .unwrap()
            .clone();
        assert!(
            asset
                .avif_data_url
                .as_deref()
                .is_some_and(|url| url.starts_with("data:image/avif;base64,"))
        );
        assert_eq!(app.active_encoding(), None);
    }

    #[test]
    fn qa_demo_asset_encoding_quality_sanity() {
        // Guard that AVIF quality constants used by the app stay in sync.
        assert_eq!(DEFAULT_AVIF_QUALITY, AVIF_QUALITY as u8);
        let rgba = [128_u8; 4 * 4 * 4];
        let q = encode_avif_rgba(&rgba, 4, 4, AVIF_QUALITY).expect("AVIF");
        assert!(!q.is_empty());
    }
}

mod qa2_startup_and_anchor_tests {
    use super::*;

    use std::time::Instant;

    use egui::{Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};

    use crate::canvas::InputOutcome;
    use crate::demo::{DEMO_TITLE, demo_tab};
    use crate::theme::ANCHOR_RADIUS;
    use crate::ui::ChromeAction;

    fn qa2_screen_input(events: Vec<Event>) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
            events,
            ..RawInput::default()
        }
    }

    fn qa2_frame(
        ctx: &Context,
        app: &mut GridMapApp,
        input: RawInput,
    ) -> Vec<egui::epaint::ClippedShape> {
        let mut output = ctx.run_ui(input, |ui| {
            let mut frame = eframe::Frame::_new_kittest();
            eframe::App::ui(app, ui, &mut frame);
        });
        let shapes = std::mem::take(&mut output.shapes);
        output.textures_delta.clear();
        shapes
    }

    fn qa2_run_in_ui<R>(
        ctx: &Context,
        input: RawInput,
        mut run: impl FnMut(&mut egui::Ui) -> R,
    ) -> R {
        let mut result = None;
        let mut output = ctx.run_ui(input, |ui| {
            result = Some(run(ui));
        });
        output.textures_delta.clear();
        result.expect("run_ui must invoke the closure exactly once")
    }

    fn qa2_visit_shape(shape: &egui::Shape, visit: &mut impl FnMut(&egui::Shape)) {
        visit(shape);
        if let egui::Shape::Vec(children) = shape {
            for child in children {
                qa2_visit_shape(child, visit);
            }
        }
    }

    fn qa2_text_positions(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Pos2, Vec2)> {
        let mut out = Vec::new();
        for clipped in shapes {
            qa2_visit_shape(&clipped.shape, &mut |shape| {
                if let egui::Shape::Text(text) = shape {
                    out.push((text.galley.text().to_owned(), text.pos, text.galley.size()));
                }
            });
        }
        out
    }

    fn qa2_pointer_button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn qa2_key_event(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers,
        }
    }

    fn qa2_click_label(
        ctx: &Context,
        app: &mut GridMapApp,
        label: &str,
    ) -> Vec<egui::epaint::ClippedShape> {
        let _ = qa2_frame(ctx, app, qa2_screen_input(Vec::new()));
        let shapes = qa2_frame(ctx, app, qa2_screen_input(Vec::new()));
        let target = qa2_text_positions(&shapes)
            .into_iter()
            .find(|(text, _, _)| text == label)
            .map(|(_, pos, size)| pos + size * 0.5)
            .unwrap_or_else(|| panic!("App frame must paint «{label}»"));
        let now = ctx.input(|input| input.time);
        let mut press = qa2_screen_input(vec![
            Event::PointerMoved(target),
            qa2_pointer_button(target, true),
        ]);
        press.time = Some(now + 1.0);
        let _ = qa2_frame(ctx, app, press);
        let mut release = qa2_screen_input(vec![qa2_pointer_button(target, false)]);
        release.time = Some(now + 1.05);
        qa2_frame(ctx, app, release)
    }

    fn qa2_png_bytes() -> Vec<u8> {
        let image = RgbaImage::from_pixel(4, 4, Rgba([40, 120, 200, 255]));
        let mut cursor = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut cursor, ImageFormat::Png)
            .expect("PNG must encode");
        cursor.into_inner()
    }

    fn qa2_anchor<'a>(tab: &'a AtlasTab, id: &str) -> &'a Anchor {
        for location in &tab.project.locations {
            if let Some(anchor) = location.anchors.iter().find(|anchor| anchor.id == pin(id)) {
                return anchor;
            }
        }
        panic!("anchor {id} must exist");
    }

    #[test]
    fn qa2_empty_start_new_headless_and_default_are_safe_without_active_tab() {
        let ctx = Context::default();
        crate::theme::apply(&ctx);
        let test_dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        app.recovery = RecoveryManager::new(test_dir.path().join("recovery-app"));
        assert!(app.tabs.is_empty());
        assert_eq!(app.tabs.active_id(), None);
        assert!(app.app_icon.is_none());
        assert_eq!(window_title(&app.tabs), "GridMapHelper");
        assert!(app.ui.show_anchor_names);
        assert!(!app.any_modal_open());
        assert!(app.route_dialog.is_none());
        assert!(!app.save_dialog.open);
        assert_eq!(app.load_recovery_prompt(), 0);
        assert!(app.recovery_prompt.is_none());

        app.apply_chrome_action(&ctx, ChromeAction::Save);
        assert!(!app.save_dialog.open);
        assert!(app.error.is_none());
        app.undo_active();
        app.redo_active();
        for action in [
            ChromeAction::Undo,
            ChromeAction::Redo,
            ChromeAction::ZoomIn,
            ChromeAction::ZoomOut,
            ChromeAction::Fit,
        ] {
            app.apply_chrome_action(&ctx, action);
        }
        assert!(app.tabs.is_empty());
        assert!(app.error.is_none());
        app.apply_chrome_action(&ctx, ChromeAction::ToggleInspector);
        assert!(!app.ui.inspector_open);
        app.apply_chrome_action(&ctx, ChromeAction::ToggleInspector);
        assert!(app.ui.inspector_open);
        app.apply_chrome_action(&ctx, ChromeAction::ToggleShowHidden);
        assert!(app.ui.show_hidden && app.canvas.show_hidden);
        app.apply_chrome_action(&ctx, ChromeAction::ToggleShowHidden);
        assert!(!app.ui.show_hidden && !app.canvas.show_hidden);

        app.open_search();
        assert!(!app.ui.search_open);
        app.apply_chrome_action(&ctx, ChromeAction::OpenSearch);
        assert!(!app.ui.search_open);
        app.open_export_dialog();
        assert!(!app.ui.export_open);
        app.apply_chrome_action(&ctx, ChromeAction::ExportPng);
        assert!(!app.ui.export_open);
        app.export_active_png(&ctx);
        assert!(app.error.is_none());
        assert!(app.toasts.iter().any(|toast| {
            toast.kind == ToastKind::Alert
                && toast.message.contains("Нет открытой вкладки для экспорта")
        }));
        app.toggle_route_calculator();
        assert!(!app.ui.route_calculator_open && app.route_dialog.is_none());
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        assert!(!app.ui.route_calculator_open && app.route_dialog.is_none());
        app.handle_input_outcome(
            &ctx,
            InputOutcome {
                copy_requested: true,
                paste_requested: true,
                duplicate_requested: true,
                search_requested: true,
                ..InputOutcome::default()
            },
        );
        assert!(app.tabs.is_empty());
        assert!(!app.ui.search_open);
        assert!(!app.copy_selection_to_clipboard());
        assert!(!app.paste_from_clipboard());
        assert!(!app.duplicate_selection_in_tab());
        assert_eq!(app.tick_recovery_at(Instant::now()), 0);
        // Image import on empty start creates a tab and queues decoding.
        let png = qa2_png_bytes();
        let token = app
            .import_image_bytes_async(&png, "Без вкладки")
            .expect("import must create a tab on empty start");
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs.active().unwrap().project.title, "Новый атлас");
        assert_eq!(token.tab_id, app.tabs.active_id().unwrap());
        assert_eq!(app.pending_imports.len(), 1);

        let mut default_app = GridMapApp {
            recovery: RecoveryManager::new(test_dir.path().join("recovery-default")),
            ..Default::default()
        };
        assert!(default_app.tabs.is_empty());
        assert_eq!(default_app.tabs.active_id(), None);
        assert_eq!(window_title(&default_app.tabs), "GridMapHelper");
        assert!(default_app.ui.show_anchor_names);
        default_app.apply_chrome_action(&ctx, ChromeAction::NewProject);
        assert_eq!(default_app.tabs.len(), 1);
        assert_eq!(
            default_app.tabs.active().unwrap().project.title,
            "Новый атлас"
        );

        // Opening a corrupt project without an active tab reports an error and keeps empty start.
        let bad_path = test_dir.path().join("bad.gridmap");
        std::fs::write(&bad_path, "{not a project").unwrap();
        let mut open_app = GridMapApp::new_headless();
        open_app.recovery = RecoveryManager::new(test_dir.path().join("recovery-open"));
        assert!(open_app.open_project_from_path(&ctx, bad_path).is_err());
        assert!(open_app.tabs.is_empty());
        assert!(open_app.error.is_some());

        // Ctrl+S on empty start is consumed without opening the save dialog or error.
        let mut shortcut_app = GridMapApp::new_headless();
        shortcut_app.recovery = RecoveryManager::new(test_dir.path().join("recovery-shortcuts"));
        let (save, save_opened, shortcut_error, tabs_after_save) = qa2_run_in_ui(
            &ctx,
            qa2_screen_input(vec![qa2_key_event(Key::S, true, Modifiers::CTRL)]),
            |ui| {
                let shortcuts = shortcut_app.handle_global_shortcuts(ui.ctx());
                (
                    shortcuts,
                    shortcut_app.save_dialog.open,
                    shortcut_app.error.is_some(),
                    shortcut_app.tabs.len(),
                )
            },
        );
        assert_eq!(
            save,
            GlobalShortcuts {
                save: true,
                open: false,
                new_tab: false,
            }
        );
        assert!(!save_opened && !shortcut_error);
        assert_eq!(tabs_after_save, 0);
        // Ctrl+N creates an empty tab from the welcome start.
        let (new_tab, tabs_after_new, title_after_new) = qa2_run_in_ui(
            &ctx,
            qa2_screen_input(vec![qa2_key_event(Key::N, true, Modifiers::CTRL)]),
            |ui| {
                let shortcuts = shortcut_app.handle_global_shortcuts(ui.ctx());
                (
                    shortcuts,
                    shortcut_app.tabs.len(),
                    shortcut_app
                        .tabs
                        .active()
                        .map(|tab| tab.project.title.clone())
                        .unwrap_or_default(),
                )
            },
        );
        assert!(new_tab.new_tab);
        assert_eq!(tabs_after_new, 1);
        assert_eq!(title_after_new, "Новый атлас");
    }

    #[test]
    fn qa2_open_demo_tab_and_new_headless_with_demo_create_demo_tab() {
        let mut app = GridMapApp::new_headless();
        assert!(app.tabs.is_empty());
        let first = app.open_demo_tab();
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs.active_id(), Some(first));
        {
            let tab = app.tabs.get(first).expect("demo tab");
            assert_eq!(tab.project.title, DEMO_TITLE);
            assert_eq!(tab.project.locations.len(), 3);
            assert_eq!(tab.project.paths.len(), 3);
            assert_eq!(tab.project.notes.len(), 2);
            assert_eq!(tab.project.groups.len(), 1);
            assert!(!tab.assets.is_empty());
            assert_eq!(tab.history.undo_len(), 0);
            assert!(!tab.dirty());
            let viewport = tab.camera.to_viewport();
            let expected = crate::demo::demo_viewport();
            assert_close(viewport.x, expected.x);
            assert_close(viewport.y, expected.y);
            assert_close(viewport.zoom, expected.zoom);
        }
        let second = app.open_demo_tab();
        assert_ne!(second, first);
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.tabs.active_id(), Some(second));
        assert_eq!(app.tabs.get(second).unwrap().project.title, DEMO_TITLE);
        assert_eq!(app.tabs.get(first).unwrap().project.title, DEMO_TITLE);

        let with_demo = GridMapApp::new_headless_with_demo();
        assert_eq!(with_demo.tabs.len(), 1);
        assert_eq!(with_demo.tabs.active().unwrap().project.title, DEMO_TITLE);
    }

    #[test]
    fn qa2_welcome_screen_buttons_new_atlas_test_and_closing_last_tab() {
        let ctx = Context::default();
        crate::theme::apply(&ctx);
        let mut app = GridMapApp::new_headless();
        let _ = qa2_frame(&ctx, &mut app, qa2_screen_input(Vec::new()));
        let shapes = qa2_frame(&ctx, &mut app, qa2_screen_input(Vec::new()));
        let texts: Vec<String> = qa2_text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        assert!(texts.iter().any(|text| text == "Атлас Мастера"));
        assert!(texts.iter().any(|text| text == "Новый атлас"));
        assert!(texts.iter().any(|text| text == "Тест"));
        assert!(
            texts
                .iter()
                .any(|text| text.contains("Создайте новый атлас"))
        );

        let _ = qa2_click_label(&ctx, &mut app, "Новый атлас");
        assert_eq!(app.tabs.len(), 1);
        let first_id = app.tabs.active_id().expect("new empty tab");
        {
            let tab = app.tabs.get(first_id).expect("new tab");
            assert_eq!(tab.project.title, "Новый атлас");
            assert!(tab.project.locations.is_empty());
            assert!(tab.project.paths.is_empty());
            assert!(tab.project.notes.is_empty());
            assert!(tab.project.groups.is_empty());
            assert_eq!(tab.history.undo_len(), 0);
            assert!(tab.assets.is_empty());
        }
        let shapes = qa2_frame(&ctx, &mut app, qa2_screen_input(Vec::new()));
        let texts: Vec<String> = qa2_text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        assert!(
            !texts
                .iter()
                .any(|text| text.contains("Создайте новый атлас")),
            "welcome hint must not be painted while a tab is open"
        );

        app.request_close_tab(&ctx, first_id);
        assert!(app.tabs.is_empty());
        assert_eq!(app.tabs.active_id(), None);
        assert!(app.confirm.is_none());
        assert_eq!(window_title(&app.tabs), "GridMapHelper");
        let shapes = qa2_frame(&ctx, &mut app, qa2_screen_input(Vec::new()));
        let texts: Vec<String> = qa2_text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        assert!(
            texts
                .iter()
                .any(|text| text.contains("Создайте новый атлас"))
        );

        let _ = qa2_click_label(&ctx, &mut app, "Тест");
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs.active().unwrap().project.title, DEMO_TITLE);
        assert_eq!(app.tabs.active().unwrap().project.locations.len(), 3);
    }

    #[test]
    fn qa2_recovery_prompt_over_empty_start_restore_and_discard() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let source_path = dir.path().join("user-atlas.gridmap");
        let mut snapshot_tab = demo_tab(TabId::new(42));
        snapshot_tab.project.title = "Снимок".to_owned();
        snapshot_tab.current_path = Some(source_path.clone());
        let entry = write_recovery_snapshot(dir.path(), TabId::new(42), &snapshot_tab).unwrap();

        let mut app = GridMapApp::new_headless();
        assert!(app.tabs.is_empty());
        app.recovery = RecoveryManager::new(dir.path().to_path_buf());
        assert_eq!(app.load_recovery_prompt(), 1);
        assert_eq!(app.recovery_prompt.clone(), Some(vec![entry]));
        assert!(app.any_modal_open());
        assert_eq!(app.tick_recovery_at(Instant::now()), 0);
        app.resolve_recovery_choice(&ctx, RecoveryChoice::None);
        assert!(app.recovery_prompt.is_some());
        assert!(app.tabs.is_empty());
        app.resolve_recovery_choice(&ctx, RecoveryChoice::Restore);
        assert!(app.recovery_prompt.is_none());
        assert!(!app.any_modal_open());
        assert_eq!(app.tabs.len(), 1);
        let restored = app.tabs.active().expect("restored tab");
        assert!(restored.dirty());
        assert_eq!(restored.project, snapshot_tab.project);
        assert_eq!(restored.current_path, Some(source_path.clone()));
        assert_eq!(restored.history.undo_len(), 0);
        assert!(!source_path.exists());
        assert!(list_recovery_entries(dir.path()).is_empty());
        assert!(app.toasts.iter().any(|toast| {
            toast.kind == ToastKind::Success && toast.message.contains("Восстановлено вкладок: 1")
        }));

        let discard_dir = tempfile::tempdir().expect("tempdir");
        write_recovery_snapshot(discard_dir.path(), TabId::new(43), &snapshot_tab).unwrap();
        let mut discard_app = GridMapApp::new_headless();
        discard_app.recovery = RecoveryManager::new(discard_dir.path().to_path_buf());
        assert_eq!(discard_app.load_recovery_prompt(), 1);
        discard_app.resolve_recovery_choice(&ctx, RecoveryChoice::Discard);
        assert!(discard_app.recovery_prompt.is_none());
        assert!(discard_app.tabs.is_empty());
        assert_eq!(discard_app.tabs.active_id(), None);
        assert!(list_recovery_entries(discard_dir.path()).is_empty());

        let empty_dir = tempfile::tempdir().expect("tempdir");
        let mut clean_app = GridMapApp::new_headless();
        clean_app.recovery = RecoveryManager::new(empty_dir.path().to_path_buf());
        assert_eq!(clean_app.load_recovery_prompt(), 0);
        assert!(clean_app.recovery_prompt.is_none());
    }

    #[test]
    fn qa2_import_files_on_empty_start_creates_tab_and_queues_image() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("map.png");
        std::fs::write(&path, qa2_png_bytes()).expect("write png");
        let mut app = GridMapApp::new_headless();
        assert!(app.tabs.is_empty());
        let report = app.import_image_files(std::slice::from_ref(&path));
        assert!(report.errors.is_empty(), "errors: {:?}", report.errors);
        assert_eq!(report.queued, 1);
        assert_eq!(app.tabs.len(), 1, "import must create a tab on empty start");
        let tab = app.tabs.active().expect("created tab");
        assert_eq!(tab.project.title, "Новый атлас");
        assert_eq!(app.pending_imports.len(), 1);
    }

    #[test]
    fn qa2_show_anchor_names_default_toggle_and_render_wiring() {
        assert!(AppUiState::default().show_anchor_names);
        let ctx = Context::default();
        crate::theme::apply(&ctx);
        let mut app = GridMapApp::new_headless_with_demo();
        assert!(app.ui.show_anchor_names);
        let _ = qa2_frame(&ctx, &mut app, qa2_screen_input(Vec::new()));
        let shapes = qa2_frame(&ctx, &mut app, qa2_screen_input(Vec::new()));
        let texts: Vec<String> = qa2_text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        let anchor_names: Vec<String> = app
            .tabs
            .active()
            .unwrap()
            .project
            .locations
            .iter()
            .flat_map(|location| location.anchors.iter().map(|anchor| anchor.name.clone()))
            .collect();
        assert!(!anchor_names.is_empty());
        assert!(
            anchor_names
                .iter()
                .any(|name| texts.iter().any(|text| text == name)),
            "at least one anchor name must be painted by default; texts={texts:?}"
        );

        app.apply_chrome_action(&ctx, ChromeAction::ToggleAnchorNames);
        assert!(!app.ui.show_anchor_names);
        let _ = qa2_frame(&ctx, &mut app, qa2_screen_input(Vec::new()));
        let shapes = qa2_frame(&ctx, &mut app, qa2_screen_input(Vec::new()));
        let texts: Vec<String> = qa2_text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        for name in &anchor_names {
            assert!(
                !texts.iter().any(|text| text == name),
                "anchor name «{name}» must not be painted when disabled"
            );
        }
        app.apply_chrome_action(&ctx, ChromeAction::ToggleAnchorNames);
        assert!(app.ui.show_anchor_names);
        // Global UI flag survives tab creation/switching.
        app.new_tab();
        assert!(app.ui.show_anchor_names);
        app.open_demo_tab();
        assert!(app.ui.show_anchor_names);
    }

    #[test]
    fn qa2_set_anchor_size_clamps_none_history_and_guards() {
        let mut tab = self::tab();
        let anchor = pin("pin-a");
        assert_eq!(qa2_anchor(&tab, "pin-a").size, None);
        let undo_before = tab.history.undo_len();
        assert!(set_anchor_size(&mut tab, &anchor, Some(5.0)));
        assert_eq!(qa2_anchor(&tab, "pin-a").size, Some(5.0));
        assert_eq!(tab.history.undo_len(), undo_before + 1);
        assert!(!set_anchor_size(&mut tab, &anchor, Some(5.0)));
        assert_eq!(tab.history.undo_len(), undo_before + 1);
        assert!(set_anchor_size(&mut tab, &anchor, Some(40.0)));
        assert_eq!(qa2_anchor(&tab, "pin-a").size, Some(MAX_ANCHOR_SIZE));
        assert!(set_anchor_size(&mut tab, &anchor, Some(0.1)));
        assert_eq!(qa2_anchor(&tab, "pin-a").size, Some(MIN_ANCHOR_SIZE));
        let before = tab.project.clone();
        let history_before = tab.history.undo_len();
        assert!(!set_anchor_size(&mut tab, &anchor, Some(f32::NAN)));
        assert!(!set_anchor_size(&mut tab, &anchor, Some(f32::INFINITY)));
        assert!(!set_anchor_size(&mut tab, &pin("pin-missing"), Some(8.0)));
        assert_eq!(tab.project, before);
        assert_eq!(tab.history.undo_len(), history_before);
        assert!(set_anchor_size(&mut tab, &anchor, Some(12.0)));
        assert_eq!(qa2_anchor(&tab, "pin-a").size, Some(12.0));
        assert!(set_anchor_size(&mut tab, &anchor, None));
        assert_eq!(qa2_anchor(&tab, "pin-a").size, None);
        assert!(!set_anchor_size(&mut tab, &anchor, None));
        assert!(tab.undo());
        assert_eq!(qa2_anchor(&tab, "pin-a").size, Some(12.0));
        assert!(tab.redo());
        assert_eq!(qa2_anchor(&tab, "pin-a").size, None);

        // Locked/hidden location (own or inherited) guards the anchor size.
        assert!(set_anchor_size(&mut tab, &anchor, Some(5.0)));
        assert!(set_location_locked(&mut tab, &loc_id("loc-a"), true));
        let before = tab.project.clone();
        assert!(!set_anchor_size(&mut tab, &anchor, Some(10.0)));
        assert_eq!(tab.project, before);
        assert!(set_location_locked(&mut tab, &loc_id("loc-a"), false));
        assert!(set_location_hidden(&mut tab, &loc_id("loc-a"), true));
        let before = tab.project.clone();
        assert!(!set_anchor_size(&mut tab, &anchor, None));
        assert_eq!(tab.project, before);
        assert!(set_location_hidden(&mut tab, &loc_id("loc-a"), false));
        let group = group_blocks(
            &mut tab,
            &[
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Location(loc_id("loc-b")),
            ],
        )
        .unwrap();
        assert!(set_group_locked(&mut tab, &group, true));
        let before = tab.project.clone();
        assert!(!set_anchor_size(&mut tab, &anchor, Some(9.0)));
        assert_eq!(tab.project, before);
        assert!(set_group_locked(&mut tab, &group, false));
        assert!(set_group_hidden(&mut tab, &group, true));
        let before = tab.project.clone();
        assert!(!set_anchor_size(&mut tab, &anchor, Some(9.0)));
        assert_eq!(tab.project, before);
        assert!(set_group_hidden(&mut tab, &group, false));
        assert!(set_anchor_size(&mut tab, &anchor, Some(9.0)));
        assert_eq!(qa2_anchor(&tab, "pin-a").size, Some(9.0));
    }

    #[test]
    fn qa2_resize_anchor_drag_radius_clamp_cancel_noop_and_history() {
        let mut tab = self::tab();
        let anchor_id = pin("pin-a");
        let kind = DragKind::ResizeAnchor {
            anchor_id: anchor_id.clone(),
            location_id: loc_id("loc-a"),
        };
        let before = tab.project.clone();
        assert!(begin_drag(&mut tab, kind.clone()));
        assert!(tab.history.in_transaction());
        assert_eq!(
            tab.drag.as_ref().expect("drag session").start_size,
            ANCHOR_RADIUS
        );
        assert!(!update_drag(&mut tab, 0.0, 0.0));
        assert_eq!(qa2_anchor(&tab, "pin-a").size, None);
        assert!(update_drag(&mut tab, 10.0, 0.0));
        let expected =
            (ANCHOR_RADIUS + 10.0 / 2.0_f32.sqrt()).clamp(MIN_ANCHOR_SIZE, MAX_ANCHOR_SIZE);
        assert_close(qa2_anchor(&tab, "pin-a").size.unwrap(), expected);
        // Absolute delta from pointer-down: repeated updates do not drift.
        assert!(update_drag(&mut tab, 2.0, 0.0));
        let expected =
            (ANCHOR_RADIUS + 2.0 / 2.0_f32.sqrt()).clamp(MIN_ANCHOR_SIZE, MAX_ANCHOR_SIZE);
        assert_close(qa2_anchor(&tab, "pin-a").size.unwrap(), expected);
        assert!(update_drag(&mut tab, 1000.0, 1000.0));
        assert_eq!(qa2_anchor(&tab, "pin-a").size, Some(MAX_ANCHOR_SIZE));
        assert!(update_drag(&mut tab, -1000.0, -1000.0));
        assert_eq!(qa2_anchor(&tab, "pin-a").size, Some(MIN_ANCHOR_SIZE));
        let clamped_project = tab.project.clone();
        assert!(!update_drag(&mut tab, f32::NAN, 0.0));
        assert_eq!(tab.project, clamped_project);
        assert_eq!(tab.history.undo_len(), 0);
        assert!(end_drag(&mut tab));
        assert!(tab.drag.is_none());
        assert!(!tab.history.in_transaction());
        assert_eq!(tab.history.undo_len(), 1);
        assert!(tab.undo());
        assert_eq!(tab.project, before);
        assert!(tab.redo());
        assert_eq!(qa2_anchor(&tab, "pin-a").size, Some(MIN_ANCHOR_SIZE));

        // Drag starting from an explicit size uses it as start_size.
        let mut explicit = self::tab();
        assert!(set_anchor_size(&mut explicit, &pin("pin-b"), Some(10.0)));
        explicit.history.clear();
        let kind_b = DragKind::ResizeAnchor {
            anchor_id: pin("pin-b"),
            location_id: loc_id("loc-a"),
        };
        assert!(begin_drag(&mut explicit, kind_b));
        assert_eq!(explicit.drag.as_ref().unwrap().start_size, 10.0);
        assert!(update_drag(&mut explicit, 7.071_068, 0.0));
        assert_close(qa2_anchor(&explicit, "pin-b").size.unwrap(), 15.0);
        assert!(end_drag(&mut explicit));
        assert_eq!(explicit.history.undo_len(), 1);

        // Cancel restores the pre-drag size without a history entry.
        let mut cancelled = self::tab();
        let before = cancelled.project.clone();
        assert!(begin_drag(&mut cancelled, kind.clone()));
        assert!(update_drag(&mut cancelled, 20.0, 20.0));
        let changed_size = qa2_anchor(&cancelled, "pin-a").size;
        assert!(changed_size.is_some());
        assert!(cancel_drag(&mut cancelled));
        assert_eq!(cancelled.project, before);
        assert_eq!(qa2_anchor(&cancelled, "pin-a").size, None);
        assert_eq!(cancelled.history.undo_len(), 0);
        assert!(cancelled.drag.is_none());
        assert!(!cancelled.history.in_transaction());

        // Zero movement ends without a history entry.
        assert!(begin_drag(&mut cancelled, kind));
        assert!(!end_drag(&mut cancelled));
        assert_eq!(cancelled.history.undo_len(), 0);
        assert_eq!(cancelled.project, before);
    }

    #[test]
    fn qa2_resize_anchor_drag_guards_locked_hidden_inline_and_notes() {
        let mut tab = self::tab();
        let kind = DragKind::ResizeAnchor {
            anchor_id: pin("pin-a"),
            location_id: loc_id("loc-a"),
        };
        assert!(set_location_hidden(&mut tab, &loc_id("loc-a"), true));
        assert!(!begin_drag(&mut tab, kind.clone()));
        assert!(set_location_hidden(&mut tab, &loc_id("loc-a"), false));
        assert!(set_location_locked(&mut tab, &loc_id("loc-a"), true));
        assert!(!begin_drag(&mut tab, kind.clone()));
        assert!(set_location_locked(&mut tab, &loc_id("loc-a"), false));
        let group = group_blocks(
            &mut tab,
            &[
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Location(loc_id("loc-b")),
            ],
        )
        .unwrap();
        assert!(set_group_locked(&mut tab, &group, true));
        assert!(!begin_drag(&mut tab, kind.clone()));
        assert!(set_group_locked(&mut tab, &group, false));
        tab.history.clear();
        assert!(!begin_drag(
            &mut tab,
            DragKind::ResizeAnchor {
                anchor_id: pin("pin-c"),
                location_id: loc_id("loc-a"),
            }
        ));
        assert!(!begin_drag(
            &mut tab,
            DragKind::ResizeAnchor {
                anchor_id: pin("pin-missing"),
                location_id: loc_id("loc-a"),
            }
        ));
        assert!(!begin_drag(
            &mut tab,
            DragKind::ResizeAnchor {
                anchor_id: pin("pin-a"),
                location_id: loc_id("loc-missing"),
            }
        ));
        assert!(begin_drag(&mut tab, kind.clone()));
        assert!(!begin_drag(
            &mut tab,
            DragKind::ResizeAnchor {
                anchor_id: pin("pin-b"),
                location_id: loc_id("loc-a"),
            }
        ));
        assert!(update_drag(&mut tab, 5.0, 5.0));
        assert!(cancel_drag(&mut tab));
        tab.history.clear();

        let target = InlineTarget::LocationTitle(loc_id("loc-b"));
        assert!(begin_inline_edit(&mut tab, target));
        assert!(!begin_drag(&mut tab, kind.clone()));
        let _ = cancel_inline_edit(&mut tab);
        assert!(tab.inline_edit.is_none());
        assert!(!tab.history.in_transaction());

        // A locked note attached to the anchor blocks both anchor drags.
        assert!(attach_note_to(
            &mut tab,
            &note_id("note-1"),
            &NoteTarget::Anchor(pin("pin-a")),
        ));
        assert!(set_note_locked(&mut tab, &note_id("note-1"), true));
        assert!(!begin_drag(&mut tab, kind.clone()));
        assert!(!begin_drag(
            &mut tab,
            DragKind::Anchor {
                anchor_id: pin("pin-a"),
                location_id: loc_id("loc-a"),
            }
        ));
        assert!(set_note_locked(&mut tab, &note_id("note-1"), false));
        assert!(begin_drag(&mut tab, kind));
        assert!(update_drag(&mut tab, 2.0, 2.0));
        assert!(cancel_drag(&mut tab));
        assert!(tab.drag.is_none());
    }
}

mod qa2_note_targets_and_clipboard_tests {
    use super::*;

    use crate::demo::DEMO_RUMOR_NOTE_ID;

    fn qa2_location_attachment(attachment: &Option<NoteAttachment>) -> (LocationId, f32, f32) {
        match attachment {
            Some(NoteAttachment::Location { location_id, u, v }) => (location_id.clone(), *u, *v),
            other => panic!("expected Location attachment, got {other:?}"),
        }
    }

    fn qa2_empty_tab(id: u64, title: &str) -> AtlasTab {
        AtlasTab::with_project(
            TabId::new(id),
            Project {
                title: title.to_owned(),
                locations: Vec::new(),
                paths: Vec::new(),
                notes: Vec::new(),
                groups: Vec::new(),
            },
        )
    }

    fn qa2_group(id: &str, name: &str) -> Group {
        Group {
            id: GroupId::from(id),
            name: name.to_owned(),
            color: GroupColor::Gold,
            parent_id: None,
            hidden: false,
            locked: false,
        }
    }

    #[test]
    fn qa2_attach_note_to_all_targets_offsets_replace_detach_locked_and_history() {
        let mut tab = self::tab();
        let note = note_id("note-1");
        assert_eq!(find_note(&tab, "note-1").attachment, None);
        let history_before = tab.history.undo_len();
        assert!(attach_note_to(
            &mut tab,
            &note,
            &NoteTarget::Location(loc_id("loc-a")),
        ));
        assert_eq!(tab.history.undo_len(), history_before + 1);
        let (location_id, u, v) = qa2_location_attachment(&find_note(&tab, "note-1").attachment);
        assert_eq!(location_id, loc_id("loc-a"));
        assert_close(u, 0.1);
        assert_close(v, 0.1);
        assert_close(find_note(&tab, "note-1").x, 30.0);
        assert_close(find_note(&tab, "note-1").y, 20.0);
        assert!(!attach_note_to(
            &mut tab,
            &note,
            &NoteTarget::Location(loc_id("loc-a")),
        ));
        assert_eq!(tab.history.undo_len(), history_before + 1);

        let anchor_world = world(&tab, "pin-a");
        assert_point_close(anchor_world, [60.0, 40.0]);
        assert!(attach_note_to(
            &mut tab,
            &note,
            &NoteTarget::Anchor(pin("pin-a")),
        ));
        assert_eq!(tab.history.undo_len(), history_before + 2);
        match find_note(&tab, "note-1")
            .attachment
            .clone()
            .expect("anchor attachment")
        {
            NoteAttachment::Anchor {
                anchor_id,
                offset_x,
                offset_y,
            } => {
                assert_eq!(anchor_id, pin("pin-a"));
                assert_close(offset_x, 30.0 - anchor_world[0]);
                assert_close(offset_y, 20.0 - anchor_world[1]);
            }
            other => panic!("expected Anchor attachment, got {other:?}"),
        }
        assert_close(find_note(&tab, "note-1").x, 30.0);
        assert_close(find_note(&tab, "note-1").y, 20.0);
        assert!(!attach_note_to(
            &mut tab,
            &note,
            &NoteTarget::Anchor(pin("pin-a")),
        ));

        assert!(attach_note_to(
            &mut tab,
            &note,
            &NoteTarget::Path(path_id("way-1")),
        ));
        assert_eq!(tab.history.undo_len(), history_before + 3);
        assert_eq!(
            find_note(&tab, "note-1").attachment,
            Some(NoteAttachment::Path {
                path_id: path_id("way-1")
            })
        );
        assert_close(find_note(&tab, "note-1").x, 30.0);
        assert_close(find_note(&tab, "note-1").y, 20.0);
        assert!(!attach_note_to(
            &mut tab,
            &note,
            &NoteTarget::Path(path_id("way-1")),
        ));

        let group = group_blocks(
            &mut tab,
            &[
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Location(loc_id("loc-b")),
            ],
        )
        .expect("group");
        let history_before_group = tab.history.undo_len();
        assert!(attach_note_to(
            &mut tab,
            &note,
            &NoteTarget::Group(group.clone()),
        ));
        assert_eq!(tab.history.undo_len(), history_before_group + 1);
        assert_eq!(
            find_note(&tab, "note-1").attachment,
            Some(NoteAttachment::Group {
                group_id: group.clone()
            })
        );
        assert_close(find_note(&tab, "note-1").x, 30.0);
        assert_close(find_note(&tab, "note-1").y, 20.0);
        assert!(!attach_note_to(
            &mut tab,
            &note,
            &NoteTarget::Group(group.clone()),
        ));

        let history_before_detach = tab.history.undo_len();
        assert!(detach_note(&mut tab, &note));
        assert_eq!(tab.history.undo_len(), history_before_detach + 1);
        assert_eq!(find_note(&tab, "note-1").attachment, None);
        assert_close(find_note(&tab, "note-1").x, 30.0);
        assert_close(find_note(&tab, "note-1").y, 20.0);
        assert!(!detach_note(&mut tab, &note));

        let before = tab.project.clone();
        let history_before_missing = tab.history.undo_len();
        for target in [
            NoteTarget::Location(loc_id("loc-missing")),
            NoteTarget::Anchor(pin("pin-missing")),
            NoteTarget::Path(path_id("way-missing")),
            NoteTarget::Group(group_id("grp-missing")),
        ] {
            assert!(!attach_note_to(&mut tab, &note, &target));
        }
        assert_eq!(tab.project, before);
        assert_eq!(tab.history.undo_len(), history_before_missing);

        // attach_note is the Location wrapper.
        assert!(attach_note(&mut tab, &note, &loc_id("loc-a")));
        let (location_id, _, _) = qa2_location_attachment(&find_note(&tab, "note-1").attachment);
        assert_eq!(location_id, loc_id("loc-a"));

        // A locked note rejects attach/replace and detach without changes.
        assert!(set_note_locked(&mut tab, &note, true));
        let before = tab.project.clone();
        let history_before_locked = tab.history.undo_len();
        assert!(!attach_note_to(
            &mut tab,
            &note,
            &NoteTarget::Anchor(pin("pin-a")),
        ));
        assert!(!attach_note_to(
            &mut tab,
            &note,
            &NoteTarget::Path(path_id("way-1")),
        ));
        assert!(!attach_note_to(
            &mut tab,
            &note,
            &NoteTarget::Group(group.clone()),
        ));
        assert!(!detach_note(&mut tab, &note));
        assert_eq!(tab.project, before);
        assert_eq!(tab.history.undo_len(), history_before_locked);
        assert!(set_note_locked(&mut tab, &note, false));
        assert!(attach_note_to(
            &mut tab,
            &note,
            &NoteTarget::Path(path_id("way-1")),
        ));
    }

    #[test]
    fn qa2_notes_follow_location_and_anchor_targets_without_double_shift() {
        // Location target: move/position/resize/selection/group shift the note once.
        let mut tab = self::tab();
        assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
        tab.history.clear();
        assert!(move_location(&mut tab, &loc_id("loc-a"), 50.0, -20.0));
        assert_close(find_note(&tab, "note-1").x, 80.0);
        assert_close(find_note(&tab, "note-1").y, 0.0);
        assert!(set_location_position(
            &mut tab,
            &loc_id("loc-a"),
            100.0,
            50.0
        ));
        assert_close(find_note(&tab, "note-1").x, 130.0);
        assert_close(find_note(&tab, "note-1").y, 70.0);
        assert!(resize_location(&mut tab, &loc_id("loc-a"), 600.0));
        assert_close(find_note(&tab, "note-1").x, 160.0);
        assert_close(find_note(&tab, "note-1").y, 90.0);
        assert!(resize_location(&mut tab, &loc_id("loc-a"), 300.0));
        assert_close(find_note(&tab, "note-1").x, 130.0);
        assert_close(find_note(&tab, "note-1").y, 70.0);
        assert_eq!(tab.history.undo_len(), 4);
        let (_, u, v) = qa2_location_attachment(&find_note(&tab, "note-1").attachment);
        assert_close(u, 0.1);
        assert_close(v, 0.1);

        tab.selection = Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ]));
        assert!(move_selection(&mut tab, 10.0, 20.0));
        assert_eq!(
            (
                find_location(&tab, "loc-a").x,
                find_location(&tab, "loc-a").y
            ),
            (110.0, 70.0)
        );
        assert_close(find_note(&tab, "note-1").x, 140.0);
        assert_close(find_note(&tab, "note-1").y, 90.0);
        assert_eq!(tab.history.undo_len(), 5);
        assert!(tab.undo());
        assert_close(find_note(&tab, "note-1").x, 130.0);
        assert_close(find_note(&tab, "note-1").y, 70.0);
        assert!(tab.redo());
        let group = group_blocks(
            &mut tab,
            &[
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Note(note_id("note-1")),
            ],
        )
        .expect("group");
        let note_before = find_note(&tab, "note-1").clone();
        assert!(move_group(&mut tab, &group, -15.0, 25.0));
        assert_eq!(
            (
                find_location(&tab, "loc-a").x,
                find_location(&tab, "loc-a").y
            ),
            (95.0, 95.0)
        );
        assert_close(find_note(&tab, "note-1").x, note_before.x - 15.0);
        assert_close(find_note(&tab, "note-1").y, note_before.y + 25.0);

        // Anchor target: follows anchor drag, location move/resize and selections once.
        let mut tab = self::tab();
        assert!(attach_note_to(
            &mut tab,
            &note_id("note-2"),
            &NoteTarget::Anchor(pin("pin-a")),
        ));
        tab.history.clear();
        let offset = match find_note(&tab, "note-2")
            .attachment
            .clone()
            .expect("anchor attachment")
        {
            NoteAttachment::Anchor {
                offset_x, offset_y, ..
            } => [offset_x, offset_y],
            other => panic!("expected Anchor attachment, got {other:?}"),
        };
        assert_close(offset[0], 340.0);
        assert_close(offset[1], 260.0);
        assert!(begin_drag(
            &mut tab,
            DragKind::Anchor {
                anchor_id: pin("pin-a"),
                location_id: loc_id("loc-a"),
            }
        ));
        assert!(update_drag(&mut tab, 30.0, 20.0));
        assert_point_close(world(&tab, "pin-a"), [90.0, 60.0]);
        assert_close(find_note(&tab, "note-2").x, 430.0);
        assert_close(find_note(&tab, "note-2").y, 320.0);
        assert!(end_drag(&mut tab));
        assert_eq!(tab.history.undo_len(), 1);
        assert!(tab.undo());
        assert_point_close(world(&tab, "pin-a"), [60.0, 40.0]);
        assert_close(find_note(&tab, "note-2").x, 400.0);
        assert_close(find_note(&tab, "note-2").y, 300.0);
        assert!(tab.redo());

        assert!(move_location(&mut tab, &loc_id("loc-a"), 50.0, -20.0));
        let anchor_world = world(&tab, "pin-a");
        assert_point_close(anchor_world, [140.0, 40.0]);
        assert_close(find_note(&tab, "note-2").x, anchor_world[0] + offset[0]);
        assert_close(find_note(&tab, "note-2").y, anchor_world[1] + offset[1]);
        assert!(resize_location(&mut tab, &loc_id("loc-a"), 600.0));
        let anchor_world = world(&tab, "pin-a");
        assert_close(find_note(&tab, "note-2").x, anchor_world[0] + offset[0]);
        assert_close(find_note(&tab, "note-2").y, anchor_world[1] + offset[1]);

        let note_before = find_note(&tab, "note-2").clone();
        let anchor_before = world(&tab, "pin-a");
        tab.selection = Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-2")),
        ]));
        assert!(move_selection(&mut tab, 10.0, 15.0));
        let anchor_after = world(&tab, "pin-a");
        assert_point_close(
            anchor_after,
            [anchor_before[0] + 10.0, anchor_before[1] + 15.0],
        );
        assert_close(find_note(&tab, "note-2").x, anchor_after[0] + offset[0]);
        assert_close(find_note(&tab, "note-2").y, anchor_after[1] + offset[1]);
        assert_close(find_note(&tab, "note-2").x, note_before.x + 10.0);
        assert_close(find_note(&tab, "note-2").y, note_before.y + 15.0);

        let group = group_blocks(
            &mut tab,
            &[
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Note(note_id("note-2")),
            ],
        )
        .expect("group");
        let note_before = find_note(&tab, "note-2").clone();
        let anchor_before = world(&tab, "pin-a");
        assert!(move_group(&mut tab, &group, -5.0, 7.0));
        let anchor_after = world(&tab, "pin-a");
        assert_point_close(
            anchor_after,
            [anchor_before[0] - 5.0, anchor_before[1] + 7.0],
        );
        assert_close(find_note(&tab, "note-2").x, anchor_after[0] + offset[0]);
        assert_close(find_note(&tab, "note-2").y, anchor_after[1] + offset[1]);
        assert_close(find_note(&tab, "note-2").x, note_before.x - 5.0);
        assert_close(find_note(&tab, "note-2").y, note_before.y + 7.0);

        // Path/Group targets stay in place when the target moves; the note itself can move.
        let mut tab = self::tab();
        assert!(attach_note_to(
            &mut tab,
            &note_id("note-1"),
            &NoteTarget::Path(path_id("way-1")),
        ));
        let before = (find_note(&tab, "note-1").x, find_note(&tab, "note-1").y);
        assert!(move_location(&mut tab, &loc_id("loc-a"), 20.0, 10.0));
        assert!(resize_location(&mut tab, &loc_id("loc-a"), 400.0));
        assert!(begin_drag(
            &mut tab,
            DragKind::Anchor {
                anchor_id: pin("pin-a"),
                location_id: loc_id("loc-a"),
            }
        ));
        assert!(update_drag(&mut tab, 10.0, 10.0));
        assert!(end_drag(&mut tab));
        assert_close(find_note(&tab, "note-1").x, before.0);
        assert_close(find_note(&tab, "note-1").y, before.1);
        assert_eq!(
            find_note(&tab, "note-1").attachment,
            Some(NoteAttachment::Path {
                path_id: path_id("way-1")
            })
        );
        assert!(move_note(&mut tab, &note_id("note-1"), 5.0, 6.0));
        assert_close(find_note(&tab, "note-1").x, before.0 + 5.0);
        assert_close(find_note(&tab, "note-1").y, before.1 + 6.0);
        assert_eq!(
            find_note(&tab, "note-1").attachment,
            Some(NoteAttachment::Path {
                path_id: path_id("way-1")
            })
        );

        let group = group_blocks(
            &mut tab,
            &[
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Location(loc_id("loc-b")),
            ],
        )
        .expect("group");
        assert!(attach_note_to(
            &mut tab,
            &note_id("note-1"),
            &NoteTarget::Group(group.clone()),
        ));
        let before_group = (find_note(&tab, "note-1").x, find_note(&tab, "note-1").y);
        assert!(move_group(&mut tab, &group, 10.0, 5.0));
        assert_close(find_note(&tab, "note-1").x, before_group.0);
        assert_close(find_note(&tab, "note-1").y, before_group.1);
        assert_eq!(
            find_note(&tab, "note-1").attachment,
            Some(NoteAttachment::Group {
                group_id: group.clone()
            })
        );
        assert!(move_note(&mut tab, &note_id("note-1"), -2.0, 3.0));
        assert_close(find_note(&tab, "note-1").x, before_group.0 - 2.0);
        assert_close(find_note(&tab, "note-1").y, before_group.1 + 3.0);
    }

    #[test]
    fn qa2_sync_note_attachments_updates_location_and_anchor_targets_only() {
        let mut project = self::tab().project;
        {
            let note = project
                .notes
                .iter_mut()
                .find(|note| note.id == note_id("note-1"))
                .unwrap();
            note.attachment = Some(NoteAttachment::Location {
                location_id: loc_id("loc-a"),
                u: 0.5,
                v: 0.25,
            });
            note.x = 0.0;
            note.y = 0.0;
        }
        {
            let note = project
                .notes
                .iter_mut()
                .find(|note| note.id == note_id("note-2"))
                .unwrap();
            note.attachment = Some(NoteAttachment::Anchor {
                anchor_id: pin("pin-b"),
                offset_x: 10.0,
                offset_y: -5.0,
            });
            note.x = 0.0;
            note.y = 0.0;
        }
        sync_note_attachments(&mut project);
        let note1 = project
            .notes
            .iter()
            .find(|note| note.id == note_id("note-1"))
            .unwrap();
        let note2 = project
            .notes
            .iter()
            .find(|note| note.id == note_id("note-2"))
            .unwrap();
        assert_close(note1.x, 150.0);
        assert_close(note1.y, 50.0);
        assert_close(note2.x, 280.0);
        assert_close(note2.y, 95.0);

        // Path/Group attached notes are link-only and are not synced.
        project
            .notes
            .iter_mut()
            .find(|note| note.id == note_id("note-1"))
            .unwrap()
            .attachment = Some(NoteAttachment::Path {
            path_id: path_id("way-1"),
        });
        project
            .notes
            .iter_mut()
            .find(|note| note.id == note_id("note-1"))
            .unwrap()
            .x = 11.0;
        project
            .notes
            .iter_mut()
            .find(|note| note.id == note_id("note-2"))
            .unwrap()
            .attachment = Some(NoteAttachment::Group {
            group_id: group_id("grp-sync-missing"),
        });
        project
            .notes
            .iter_mut()
            .find(|note| note.id == note_id("note-2"))
            .unwrap()
            .x = 22.0;
        sync_note_attachments(&mut project);
        assert_close(
            project
                .notes
                .iter()
                .find(|note| note.id == note_id("note-1"))
                .unwrap()
                .x,
            11.0,
        );
        assert_close(
            project
                .notes
                .iter()
                .find(|note| note.id == note_id("note-2"))
                .unwrap()
                .x,
            22.0,
        );
    }

    #[test]
    fn qa2_locked_location_and_anchor_notes_block_moves_resizes_and_delete() {
        // Location target lock blocks all location mutations and deletion.
        let mut tab = self::tab();
        let group = group_blocks(
            &mut tab,
            &[
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Location(loc_id("loc-b")),
            ],
        )
        .expect("group");
        assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
        assert!(set_note_locked(&mut tab, &note_id("note-1"), true));
        let before = tab.project.clone();
        let history_before = tab.history.undo_len();
        assert!(!move_location(&mut tab, &loc_id("loc-a"), 10.0, 10.0));
        assert!(!set_location_position(&mut tab, &loc_id("loc-a"), 1.0, 2.0));
        assert!(!resize_location(&mut tab, &loc_id("loc-a"), 400.0));
        assert!(!delete_location(&mut tab, &loc_id("loc-a")));
        tab.selection = Selection::Location(loc_id("loc-a"));
        assert!(!move_selection(&mut tab, 10.0, 10.0));
        assert!(!begin_drag(&mut tab, DragKind::Move));
        assert!(!begin_drag(&mut tab, DragKind::Resize(loc_id("loc-a"))));
        assert!(!move_group(&mut tab, &group, 10.0, 10.0));
        tab.selection = Selection::Group(group.clone());
        assert!(!begin_drag(&mut tab, DragKind::Move));
        assert_eq!(tab.project, before);
        assert_eq!(tab.history.undo_len(), history_before);
        assert!(tab.drag.is_none());

        // Anchor target lock blocks anchor moves/resizes and deletion of target.
        let mut tab = self::tab();
        assert!(attach_note_to(
            &mut tab,
            &note_id("note-2"),
            &NoteTarget::Anchor(pin("pin-a")),
        ));
        assert!(set_note_locked(&mut tab, &note_id("note-2"), true));
        let before = tab.project.clone();
        let history_before = tab.history.undo_len();
        assert!(!move_location(&mut tab, &loc_id("loc-a"), 5.0, 5.0));
        assert!(!resize_location(&mut tab, &loc_id("loc-a"), 320.0));
        assert!(!set_location_position(&mut tab, &loc_id("loc-a"), 1.0, 1.0));
        assert!(!begin_drag(
            &mut tab,
            DragKind::Anchor {
                anchor_id: pin("pin-a"),
                location_id: loc_id("loc-a"),
            }
        ));
        assert!(!begin_drag(
            &mut tab,
            DragKind::ResizeAnchor {
                anchor_id: pin("pin-a"),
                location_id: loc_id("loc-a"),
            }
        ));
        assert!(!set_anchor_size(&mut tab, &pin("pin-a"), Some(10.0)));
        assert!(!delete_anchor(&mut tab, &pin("pin-a")));
        assert!(!delete_location(&mut tab, &loc_id("loc-a")));
        assert_eq!(tab.project, before);
        assert_eq!(tab.history.undo_len(), history_before);
        assert!(tab.drag.is_none());
        assert!(set_note_locked(&mut tab, &note_id("note-2"), false));
        assert!(set_anchor_size(&mut tab, &pin("pin-a"), Some(10.0)));
    }

    #[test]
    fn qa2_delete_targets_clears_only_unlocked_note_attachments_and_keeps_notes() {
        // delete_anchor clears Anchor attachment and keeps the note in place.
        let mut tab = self::tab();
        assert!(attach_note_to(
            &mut tab,
            &note_id("note-1"),
            &NoteTarget::Anchor(pin("pin-a")),
        ));
        let before = (find_note(&tab, "note-1").x, find_note(&tab, "note-1").y);
        let history_before = tab.history.undo_len();
        assert!(delete_anchor(&mut tab, &pin("pin-a")));
        assert_eq!(tab.history.undo_len(), history_before + 1);
        let note = find_note(&tab, "note-1");
        assert_eq!(note.attachment, None);
        assert_close(note.x, before.0);
        assert_close(note.y, before.1);
        assert!(tab.undo());
        match find_note(&tab, "note-1")
            .attachment
            .clone()
            .expect("anchor attachment restored")
        {
            NoteAttachment::Anchor {
                anchor_id,
                offset_x,
                offset_y,
            } => {
                assert_eq!(anchor_id, pin("pin-a"));
                assert_close(offset_x, before.0 - 60.0);
                assert_close(offset_y, before.1 - 40.0);
            }
            other => panic!("expected Anchor attachment, got {other:?}"),
        }

        // delete_path clears Path attachment and keeps the note.
        let mut tab = self::tab();
        assert!(attach_note_to(
            &mut tab,
            &note_id("note-2"),
            &NoteTarget::Path(path_id("way-1")),
        ));
        let before = (find_note(&tab, "note-2").x, find_note(&tab, "note-2").y);
        assert!(delete_path(&mut tab, &path_id("way-1")));
        let note = find_note(&tab, "note-2");
        assert_eq!(note.attachment, None);
        assert_close(note.x, before.0);
        assert_close(note.y, before.1);

        // delete_group clears Group attachments of external notes without deleting them.
        let mut tab = self::tab();
        let group = group_blocks(
            &mut tab,
            &[
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Location(loc_id("loc-b")),
            ],
        )
        .expect("group");
        assert!(attach_note_to(
            &mut tab,
            &note_id("note-1"),
            &NoteTarget::Group(group.clone()),
        ));
        assert!(attach_note_to(
            &mut tab,
            &note_id("note-2"),
            &NoteTarget::Group(group.clone()),
        ));
        let before1 = (find_note(&tab, "note-1").x, find_note(&tab, "note-1").y);
        let before2 = (find_note(&tab, "note-2").x, find_note(&tab, "note-2").y);
        assert!(delete_group(&mut tab, &group));
        assert!(tab.project.groups.is_empty());
        assert!(tab.project.locations.is_empty());
        assert_eq!(tab.project.notes.len(), 2);
        let note1 = find_note(&tab, "note-1");
        let note2 = find_note(&tab, "note-2");
        assert_eq!(note1.attachment, None);
        assert_eq!(note2.attachment, None);
        assert_close(note1.x, before1.0);
        assert_close(note1.y, before1.1);
        assert_close(note2.x, before2.0);
        assert_close(note2.y, before2.1);

        // delete_location clears Location and Anchor attachments of surviving notes.
        let mut tab = self::tab();
        assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
        assert!(attach_note_to(
            &mut tab,
            &note_id("note-2"),
            &NoteTarget::Anchor(pin("pin-b")),
        ));
        let before1 = (find_note(&tab, "note-1").x, find_note(&tab, "note-1").y);
        let before2 = (find_note(&tab, "note-2").x, find_note(&tab, "note-2").y);
        assert!(delete_location(&mut tab, &loc_id("loc-a")));
        assert_eq!(tab.project.notes.len(), 2);
        let note1 = find_note(&tab, "note-1");
        let note2 = find_note(&tab, "note-2");
        assert_eq!(note1.attachment, None);
        assert_eq!(note2.attachment, None);
        assert_close(note1.x, before1.0);
        assert_close(note1.y, before1.1);
        assert_close(note2.x, before2.0);
        assert_close(note2.y, before2.1);

        // Locked Path/Group target notes protect their targets from deletion.
        let mut tab = self::tab();
        assert!(attach_note_to(
            &mut tab,
            &note_id("note-1"),
            &NoteTarget::Path(path_id("way-1")),
        ));
        assert!(set_note_locked(&mut tab, &note_id("note-1"), true));
        let before = tab.project.clone();
        assert!(!delete_path(&mut tab, &path_id("way-1")));
        assert_eq!(tab.project, before);
        let mut tab = self::tab();
        let group = group_blocks(
            &mut tab,
            &[
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Location(loc_id("loc-b")),
            ],
        )
        .expect("group");
        assert!(attach_note_to(
            &mut tab,
            &note_id("note-1"),
            &NoteTarget::Group(group.clone()),
        ));
        assert!(set_note_locked(&mut tab, &note_id("note-1"), true));
        let before = tab.project.clone();
        assert!(!delete_group(&mut tab, &group));
        assert_eq!(tab.project, before);
    }

    #[test]
    fn qa2_clipboard_remaps_all_note_targets_and_preserves_anchor_size() {
        // Location target + Anchor.size preserved in Multi copy/paste.
        let mut source = self::tab();
        assert!(set_anchor_size(&mut source, &pin("pin-a"), Some(12.5)));
        assert!(set_anchor_size(&mut source, &pin("pin-b"), Some(22.0)));
        assert!(attach_note(
            &mut source,
            &note_id("note-1"),
            &loc_id("loc-a")
        ));
        let selection = Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ]));
        let clipboard =
            copy_selection(&source.project, &source.assets, &selection).expect("clipboard");
        let mut target = qa2_empty_tab(2, "Цель");
        let selection = paste_clipboard(&mut target, &clipboard, (10.0, 20.0)).expect("paste");
        let Selection::Multi(blocks) = selection else {
            panic!("expected Multi selection, got {selection:?}");
        };
        assert_eq!(blocks.len(), 2);
        let new_loc_id = blocks
            .iter()
            .find_map(|block| block.location_id().cloned())
            .unwrap();
        let new_note_id = blocks
            .iter()
            .find_map(|block| block.note_id().cloned())
            .unwrap();
        let new_loc = target
            .project
            .locations
            .iter()
            .find(|location| location.id == new_loc_id)
            .unwrap();
        assert_eq!(new_loc.anchors.len(), 2);
        assert_eq!(new_loc.anchors[0].size, Some(12.5));
        assert_eq!(new_loc.anchors[1].size, Some(22.0));
        assert!(
            new_loc
                .anchors
                .iter()
                .all(|anchor| anchor.id != pin("pin-a") && anchor.id != pin("pin-b"))
        );
        let new_note = target
            .project
            .notes
            .iter()
            .find(|note| note.id == new_note_id)
            .unwrap();
        match new_note
            .attachment
            .clone()
            .expect("remapped location attachment")
        {
            NoteAttachment::Location { location_id, u, v } => {
                assert_eq!(location_id, new_loc_id);
                assert_close(u, 0.1);
                assert_close(v, 0.1);
            }
            other => panic!("expected Location attachment, got {other:?}"),
        }
        assert_close(new_note.x, 40.0);
        assert_close(new_note.y, 40.0);
        assert_eq!(target.history.undo_len(), 1);

        // Duplicate keeps anchor size, remaps Location target and mints new ids.
        let mut dup_tab = self::tab();
        assert!(set_anchor_size(&mut dup_tab, &pin("pin-a"), Some(9.5)));
        assert!(attach_note(
            &mut dup_tab,
            &note_id("note-1"),
            &loc_id("loc-a")
        ));
        dup_tab.history.clear();
        let selection = Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ]));
        let duplicated = duplicate_selection(&mut dup_tab, &selection).expect("duplicate");
        let Selection::Multi(blocks) = duplicated else {
            panic!("expected Multi duplicate selection");
        };
        let dup_loc_id = blocks
            .iter()
            .find_map(|block| block.location_id().cloned())
            .unwrap();
        let dup_note_id = blocks
            .iter()
            .find_map(|block| block.note_id().cloned())
            .unwrap();
        assert_ne!(dup_loc_id, loc_id("loc-a"));
        let dup_loc = dup_tab
            .project
            .locations
            .iter()
            .find(|location| location.id == dup_loc_id)
            .unwrap();
        assert_eq!(dup_loc.anchors[0].size, Some(9.5));
        assert_eq!(
            dup_tab
                .project
                .locations
                .iter()
                .find(|location| location.id == loc_id("loc-a"))
                .unwrap()
                .anchors[0]
                .size,
            Some(9.5)
        );
        let dup_note = dup_tab
            .project
            .notes
            .iter()
            .find(|note| note.id == dup_note_id)
            .unwrap();
        match dup_note.attachment.clone().expect("duplicate attachment") {
            NoteAttachment::Location { location_id, u, v } => {
                assert_eq!(location_id, dup_loc_id);
                assert_close(u, 0.1);
                assert_close(v, 0.1);
            }
            other => panic!("expected Location attachment, got {other:?}"),
        }
        assert_close(dup_note.x, 54.0);
        assert_close(dup_note.y, 44.0);

        // Anchor target remaps to the copied anchor with the same world offset.
        let mut source = self::tab();
        assert!(attach_note_to(
            &mut source,
            &note_id("note-1"),
            &NoteTarget::Anchor(pin("pin-a")),
        ));
        let selection = Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ]));
        let clipboard =
            copy_selection(&source.project, &source.assets, &selection).expect("clipboard");
        let mut target = qa2_empty_tab(3, "Цель Anchor");
        let selection = paste_clipboard(&mut target, &clipboard, (0.0, 0.0)).expect("paste");
        let Selection::Multi(blocks) = selection else {
            panic!("expected Multi selection");
        };
        let new_loc_id = blocks
            .iter()
            .find_map(|block| block.location_id().cloned())
            .unwrap();
        let new_note_id = blocks
            .iter()
            .find_map(|block| block.note_id().cloned())
            .unwrap();
        let new_loc = target
            .project
            .locations
            .iter()
            .find(|location| location.id == new_loc_id)
            .unwrap();
        let new_note = target
            .project
            .notes
            .iter()
            .find(|note| note.id == new_note_id)
            .unwrap();
        match new_note.attachment.clone().expect("anchor attachment") {
            NoteAttachment::Anchor {
                anchor_id,
                offset_x,
                offset_y,
            } => {
                assert_eq!(anchor_id, new_loc.anchors[0].id);
                assert_ne!(anchor_id, pin("pin-a"));
                assert_close(offset_x, -30.0);
                assert_close(offset_y, -20.0);
            }
            other => panic!("expected Anchor attachment, got {other:?}"),
        }

        // Group target remaps to the copied group when the note is part of the group.
        let mut source = self::tab();
        let group = group_blocks(
            &mut source,
            &[
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Note(note_id("note-1")),
            ],
        )
        .expect("group");
        assert!(attach_note_to(
            &mut source,
            &note_id("note-1"),
            &NoteTarget::Group(group.clone()),
        ));
        source.history.clear();
        let clipboard = copy_selection(
            &source.project,
            &source.assets,
            &Selection::Group(group.clone()),
        )
        .expect("group clipboard");
        let mut target = qa2_empty_tab(4, "Цель Group");
        let selection = paste_clipboard(&mut target, &clipboard, (0.0, 0.0)).expect("paste");
        let Selection::Group(new_group) = selection else {
            panic!("expected Group selection, got {selection:?}");
        };
        assert_ne!(new_group, group);
        let copied_note = target
            .project
            .notes
            .iter()
            .find(|note| note.title.contains(" (копия)"))
            .expect("copied note");
        assert_eq!(
            copied_note.attachment,
            Some(NoteAttachment::Group {
                group_id: new_group.clone()
            })
        );
        assert_eq!(copied_note.group_id, Some(new_group.clone()));
        let copied_loc = target
            .project
            .locations
            .iter()
            .find(|location| location.title.contains(" (копия)"))
            .expect("copied location");
        assert_eq!(copied_loc.group_id, Some(new_group));

        // Path target is link-only and is cleared when the path is not in the clipboard.
        let mut source = self::tab();
        assert!(attach_note_to(
            &mut source,
            &note_id("note-1"),
            &NoteTarget::Path(path_id("way-1")),
        ));
        let clipboard = copy_selection(
            &source.project,
            &source.assets,
            &Selection::Note(note_id("note-1")),
        )
        .expect("note clipboard");
        let mut target = qa2_empty_tab(5, "Цель Path");
        let selection = paste_clipboard(&mut target, &clipboard, (0.0, 0.0)).expect("paste");
        let Selection::Note(new_note) = selection else {
            panic!("expected Note selection, got {selection:?}");
        };
        let copied = target
            .project
            .notes
            .iter()
            .find(|note| note.id == new_note)
            .unwrap();
        assert_eq!(copied.attachment, None);
        let clipboard = copy_selection(
            &source.project,
            &source.assets,
            &Selection::Multi(HashSet::from([
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Note(note_id("note-1")),
            ])),
        )
        .expect("multi clipboard");
        let mut target = qa2_empty_tab(6, "Цель Path Multi");
        let selection = paste_clipboard(&mut target, &clipboard, (0.0, 0.0)).expect("paste");
        let Selection::Multi(blocks) = selection else {
            panic!("expected Multi selection");
        };
        let new_note_id = blocks
            .iter()
            .find_map(|block| block.note_id().cloned())
            .unwrap();
        assert_eq!(
            target
                .project
                .notes
                .iter()
                .find(|note| note.id == new_note_id)
                .unwrap()
                .attachment,
            None
        );

        // Anchor target is cleared when the anchor is not part of the clipboard.
        let mut source = self::tab();
        assert!(attach_note_to(
            &mut source,
            &note_id("note-1"),
            &NoteTarget::Anchor(pin("pin-a")),
        ));
        let clipboard = copy_selection(
            &source.project,
            &source.assets,
            &Selection::Note(note_id("note-1")),
        )
        .expect("note clipboard");
        let mut target = qa2_empty_tab(7, "Цель Anchor alone");
        let selection = paste_clipboard(&mut target, &clipboard, (0.0, 0.0)).expect("paste");
        let Selection::Note(new_note) = selection else {
            panic!("expected Note selection");
        };
        assert_eq!(
            target
                .project
                .notes
                .iter()
                .find(|note| note.id == new_note)
                .unwrap()
                .attachment,
            None
        );
    }

    #[test]
    fn qa2_note_target_labels_search_marks_and_order() {
        let tab = self::tab();
        let project = &tab.project;
        assert_eq!(
            note_attachment_label(
                project,
                &NoteAttachment::Location {
                    location_id: loc_id("loc-a"),
                    u: 0.1,
                    v: 0.1,
                }
            ),
            "Старый перевал"
        );
        assert_eq!(
            note_attachment_label(
                project,
                &NoteAttachment::Anchor {
                    anchor_id: pin("pin-a"),
                    offset_x: 0.0,
                    offset_y: 0.0,
                }
            ),
            "Старый перевал · Северные ворота"
        );
        assert_eq!(
            note_attachment_label(
                project,
                &NoteAttachment::Path {
                    path_id: path_id("way-1"),
                }
            ),
            "Путь · Соляной тракт"
        );
        let mut grouped = project.clone();
        grouped.groups.push(qa2_group("grp-label", "Северный путь"));
        assert_eq!(
            note_attachment_label(
                &grouped,
                &NoteAttachment::Group {
                    group_id: group_id("grp-label"),
                }
            ),
            "Группа · Северный путь"
        );
        assert_eq!(
            note_attachment_label(
                project,
                &NoteAttachment::Location {
                    location_id: loc_id("loc-missing"),
                    u: 0.0,
                    v: 0.0,
                }
            ),
            "Локация"
        );
        assert_eq!(
            note_attachment_label(
                project,
                &NoteAttachment::Anchor {
                    anchor_id: pin("pin-missing"),
                    offset_x: 0.0,
                    offset_y: 0.0,
                }
            ),
            "Точка"
        );
        assert_eq!(
            note_attachment_label(
                project,
                &NoteAttachment::Path {
                    path_id: path_id("way-missing"),
                }
            ),
            "Путь"
        );
        assert_eq!(
            note_attachment_label(
                project,
                &NoteAttachment::Group {
                    group_id: group_id("grp-missing"),
                }
            ),
            "Группа"
        );
        let mut empty_named = project.clone();
        empty_named.locations[0].title.clear();
        empty_named.locations[0].anchors[0].name.clear();
        empty_named.paths[0].name.clear();
        empty_named.groups.push(qa2_group("grp-empty", ""));
        assert_eq!(
            note_attachment_label(
                &empty_named,
                &NoteAttachment::Location {
                    location_id: loc_id("loc-a"),
                    u: 0.0,
                    v: 0.0,
                }
            ),
            "Без названия"
        );
        assert_eq!(
            note_attachment_label(
                &empty_named,
                &NoteAttachment::Anchor {
                    anchor_id: pin("pin-a"),
                    offset_x: 0.0,
                    offset_y: 0.0,
                }
            ),
            "Без названия · Точка 1"
        );
        assert_eq!(
            note_attachment_label(
                &empty_named,
                &NoteAttachment::Path {
                    path_id: path_id("way-1"),
                }
            ),
            "Путь · Без названия"
        );
        assert_eq!(
            note_attachment_label(
                &empty_named,
                &NoteAttachment::Group {
                    group_id: group_id("grp-empty"),
                }
            ),
            "Группа · Без названия"
        );

        // Search finds notes with Anchor/Path attachments and marks hidden/locked.
        let mut search_tab = self::tab();
        assert!(attach_note_to(
            &mut search_tab,
            &note_id("note-1"),
            &NoteTarget::Anchor(pin("pin-a")),
        ));
        assert!(attach_note_to(
            &mut search_tab,
            &note_id("note-2"),
            &NoteTarget::Path(path_id("way-1")),
        ));
        assert!(set_note_hidden(&mut search_tab, &note_id("note-1"), true));
        assert!(set_note_locked(&mut search_tab, &note_id("note-2"), true));
        let results = search_project(&search_tab.project, "Текст");
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].target, SearchTarget::Note(note_id("note-1")));
        assert_eq!(results[1].target, SearchTarget::Note(note_id("note-2")));
        assert!(results[0].hidden);
        assert!(!results[0].locked);
        assert!(!results[1].hidden);
        assert!(results[1].locked);

        // Result order stays locations -> notes -> paths -> groups, query trimmed/case-insensitive.
        let mut order_project = self::tab().project;
        order_project.locations[0].title = "Тракт".to_owned();
        order_project.notes[0].title = "Тракт".to_owned();
        order_project.paths[0].name = "Тракт".to_owned();
        order_project.groups.push(qa2_group("grp-order", "Тракт"));
        let ordered = search_project(&order_project, "  тракт  ");
        let targets: Vec<SearchTarget> =
            ordered.iter().map(|result| result.target.clone()).collect();
        assert_eq!(
            targets,
            vec![
                SearchTarget::Location(loc_id("loc-a")),
                SearchTarget::Note(note_id("note-1")),
                SearchTarget::Path(path_id("way-1")),
                SearchTarget::Group(group_id("grp-order")),
            ]
        );

        // App search jump still selects a note target.
        let ctx = egui::Context::default();
        let mut app = GridMapApp::new_headless_with_demo();
        app.jump_to_search_target(&ctx, SearchTarget::Note(NoteId::from(DEMO_RUMOR_NOTE_ID)));
        assert_eq!(
            app.tabs.active().unwrap().selection,
            Selection::Note(NoteId::from(DEMO_RUMOR_NOTE_ID))
        );
        assert!(app.ui.inspector_open);
    }
}
