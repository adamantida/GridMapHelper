//! История изменений проекта: снимки `Project`, лимит и транзакции.

use crate::model::Project;

/// Максимальное число снимков в стеке отмены.
pub const HISTORY_LIMIT: usize = 80;

/// История Undo/Redo со снимками `Project`.
///
/// Снимок — состояние проекта до завершённой операции. Перетаскивание, ресайз и
/// ввод текста оформляются транзакцией: один снимок на pointer down → pointer up
/// или фокус → коммит. `AssetStore`, камера, выделение и подсветка маршрута в
/// снимки не входят.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct History {
    undo: Vec<Project>,
    redo: Vec<Project>,
    transaction: Option<Project>,
}

impl History {
    /// Создаёт пустую историю с лимитом [`HISTORY_LIMIT`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Есть ли что отменить.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Есть ли что повторить.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Число снимков в стеке отмены.
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Число снимков в стеке повтора.
    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    /// Открыта ли транзакция.
    pub fn in_transaction(&self) -> bool {
        self.transaction.is_some()
    }

    /// Снимок проекта на начало открытой транзакции.
    pub fn transaction_snapshot(&self) -> Option<&Project> {
        self.transaction.as_ref()
    }

    /// Есть ли в открытой транзакции изменения относительно её начала.
    pub fn transaction_changed(&self, current: &Project) -> bool {
        self.transaction
            .as_ref()
            .is_some_and(|before| before != current)
    }

    /// Записывает одну завершённую операцию: снимок `before`, если проект изменился.
    ///
    /// Если открыта транзакция, отдельная запись не создаётся: изменения войдут
    /// в её снимок при коммите. Возвращает `true`, если проект отличается от `before`.
    pub fn record(&mut self, before: Project, after: &Project) -> bool {
        if before == *after {
            return false;
        }
        if self.transaction.is_some() {
            return true;
        }
        self.push_undo(before);
        self.redo.clear();
        true
    }

    /// Начинает транзакцию, запоминая текущее состояние проекта.
    ///
    /// Повторный вызов при уже открытой транзакции не перезаписывает исходный снимок.
    pub fn begin_transaction(&mut self, current: &Project) {
        if self.transaction.is_none() {
            self.transaction = Some(current.clone());
        }
    }

    /// Завершает транзакцию: при изменении проекта добавляет один снимок в undo.
    /// Возвращает `true`, если запись истории создана.
    pub fn commit_transaction(&mut self, current: &Project) -> bool {
        let Some(before) = self.transaction.take() else {
            return false;
        };
        self.record(before, current)
    }

    /// Отменяет транзакцию, восстанавливая проект на момент её начала.
    /// Возвращает `true`, если проект был изменён и восстановлен.
    pub fn cancel_transaction(&mut self, project: &mut Project) -> bool {
        let Some(before) = self.transaction.take() else {
            return false;
        };
        let changed = *project != before;
        *project = before;
        changed
    }

    /// Отменяет последнюю операцию, перенося текущее состояние в стек повтора.
    /// Во время открытой транзакции возвращает `false`.
    pub fn undo(&mut self, current: &mut Project) -> bool {
        if self.transaction.is_some() {
            return false;
        }
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        let redo_snapshot = std::mem::replace(current, previous);
        self.redo.push(redo_snapshot);
        true
    }

    /// Повторяет отменённую операцию.
    /// Во время открытой транзакции возвращает `false`.
    pub fn redo(&mut self, current: &mut Project) -> bool {
        if self.transaction.is_some() {
            return false;
        }
        let Some(next) = self.redo.pop() else {
            return false;
        };
        let undo_snapshot = std::mem::replace(current, next);
        self.undo.push(undo_snapshot);
        true
    }

    /// Очищает историю и открытую транзакцию (новая или заново открытая вкладка).
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.transaction = None;
    }

    fn push_undo(&mut self, snapshot: Project) {
        self.undo.push(snapshot);
        if self.undo.len() > HISTORY_LIMIT {
            let overflow = self.undo.len() - HISTORY_LIMIT;
            self.undo.drain(0..overflow);
        }
    }
}
