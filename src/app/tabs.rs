//! Управление вкладками открытых атласов: создание, открытие, переключение и закрытие.

use std::path::{Path, PathBuf};

use crate::assets::AssetStore;
use crate::model::Project;
use crate::persistence::FileFormat;

use super::state::{ConfirmAction, ConfirmDialog, TabId};
use super::tab::AtlasTab;

/// Набор открытых вкладок, активная вкладка и генератор `TabId`.
#[derive(Debug)]
pub struct TabSet {
    tabs: Vec<AtlasTab>,
    active: usize,
    next_id: u64,
}

impl Default for TabSet {
    fn default() -> Self {
        Self::new()
    }
}

/// Результат попытки закрыть вкладку.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseTabOutcome {
    /// Вкладка была без несохранённых изменений и закрыта.
    Closed,
    /// Вкладка грязная: её нужно закрыть после подтверждения; возвращён диалог.
    NeedsConfirmation(ConfirmDialog),
    /// Вкладка с таким `TabId` не найдена.
    NotFound,
}

impl TabSet {
    /// Создаёт пустой набор вкладок (без единой вкладки).
    pub fn new() -> Self {
        Self {
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
        }
    }

    /// Количество открытых вкладок.
    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    /// Нет ни одной открытой вкладки.
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    /// Все открытые вкладки в порядке полосы вкладок.
    pub fn tabs(&self) -> &[AtlasTab] {
        &self.tabs
    }

    /// Индекс активной вкладки, если вкладки есть.
    pub fn active_index(&self) -> Option<usize> {
        if self.tabs.is_empty() {
            None
        } else {
            Some(self.active)
        }
    }

    /// Активная вкладка.
    pub fn active(&self) -> Option<&AtlasTab> {
        self.tabs.get(self.active)
    }

    /// Активная вкладка для изменения.
    pub fn active_mut(&mut self) -> Option<&mut AtlasTab> {
        self.tabs.get_mut(self.active)
    }

    /// Идентификатор активной вкладки.
    pub fn active_id(&self) -> Option<TabId> {
        self.active().map(|tab| tab.tab_id)
    }

    /// Вкладка по `TabId`.
    pub fn get(&self, tab_id: TabId) -> Option<&AtlasTab> {
        self.tabs.iter().find(|tab| tab.tab_id == tab_id)
    }

    /// Вкладка по `TabId` для изменения.
    pub fn get_mut(&mut self, tab_id: TabId) -> Option<&mut AtlasTab> {
        self.tabs.iter_mut().find(|tab| tab.tab_id == tab_id)
    }

