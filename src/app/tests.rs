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
use crate::persistence::{ProjectFile, validate_project_file};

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
                    },
                    Anchor {
                        id: pin("pin-b"),
                        name: "Смотровая".to_owned(),
                        u: 0.9,
                        v: 0.5,
                    },
                ],
                z_index: 0,
                group_id: None,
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
                }],
                z_index: 0,
                group_id: None,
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
            bend: DEFAULT_BEND,
            waypoints: Vec::new(),
            description: "Караванная дорога.".to_owned(),
            z_index: DEFAULT_PATH_Z,
        }],
        notes: vec![
            Note {
                id: note_id("note-1"),
                x: 30.0,
                y: 20.0,
                tone: NoteTone::Parchment,
                title: "Слух из таверны".to_owned(),
                text: "Текст заметки.".to_owned(),
                z_index: 0,
                group_id: None,
                attachment: None,
            },
            Note {
                id: note_id("note-2"),
                x: 400.0,
                y: 300.0,
                tone: NoteTone::Ink,
                title: "Свободная заметка".to_owned(),
                text: "Текст.".to_owned(),
                z_index: 0,
                group_id: None,
                attachment: None,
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
            tone: NoteTone::Parchment,
            title: "Заметка".to_owned(),
            text: String::new(),
            z_index: DEFAULT_BLOCK_Z,
            group_id: None,
            attachment: None,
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
                bend: 0.0,
                waypoints: Vec::new(),
                description: String::new(),
                z_index: DEFAULT_PATH_Z,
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
    assert_eq!(tab.tool, Tool::Select);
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
    });
    tab.inline_edit = Some(InlineEdit {
        target: InlineTarget::NoteTitle(note_id("note-1")),
        original: "Слух из таверны".to_owned(),
        text: "Слух".to_owned(),
    });
    assert!(tab.redo());
    assert!(tab.drag.is_none());
    assert!(tab.inline_edit.is_none());
    assert_eq!(tab.tool, Tool::Select);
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
    let attachment = find_note(&tab, "note-1")
        .attachment
        .clone()
        .expect("note must be attached");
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
    let resized_attachment = find_note(&tab, "note-1")
        .attachment
        .clone()
        .expect("note must stay attached");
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
            .map(|a| a.location_id.clone()),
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
fn add_path_validates_anchors_duplicates_and_defaults() {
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
    assert_eq!(tab.tool, Tool::Select);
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
    assert_eq!(
        add_path(&mut tab, &pin("pin-a"), &pin("pin-c")),
        Err(PathError::Duplicate)
    );
    assert_eq!(
        add_path(&mut tab, &pin("pin-c"), &pin("pin-a")),
        Err(PathError::Duplicate)
    );
    assert_eq!(tab.history.undo_len(), undo_after);
    assert_eq!(tab.project.paths.len(), 2);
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
    let attachment = attached.attachment.clone().expect("note must be attached");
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
    assert_close(moved.attachment.as_ref().expect("attached").u, 0.2);
    assert_close(moved.attachment.as_ref().expect("attached").v, 0.2);

    assert!(move_note(&mut tab, &note_id("note-1"), 10000.0, 0.0));
    let clamped = find_note(&tab, "note-1");
    assert_eq!(clamped.attachment.as_ref().expect("attached").u, MAX_ATTACH);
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
    let attachment = attached.attachment.clone().expect("attached");
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_eq!(attachment.u, MAX_ATTACH);
    assert_eq!(attachment.v, MAX_ATTACH);
    assert_close(attached.x, MAX_ATTACH * 300.0);
    assert_close(attached.y, MAX_ATTACH * 200.0);

    assert!(move_note(&mut tab, &note_id("note-2"), -10000.0, -10000.0));
    assert!(attach_note(&mut tab, &note_id("note-2"), &loc_id("loc-a")));
    let attached = find_note(&tab, "note-2");
    let attachment = attached.attachment.clone().expect("attached");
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
    let attachment = attached.attachment.clone().expect("attached");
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
    let attachment = note.attachment.clone().expect("attached");
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 400.0 / 300.0);
    assert_close(attachment.v, 1.5);
    assert_close(note.x, 400.0);
    assert_close(note.y, 300.0);

    let undo_before = tab.history.undo_len();
    assert!(attach_note(&mut tab, &note_id("note-2"), &loc_id("loc-b")));
    let note = find_note(&tab, "note-2");
    let attachment = note.attachment.clone().expect("attached");
    assert_eq!(attachment.location_id, loc_id("loc-b"));
    assert_close(attachment.u, -0.5);
    assert_close(attachment.v, 1.5);
    assert_close(note.x, 400.0);
    assert_close(note.y, 300.0);
    assert_eq!(tab.history.undo_len(), undo_before + 1);

    assert!(tab.undo());
    let note = find_note(&tab, "note-2");
    let attachment = note.attachment.clone().expect("attached");
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 400.0 / 300.0);
    assert_close(attachment.v, 1.5);
    assert_eq!(tab.history.undo_len(), undo_before);

    assert!(tab.redo());
    let note = find_note(&tab, "note-2");
    let attachment = note.attachment.clone().expect("attached");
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
    let attachment = note.attachment.clone().expect("attached");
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
    let attachment = note.attachment.clone().expect("attached");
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
    let attachment = note.attachment.clone().expect("attached");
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
    let attachment = note.attachment.clone().expect("attached");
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
    let attachment = note.attachment.clone().expect("attached");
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
    assert_close(moved.attachment.as_ref().expect("attached").u, 0.2);
    assert_close(moved.attachment.as_ref().expect("attached").v, 0.2);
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
    let attachment = note.attachment.clone().expect("attached");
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
    let attachment = note.attachment.clone().expect("attached");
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
    let attachment = note.attachment.clone().expect("attached");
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
    let attachment = note.attachment.clone().expect("attached");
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
    let attachment = find_note(&tab, "note-1")
        .attachment
        .clone()
        .expect("note must stay attached");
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
    let opened = tabs.open_project(project_a.clone(), assets_a, path_a.clone());
    assert_eq!(opened, TabId::new(3));
    assert_eq!(tabs.len(), 3);
    assert_eq!(tabs.active_id(), Some(opened));
    let tab = tabs.get(opened).expect("opened tab must exist");
    assert_eq!(tab.project, project_a);
    assert_eq!(tab.saved_snapshot.as_ref(), Some(&project_a));
    assert_eq!(tab.current_path, Some(path_a.clone()));
    assert!(!tab.dirty());
    assert_eq!(tab.save_state(), SaveState::Saved);
    assert!(tab.assets.contains_key(&AssetId::from("asset-a")));
    assert_eq!(tabs.find_by_path(&path_a), Some(opened));

    // Opening the same path again activates the existing tab and keeps its data.
    assert!(tabs.activate(t1));
    let mut other_project = project_a.clone();
    other_project.title = "Другой проект".to_owned();
    let again = tabs.open_project(other_project, AssetStore::default(), path_a.clone());
    assert_eq!(again, opened);
    assert_eq!(tabs.len(), 3);
    assert_eq!(tabs.active_id(), Some(opened));
    assert_eq!(tabs.get(opened).expect("existing tab").project, project_a);

    let path_b = PathBuf::from("atlas-b.gridmap");
    let opened_b = tabs.open_project(sample_project(), AssetStore::default(), path_b.clone());
    assert_eq!(opened_b, TabId::new(4));
    assert_eq!(tabs.len(), 4);
    assert_eq!(tabs.active_id(), Some(opened_b));
    assert_eq!(tabs.find_by_path(&path_b), Some(opened_b));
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
    assert_eq!(add_path(&mut tab, &pin0, &pin1), Err(PathError::Duplicate));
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

    assert!(set_path_duration(
        &mut tab,
        &path_id("way-1"),
        long_title.clone()
    ));
    assert_eq!(find_path(&tab, "way-1").duration, title);
    assert!(!set_path_duration(
        &mut tab,
        &path_id("way-1"),
        long_title.clone()
    ));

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
    assert!(update_inline_edit(&mut tab, long_title.clone()));
    assert_eq!(find_path(&tab, "way-1").duration, title);
    assert_eq!(tab.inline_edit.as_ref().expect("active").text, title);
    assert!(commit_inline_edit(&mut tab));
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

    // Source -> preview -> target creates the path and focuses its name inline.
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
    assert_eq!(tab.tool, Tool::Select);
    assert_eq!(tab.project.paths.len(), 2);
    let edit = tab.inline_edit.clone().expect("autofocus on path name");
    let InlineTarget::PathName(new_id) = edit.target.clone() else {
        panic!("expected PathName, got {:?}", edit.target);
    };
    assert_eq!(edit.original, "Новый путь");
    assert_eq!(tab.selection, Selection::Path(new_id.clone()));
    let created = find_path(&tab, new_id.as_str());
    assert_eq!(created.from, pin("pin-b"));
    assert_eq!(created.to, pin("pin-c"));
    assert_eq!(created.name, "Новый путь");
    assert_eq!(created.shape, PathShape::Curved);
    assert!(tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 2);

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
    let attachment = note.attachment.clone().expect("note stays attached");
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

    // Clicking the path label selects the path and exposes its waypoint markers.
    let labels = layout_path_labels(&tab.project);
    let label = labels
        .iter()
        .find(|label| label.path_id == way)
        .expect("label for way-1");
    let center = label.rect.center();
    canvas_click(
        &mut tab,
        &mut state,
        pos2(center[0], center[1]),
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
    let attachment = find_note(&tab, "note-1")
        .attachment
        .clone()
        .expect("note must be attached");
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
    let labels = layout_path_labels(&tab.project);
    let label = labels
        .iter()
        .find(|label| label.path_id == way)
        .expect("label for way-1");
    let center = label.rect.center();

    // Right-click on the path label selects the path and opens its menu.
    let outcome = handle_canvas_input(
        &mut tab,
        &mut state,
        canvas_viewport(),
        &CanvasInput::secondary_click(pos2(center[0], center[1]), SelectModifiers::NONE),
    );
    assert!(outcome.repaint);
    assert_eq!(tab.selection, Selection::Path(way.clone()));
    let menu = state.context_menu.clone().expect("path menu");
    assert_eq!(menu.highlighted, Some(0));

    // Down, Down reaches «Гибкая»; Enter applies the shape command and closes the menu.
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

    // Right-click on the free note opens its menu; four downs reach «Печать».
    let outcome = handle_canvas_input(
        &mut tab,
        &mut state,
        canvas_viewport(),
        &CanvasInput::secondary_click(pos2(450.0, 350.0), SelectModifiers::NONE),
    );
    assert!(outcome.repaint);
    assert_eq!(tab.selection, Selection::Note(note_id("note-2")));
    assert!(state.context_menu.is_some());
    for _ in 0..4 {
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
        &CanvasInput::double_click(pos2(500.0, 352.0), SelectModifiers::NONE),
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
        &CanvasInput::double_click(pos2(500.0, 352.0), SelectModifiers::NONE),
    );
    assert!(tab.inline_edit.is_some());
    let outcome = canvas_key(&mut tab, &mut state, egui::Key::Escape);
    assert_eq!(outcome, crate::canvas::input::InputOutcome::default());
    assert!(tab.inline_edit.is_some());
    let _ = cancel_inline_edit(&mut tab);
}
