//! Вкладка атласа: проект, ассеты, камера, история, выделение и состояние ввода.

use std::collections::HashSet;
use std::path::PathBuf;

use crate::assets::AssetStore;
use crate::geometry::Camera;
use crate::model::{AnchorId, PathId, Project, effective_path_hidden};
use crate::persistence::FileFormat;

use super::history::History;
use super::state::{
    BlockRef, DragSession, InlineEdit, RouteHighlight, SelectModifiers, Selection, TabId, Tool,
    block_exists, group_of_block,
};

/// Заголовок новой пустой вкладки.
pub const NEW_TAB_TITLE: &str = "Новый атлас";

/// Отображаемое имя проекта без названия.
pub const UNTITLED_PROJECT: &str = "Без названия";

/// Статус сохранности вкладки (как в макете).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SaveState {
    /// Проект ещё ни разу не сохранялся — «Черновик».
    Draft,
    /// Сохранённый проект изменён — «Есть изменения».
    Dirty,
    /// Текущее состояние совпадает с сохранённым — «Сохранено».
    Saved,
}

/// Открытая вкладка атласа.
#[derive(Debug)]
pub struct AtlasTab {
    /// Идентификатор вкладки (ключ текстурного кэша).
    pub tab_id: TabId,
    /// Единственное изменяемое доменное состояние вкладки.
    pub project: Project,
    /// Ассеты изображений вкладки (не входят в снимки истории).
    pub assets: AssetStore,
    /// Камера полотна (не входит в снимки истории).
    pub camera: Camera,
    /// Активный инструмент.
    pub tool: Tool,
    /// Текущее выделение.
    pub selection: Selection,
    /// История Undo/Redo.
    pub history: History,
    /// Активная сессия перетаскивания.
    pub drag: Option<DragSession>,
    /// Активное inline-редактирование текста.
    pub inline_edit: Option<InlineEdit>,
    /// Путь к файлу, из которого открыт или в который сохранён атлас.
    pub current_path: Option<PathBuf>,
    /// Формат файла, в котором вкладка сохраняется (JSON v1 или CBOR v2).
    pub format: FileFormat,
    /// Снимок проекта на момент последнего сохранения.
    pub saved_snapshot: Option<Project>,
    /// Подсветка путей выбранного маршрута (не входит в снимки истории).
    pub route_highlight: Option<RouteHighlight>,
}

impl AtlasTab {
    /// Создаёт новую пустую вкладку «Новый атлас».
    pub fn new(tab_id: TabId) -> Self {
        Self::with_project(tab_id, empty_project())
    }

    /// Создаёт вкладку с готовым проектом (демо, загруженный файл) и пустой историей.
    ///
    /// Формат по умолчанию — [`FileFormat::V2Cbor`]: новые атласы и демо
    /// сохраняются в CBOR v2. Для загруженного файла используйте
    /// [`AtlasTab::with_project_format`].
    pub fn with_project(tab_id: TabId, project: Project) -> Self {
        Self::with_project_format(tab_id, project, FileFormat::V2Cbor)
    }

    /// Создаёт вкладку с готовым проектом и явным форматом файла.
    ///
    /// Используется при загрузке `.gridmap` и восстановлении снимка: формат
    /// берётся из `LoadedProject::format`.
    pub fn with_project_format(tab_id: TabId, project: Project, format: FileFormat) -> Self {
        Self {
            tab_id,
            project,
            assets: AssetStore::default(),
            camera: Camera::default(),
            tool: Tool::Select,
            selection: Selection::None,
            history: History::new(),
            drag: None,
            inline_edit: None,
            current_path: None,
            format,
            saved_snapshot: None,
            route_highlight: None,
        }
    }

    /// Отображаемое имя вкладки: заголовок проекта или «Без названия».
    pub fn display_title(&self) -> &str {
        let title = self.project.title.trim();
        if title.is_empty() {
            UNTITLED_PROJECT
        } else {
            title
        }
    }

    /// Статус сохранности как в макете: черновик / есть изменения / сохранено.
    pub fn save_state(&self) -> SaveState {
        match &self.saved_snapshot {
            None => SaveState::Draft,
            Some(saved) if saved == &self.project => SaveState::Saved,
            Some(_) => SaveState::Dirty,
        }
    }

    /// Есть ли несохранённые изменения (включая ещё не сохранённый черновик).
    ///
    /// Для сохранённого проекта сравнивается `project` с `saved_snapshot`;
    /// для никогда не сохранённого — наличие записей истории или незафиксированных
    /// изменений открытой транзакции.
    pub fn dirty(&self) -> bool {
        match &self.saved_snapshot {
            Some(saved) => saved != &self.project,
            None => self.history.can_undo() || self.history.transaction_changed(&self.project),
        }
    }

    /// Помечает текущее состояние проекта сохранённым.
    pub fn mark_saved(&mut self) {
        self.saved_snapshot = Some(self.project.clone());
    }

    /// Помечает проект сохранённым в файл `path`.
    pub fn mark_saved_to(&mut self, path: PathBuf) {
        self.current_path = Some(path);
        self.mark_saved();
    }

    /// Помечает проект сохранённым в файл `path` в формате `format`.
    pub fn mark_saved_to_format(&mut self, path: PathBuf, format: FileFormat) {
        self.current_path = Some(path);
        self.format = format;
        self.mark_saved();
    }

    /// Отменяет последнее действие; возвращает `true`, если состояние изменилось.
    pub fn undo(&mut self) -> bool {
        if !self.history.undo(&mut self.project) {
            return false;
        }
        self.after_history_change();
        true
    }

