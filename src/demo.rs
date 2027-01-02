//! Демо-проект «Земли Семи Ветров» из встроенных SVG-иллюстраций.
//!
//! Встроенный демо-состав: три локации (`loc-pass`, `loc-harbor`, `loc-observatory`),
//! шесть точек привязки, три пути с `travel_hours` 72/48/8 и разными
//! формами/прохождением, две заметки (одна прикреплена к локации) и группа
//! «Северный путь». SVG встраиваются в бинарник через `include_str!` и не требуют
//! внешних файлов или сети.

use std::sync::OnceLock;

use crate::app::{AtlasTab, TabId};
use crate::assets::{AssetStore, asset_id_for_bytes, encode_data_url, insert_image_from_bytes};
use crate::geometry::Camera;
use crate::model::{
    Anchor, AnchorId, DEFAULT_BLOCK_Z, DEFAULT_PATH_Z, Group, GroupColor, GroupId, Location,
    LocationId, NOTE_DEFAULT_WIDTH, Note, NoteAttachment, NoteId, NoteTone, Path, PathId, PathKind,
    PathRouting, PathShape, Project, Viewport,
};

/// Заголовок демо-атласа.
pub const DEMO_TITLE: &str = "Земли Семи Ветров";

/// Идентификатор локации «Старый перевал».
pub const DEMO_PASS_ID: &str = "loc-pass";
/// Идентификатор локации «Северная гавань».
pub const DEMO_HARBOR_ID: &str = "loc-harbor";
/// Идентификатор локации «Обсерватория».
pub const DEMO_OBSERVATORY_ID: &str = "loc-observatory";

/// Идентификатор пути «Соляной тракт» (72 ч, `Curved`/`Over`).
pub const DEMO_SALT_ROAD_ID: &str = "way-salt";
/// Идентификатор пути «Тропа контрабандистов» (48 ч, `Flex`/`Over`).
pub const DEMO_SMUGGLERS_TRAIL_ID: &str = "way-smugglers";
/// Идентификатор пути «Забытая тропа» (8 ч, `Angular`/`Around`).
pub const DEMO_FORGOTTEN_TRAIL_ID: &str = "way-forgotten";

/// Идентификатор группы «Северный путь».
pub const DEMO_GROUP_ID: &str = "grp-north";
/// Название демо-группы.
pub const DEMO_GROUP_NAME: &str = "Северный путь";

/// Идентификатор заметки «Слух из таверны» (прикреплена к перевалу).
pub const DEMO_RUMOR_NOTE_ID: &str = "note-rumor";
/// Идентификатор заметки «Тайна обсерватории» (свободная).
pub const DEMO_SECRET_NOTE_ID: &str = "note-secret";

/// SVG-иллюстрация «Старый перевал» (760×540).
pub const OLD_PASS_SVG: &str = include_str!("../assets/demo/old_pass.svg");
/// SVG-иллюстрация «Северная гавань» (620×780).
pub const NORTHERN_HARBOR_SVG: &str = include_str!("../assets/demo/northern_harbor.svg");
/// SVG-иллюстрация «Обсерватория» (720×560).
pub const OBSERVATORY_SVG: &str = include_str!("../assets/demo/observatory.svg");

/// Медиатип встроенных SVG в data URL.
const SVG_MEDIA_TYPE: &str = "image/svg+xml";

/// Кэш декодированных демо-ассетов: три SVG декодируются один раз на процесс.
static DEMO_ASSETS: OnceLock<AssetStore> = OnceLock::new();

fn anchor(id: &str, name: &str, u: f32, v: f32) -> Anchor {
    Anchor {
        id: AnchorId::from(id),
        name: name.to_owned(),
        u,
        v,
        size: None,
    }
}