    /// Индекс вкладки по `TabId`.
    pub fn index_of(&self, tab_id: TabId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.tab_id == tab_id)
    }

    /// Создаёт новую пустую вкладку «Новый атлас» и делает её активной.
    pub fn new_tab(&mut self) -> TabId {
        let tab_id = self.next_tab_id();
        self.tabs.push(AtlasTab::new(tab_id));
        self.active = self.tabs.len() - 1;
        tab_id
    }

    /// Ищет вкладку, уже открытую из файла `path`.
    ///
    /// Идентичность файла определяется через
    /// [`super::files::paths_refer_to_same_file`]: учитываются канонизация
    /// существующего файла или родительской папки (`dir\.\atlas.gridmap`) и
    /// регистронезависимое сравнение путей на Windows. Это единое правило для
    /// всех вызывающих, включая [`TabSet::open_project`] и
    /// [`super::files::find_open_tab`].
    pub fn find_by_path(&self, path: &Path) -> Option<TabId> {
        self.tabs
            .iter()
            .find(|tab| {
                tab.current_path
                    .as_deref()
                    .is_some_and(|open| super::files::paths_refer_to_same_file(open, path))
            })
            .map(|tab| tab.tab_id)
    }

    /// Открывает проект из файла.
    ///
    /// Если вкладка с тем же `current_path` уже открыта, она активируется и
    /// возвращается её `TabId` (новые данные не добавляются, формат уже открытой
    /// вкладки не меняется). Иначе добавляется новая вкладка с форматом `format`
    /// (из `LoadedProject::format`) и `saved_snapshot = Some(project)` — она не
    /// считается грязной — и становится активной.
    pub fn open_project(
        &mut self,
        project: Project,
        assets: AssetStore,
        current_path: PathBuf,
        format: FileFormat,
    ) -> TabId {
        if let Some(existing) = self.find_by_path(&current_path) {
            self.activate(existing);
            return existing;
        }
        let tab_id = self.next_tab_id();
        let mut tab = AtlasTab::with_project_format(tab_id, project, format);
        tab.assets = assets;
        tab.current_path = Some(current_path);
        tab.saved_snapshot = Some(tab.project.clone());
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        tab_id
    }

    /// Делает вкладку активной по `TabId`.
    pub fn activate(&mut self, tab_id: TabId) -> bool {
        match self.index_of(tab_id) {
            Some(index) => {
                self.active = index;
                true
            }
            None => false,
        }
    }

    /// Делает вкладку активной по индексу в полосе вкладок.
    pub fn activate_index(&mut self, index: usize) -> bool {
        if index < self.tabs.len() {
            self.active = index;
            true
        } else {
            false
        }
    }

    /// Закрывает вкладку, если она без несохранённых изменений.
    ///
    /// Грязную вкладку не закрывает и возвращает диалог подтверждения
    /// (`CloseTabOutcome::NeedsConfirmation`). Для закрытия после подтверждения
    /// используйте [`TabSet::force_close_tab`].
    pub fn close_tab(&mut self, tab_id: TabId) -> CloseTabOutcome {
        let Some(index) = self.index_of(tab_id) else {
            return CloseTabOutcome::NotFound;
        };
        let tab = &self.tabs[index];
        if tab.dirty() {
            let title = tab.display_title().to_owned();
            let dialog = ConfirmDialog {
                title: format!("Закрыть вкладку «{title}»?"),
                message: format!("«{title}»: несохранённые изменения будут потеряны."),
                save_label: Some("Сохранить…".to_owned()),
                confirm_label: "Закрыть без сохранения".to_owned(),
                cancel_label: "Отмена".to_owned(),
                action: ConfirmAction::CloseTab(tab_id),
            };
            return CloseTabOutcome::NeedsConfirmation(dialog);
        }
        self.remove_tab(index);
        CloseTabOutcome::Closed
    }

    /// Закрывает вкладку без проверки несохранённых изменений (после подтверждения).
    /// Возвращает `false`, если вкладки с таким `TabId` нет.
    pub fn force_close_tab(&mut self, tab_id: TabId) -> bool {
        let Some(index) = self.index_of(tab_id) else {
            return false;
        };
        self.remove_tab(index);
        true
    }

    /// Грязные вкладки в порядке для окна подтверждения: активная — первой,
    /// остальные — в порядке полосы вкладок.
    pub fn dirty_tabs(&self) -> Vec<&AtlasTab> {
        let active_id = self.active_id();
        let mut dirty = Vec::new();
        if let Some(active) = self.active()
            && active.dirty()
        {
            dirty.push(active);
        }
        for tab in &self.tabs {
            if Some(tab.tab_id) != active_id && tab.dirty() {
                dirty.push(tab);
            }
        }
        dirty
    }

    /// Идентификаторы грязных вкладок в порядке [`TabSet::dirty_tabs`].
    pub fn dirty_tab_ids(&self) -> Vec<TabId> {
        let mut ids = Vec::new();
        for tab in self.dirty_tabs() {
            ids.push(tab.tab_id);
        }
        ids
    }

    /// Заголовки грязных вкладок в порядке [`TabSet::dirty_tabs`].
    pub fn dirty_titles(&self) -> Vec<String> {
        let mut titles = Vec::new();
        for tab in self.dirty_tabs() {
            titles.push(tab.display_title().to_owned());
        }
        titles
    }

    /// Диалог подтверждения закрытия окна; `None`, если грязных вкладок нет.
    ///
    /// В сообщении перечислены заголовки грязных вкладок (активная — первой);
    /// действие `ConfirmAction::CloseWindow` хранит их список для кнопок
    /// «Сохранить активную…», «Закрыть без сохранения», «Отмена».
    pub fn request_close_window(&self) -> Option<ConfirmDialog> {
        let titles = self.dirty_titles();
        if titles.is_empty() {
            return None;
        }
        let mut message = String::from("Не сохранены изменения во вкладках:");
        for title in &titles {
            message.push_str("\n• «");
            message.push_str(title);
            message.push('»');
        }
        message.push_str("\n\nСохранить активную или закрыть без сохранения?");
        Some(ConfirmDialog {
            title: "Закрыть окно с несохранёнными изменениями?".to_owned(),
            message,
            save_label: Some("Сохранить активную…".to_owned()),
            confirm_label: "Закрыть без сохранения".to_owned(),
            cancel_label: "Отмена".to_owned(),
            action: ConfirmAction::CloseWindow {
                dirty_titles: titles,
            },
        })
    }

    fn next_tab_id(&mut self) -> TabId {
        let tab_id = TabId(self.next_id);
        self.next_id += 1;
        tab_id
    }

    fn remove_tab(&mut self, index: usize) {
        self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.active = 0;
        } else if index < self.active {
            self.active -= 1;
        } else if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        }
    }
}