    /// Повторяет отменённое действие; возвращает `true`, если состояние изменилось.
    pub fn redo(&mut self) -> bool {
        if !self.history.redo(&mut self.project) {
            return false;
        }
        self.after_history_change();
        true
    }

    /// Убирает из выделения ссылки на отсутствующие объекты; `Multi` из одного блока
    /// становится одиночным выделением, пустой `Multi` — `None`.
    pub fn normalize_selection(&mut self) {
        let project = &self.project;
        let next = match &self.selection {
            Selection::None => Selection::None,
            Selection::Location(id) => {
                if project.locations.iter().any(|l| &l.id == id) {
                    Selection::Location(id.clone())
                } else {
                    Selection::None
                }
            }
            Selection::Anchor(id) => {
                let exists = project
                    .locations
                    .iter()
                    .any(|l| l.anchors.iter().any(|a| &a.id == id));
                if exists {
                    Selection::Anchor(id.clone())
                } else {
                    Selection::None
                }
            }
            Selection::Path(id) => {
                if project.paths.iter().any(|p| &p.id == id) {
                    Selection::Path(id.clone())
                } else {
                    Selection::None
                }
            }
            Selection::Note(id) => {
                if project.notes.iter().any(|n| &n.id == id) {
                    Selection::Note(id.clone())
                } else {
                    Selection::None
                }
            }
            Selection::Group(id) => {
                if project.groups.iter().any(|g| &g.id == id) {
                    Selection::Group(id.clone())
                } else {
                    Selection::None
                }
            }
            Selection::Multi(blocks) => {
                let existing: Vec<BlockRef> = blocks
                    .iter()
                    .filter(|block| block_exists(project, block))
                    .cloned()
                    .collect();
                Selection::from_blocks(existing)
            }
        };
        self.selection = next;
    }

    /// Убирает из подсветки маршрута отсутствующие и эффективно скрытые пути.
    pub fn prune_route_highlight(&mut self) {
        let visible: HashSet<PathId> = self
            .project
            .paths
            .iter()
            .filter(|path| !effective_path_hidden(&self.project, path))
            .map(|path| path.id.clone())
            .collect();
        let Some(highlight) = &mut self.route_highlight else {
            return;
        };
        highlight.retain(|path_id| visible.contains(path_id));
        if highlight.is_empty() {
            self.route_highlight = None;
        }
    }

    /// Задаёт подсветку маршрута (пустой набор снимает подсветку).
    pub fn set_route_highlight(&mut self, path_ids: impl IntoIterator<Item = PathId>) {
        let highlight: RouteHighlight = path_ids.into_iter().collect();
        self.route_highlight = if highlight.is_empty() {
            None
        } else {
            Some(highlight)
        };
    }

    /// Снимает подсветку маршрута.
    pub fn clear_route_highlight(&mut self) {
        self.route_highlight = None;
    }

    /// Клик по блоку (локации или заметке).
    ///
    /// Участник группы выбирает группу; `Alt` выбирает отдельный блок.
    /// `Shift`/`Ctrl` добавляет или убирает отдельный блок в множественном выделении.
    /// Несуществующий блок игнорируется.
    pub fn click_block(&mut self, block: BlockRef, modifiers: SelectModifiers) {
        if !block_exists(&self.project, &block) {
            return;
        }
        if modifiers.additive() {
            let mut set: HashSet<BlockRef> = match &self.selection {
                Selection::Multi(existing) => existing.clone(),
                other => other.blocks(&self.project).into_iter().collect(),
            };
            if !set.remove(&block) {
                set.insert(block);
            }
            self.selection = Selection::from_blocks(set);
        } else if !modifiers.alt {
            match group_of_block(&self.project, &block) {
                Some(group_id) => self.selection = Selection::Group(group_id),
                None => self.selection = Selection::from_blocks([block]),
            }
        } else {
            self.selection = Selection::from_blocks([block]);
        }
    }

    /// Клик по точке привязки: якоря выбираются только по одному.
    pub fn click_anchor(&mut self, anchor_id: AnchorId) {
        let exists = self
            .project
            .locations
            .iter()
            .any(|l| l.anchors.iter().any(|a| a.id == anchor_id));
        if exists {
            self.selection = Selection::Anchor(anchor_id);
        }
    }

    /// Клик по пути: пути выбираются только по одному.
    pub fn click_path(&mut self, path_id: PathId) {
        if self.project.paths.iter().any(|p| p.id == path_id) {
            self.selection = Selection::Path(path_id);
        }
    }

    /// Снимает выделение.
    pub fn clear_selection(&mut self) {
        self.selection = Selection::None;
    }

    /// Задаёт выделение блоков (например, рамкой): несуществующие блоки игнорируются.
    /// При `additive` новое множество объединяется с уже выбранными блоками.
    pub fn select_blocks(&mut self, blocks: impl IntoIterator<Item = BlockRef>, additive: bool) {
        let mut set: HashSet<BlockRef> = if additive {
            match &self.selection {
                Selection::Multi(existing) => existing.clone(),
                other => other.blocks(&self.project).into_iter().collect(),
            }
        } else {
            HashSet::new()
        };
        for block in blocks {
            if block_exists(&self.project, &block) {
                set.insert(block);
            }
        }
        self.selection = Selection::from_blocks(set);
    }

    fn after_history_change(&mut self) {
        self.drag = None;
        self.inline_edit = None;
        self.normalize_selection();
        self.prune_route_highlight();
    }
}

fn empty_project() -> Project {
    Project {
        title: NEW_TAB_TITLE.to_owned(),
        locations: Vec::new(),
        paths: Vec::new(),
        notes: Vec::new(),
        groups: Vec::new(),
    }
}