/// Демо-проект «Земли Семи Ветров».
///
/// Состав: 3 локации, 6 точек привязки, 3 пути (`travel_hours` 72/48/8; формы
/// `Curved`/`Flex`/`Angular`, прохождение `Over`/`Over`/`Around`), 2 заметки
/// (пергамент прикреплён к «Старому перевалу», ночная — свободна) и группа
/// «Северный путь» (золотая: локация `loc-pass` и заметка `note-rumor`).
pub fn demo_project() -> Project {
    let pass_image = asset_id_for_bytes(OLD_PASS_SVG.as_bytes());
    let harbor_image = asset_id_for_bytes(NORTHERN_HARBOR_SVG.as_bytes());
    let observatory_image = asset_id_for_bytes(OBSERVATORY_SVG.as_bytes());
    let group_id = GroupId::from(DEMO_GROUP_ID);

    let pass_aspect = 760.0 / 540.0;
    let pass_width = 372.0;
    let pass_height = pass_width / pass_aspect;
    let rumor_x = -604.0;
    let rumor_y = 96.0;
    let rumor_u = (rumor_x - (-600.0)) / pass_width;
    let rumor_v = (rumor_y - (-250.0)) / pass_height;

    Project {
        title: DEMO_TITLE.to_owned(),
        locations: vec![
            Location {
                id: LocationId::from(DEMO_PASS_ID),
                title: "Старый перевал".to_owned(),
                description: "Горный тракт и застава на границе королевства.".to_owned(),
                image: pass_image,
                x: -600.0,
                y: -250.0,
                width: pass_width,
                aspect: pass_aspect,
                anchors: vec![
                    anchor("pin-pass-north", "Северные ворота", 0.84, 0.30),
                    anchor("pin-pass-view", "Смотровая площадка", 0.64, 0.80),
                ],
                z_index: DEFAULT_BLOCK_Z,
                group_id: Some(group_id.clone()),
                hidden: false,
                locked: false,
            },
            Location {
                id: LocationId::from(DEMO_HARBOR_ID),
                title: "Северная гавань".to_owned(),
                description: "Вольный порт, где начинаются все слухи.".to_owned(),
                image: harbor_image,
                x: 120.0,
                y: -300.0,
                width: 318.0,
                aspect: 620.0 / 780.0,
                anchors: vec![
                    anchor("pin-harbor-pier", "Причал", 0.35, 0.398),
                    anchor("pin-harbor-market", "Рыночная площадь", 0.73, 0.55),
                ],
                z_index: DEFAULT_BLOCK_Z,
                group_id: None,
                hidden: false,
                locked: false,
            },
            Location {
                id: LocationId::from(DEMO_OBSERVATORY_ID),
                title: "Обсерватория".to_owned(),
                description: "Башня астронома-отступника над туманными холмами.".to_owned(),
                image: observatory_image,
                x: -180.0,
                y: 230.0,
                width: 360.0,
                aspect: 720.0 / 560.0,
                anchors: vec![
                    anchor("pin-obs-entry", "Вход в башню", 0.30, 0.76),
                    anchor("pin-obs-garden", "Сад камней", 0.77, 0.73),
                ],
                z_index: DEFAULT_BLOCK_Z,
                group_id: None,
                hidden: false,
                locked: false,
            },
        ],
        paths: vec![
            Path {
                id: PathId::from(DEMO_SALT_ROAD_ID),
                from: AnchorId::from("pin-pass-north"),
                to: AnchorId::from("pin-harbor-market"),
                name: "Соляной тракт".to_owned(),
                duration: "3 дня".to_owned(),
                travel_hours: 72.0,
                kind: PathKind::Road,
                shape: PathShape::Curved,
                routing: PathRouting::Over,
                bidirectional: false,
                bend: -0.2,
                waypoints: Vec::new(),
                description: "Караванная дорога вдоль северных ворот. На заставе берут пошлину — 5 золотых с повозки.".to_owned(),
                z_index: DEFAULT_PATH_Z,
                hidden: false,
                locked: false,
            },
            Path {
                id: PathId::from(DEMO_SMUGGLERS_TRAIL_ID),
                from: AnchorId::from("pin-pass-view"),
                to: AnchorId::from("pin-obs-entry"),
                name: "Тропа контрабандистов".to_owned(),
                duration: "2 дня".to_owned(),
                travel_hours: 48.0,
                kind: PathKind::Trail,
                shape: PathShape::Flex,
                routing: PathRouting::Over,
                bidirectional: false,
                bend: 0.16,
                waypoints: Vec::new(),
                description: "Ночной спуск по скалам. Без проводника легко сбиться с пути.".to_owned(),
                z_index: DEFAULT_PATH_Z,
                hidden: false,
                locked: false,
            },
            Path {
                id: PathId::from(DEMO_FORGOTTEN_TRAIL_ID),
                from: AnchorId::from("pin-harbor-pier"),
                to: AnchorId::from("pin-obs-garden"),
                name: "Забытая тропа".to_owned(),
                duration: "1 ночь".to_owned(),
                travel_hours: 8.0,
                kind: PathKind::Secret,
                shape: PathShape::Angular,
                routing: PathRouting::Around,
                bidirectional: false,
                bend: 0.5,
                waypoints: Vec::new(),
                description: "Видна только при свете луны. Астроном ждёт гостей к полнолунию.".to_owned(),
                z_index: DEFAULT_PATH_Z,
                hidden: false,
                locked: false,
            },
        ],
        notes: vec![
            Note {
                id: NoteId::from(DEMO_RUMOR_NOTE_ID),
                x: rumor_x,
                y: rumor_y,
                width: NOTE_DEFAULT_WIDTH,
                height: None,
                tone: NoteTone::Parchment,
                title: "Слух из таверны".to_owned(),
                text: "На перевале снова видели огни. Старый тракт перекрыт до рассвета — караван задержится на два дня.".to_owned(),
                z_index: DEFAULT_BLOCK_Z,
                group_id: Some(group_id.clone()),
                attachment: Some(NoteAttachment::Location {
                    location_id: LocationId::from(DEMO_PASS_ID),
                    u: rumor_u,
                    v: rumor_v,
                }),
                hidden: false,
                locked: false,
            },
            Note {
                id: NoteId::from(DEMO_SECRET_NOTE_ID),
                x: 224.0,
                y: 188.0,
                width: NOTE_DEFAULT_WIDTH,
                height: None,
                tone: NoteTone::Ink,
                title: "Тайна обсерватории".to_owned(),
                text: "Астроном не отвечает на письма. В гавани его ждут к полнолунию — и платят золотом.".to_owned(),
                z_index: DEFAULT_BLOCK_Z,
                group_id: None,
                attachment: None,
                hidden: false,
                locked: false,
            },
        ],
        groups: vec![Group {
            id: group_id,
            name: DEMO_GROUP_NAME.to_owned(),
            color: GroupColor::Gold,
            parent_id: None,
            hidden: false,
            locked: false,
        }],
    }
}

/// Хранилище ассетов демо-проекта: три встроенных SVG, декодированные `resvg`.
///
/// Ключи совпадают с `Location.image` из [`demo_project`]. Ассеты имеют статус
/// `Pending` (AVIF ещё не кодировался), поэтому сохраняются как исходные SVG data URL.
/// Декодирование выполняется один раз на процесс (кэш в `OnceLock`), каждый вызов
/// возвращает клон хранилища; `Arc` превью внутри разделяются между клонами.
pub fn demo_assets() -> AssetStore {
    DEMO_ASSETS
        .get_or_init(|| {
            let mut store = AssetStore::default();
            for svg in [OLD_PASS_SVG, NORTHERN_HARBOR_SVG, OBSERVATORY_SVG] {
                let data_url = encode_data_url(SVG_MEDIA_TYPE, svg.as_bytes());
                insert_image_from_bytes(&mut store, &data_url, svg.as_bytes())
                    .expect("встроенный демо-SVG должен декодироваться");
            }
            store
        })
        .clone()
}

/// Сохранённый viewport демо-атласа из макета/примера `.gridmap`.
pub fn demo_viewport() -> Viewport {
    Viewport {
        x: 644.97,
        y: 290.48,
        zoom: 0.8159,
    }
}

/// Готовая вкладка демо-атласа: проект, ассеты и камера из [`demo_viewport`].
///
/// App может дополнительно вызвать `Camera::fit_view`, если окно сильно
/// отличается от 1440×900.
pub fn demo_tab(tab_id: TabId) -> AtlasTab {
    let mut tab = AtlasTab::with_project(tab_id, demo_project());
    tab.assets = demo_assets();
    tab.camera = Camera::from_viewport(&demo_viewport());
    tab
}

#[cfg(test)]
mod tests;
