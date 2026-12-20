//! LRU-кэш полноразмерных текстур изображений локаций.
//!
//! Ключ — `(TabId, AssetId)`, бюджет — [`TEXTURE_CACHE_BUDGET_BYTES`] (256 МиБ)
//! по оценке `width * height * 4`. Декодирование data URL выполняется общим
//! пулом воркеров [`crate::assets::WorkerPool`] (задачи `Decode`, потоки
//! `min(available_parallelism, 4)`, один пул на кэш и все вкладки);
//! загрузка готовой текстуры в `egui` (`Context::load_texture`) происходит
//! только в главном потоке — в [`TextureCache::poll`] или [`TextureCache::insert`].
//!
//! Кэш хранит только `TextureHandle` и оценку размера, а не декодированные
//! RGBA-буферы: после загрузки в GPU буфер освобождается. Вытесненные и
//! удалённые текстуры освобождают ресурс `egui` через `Drop` у `TextureHandle`.
//!
//! Пока есть ожидающие декодирования, [`TextureCache::poll`] просит `egui`
//! перерисовать кадр через [`TEXTURE_POLL_INTERVAL`], чтобы заглушка сменилась
//! готовой текстурой без участия пользователя. Когда ожиданий нет, перерисовка
//! не запрашивается. Текстуры, вытесненные из-за нехватки бюджета, временно не
//! перезапрашиваются (см. [`TextureCache::is_budget_deferred`]), чтобы видимый
//! набор больше бюджета не запускал бесконечный цикл decode → upload → evict.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use egui::{ColorImage, Context, TextureHandle, TextureOptions};

use crate::assets::{DecodedImage, ImageAsset, JobToken, PipelineEvent, WorkerPool};
use crate::model::{AssetId, TabId};

/// Бюджет кэша текстур: 256 МиБ.
pub const TEXTURE_CACHE_BUDGET_BYTES: usize = 256 * 1024 * 1024;

/// Запас видимой области мира (px), в пределах которого локации считаются
/// видимыми и декодируются заранее.
pub const VISIBILITY_MARGIN_WORLD: f32 = 300.0;

/// Интервал, через который `egui` просят перерисовать кадр, пока есть
/// ожидающие декодирования текстуры. После завершения всех задач перерисовка
/// больше не запрашивается.
pub const TEXTURE_POLL_INTERVAL: Duration = Duration::from_millis(30);

/// Ключ текстуры: вкладка + ассет.
pub type TextureKey = (TabId, AssetId);

/// Оценка памяти, занимаемой декодированной текстурой: `width * height * 4`.
#[inline]
#[must_use]
pub const fn texture_byte_size(width: usize, height: usize) -> usize {
    width.saturating_mul(height).saturating_mul(4)
}

/// Запись LRU-кэша: текстура, оценка памяти и метки использования/видимости.
struct CacheEntry {
    texture: TextureHandle,
    bytes: usize,
    last_used: u64,
    /// Номер кадра, в котором текстура была видимой (`None` — не отмечалась).
    last_visible_frame: Option<u64>,
}

/// Ожидающее декодирования задание пула для ключа `(вкладка, ассет)`.
struct PendingDecode {
    /// Оценка размера будущей текстуры для бюджета.
    bytes: usize,
    /// Токен задачи в общем пуле (для сверки событий и отсева устаревших).
    token: Option<JobToken>,
    /// Запасной data URL (AVIF), если основное декодирование не удалось.
    fallback_data_url: Option<String>,
}

/// LRU-кэш текстур с бюджетом памяти и фоновым декодированием по видимости.
pub struct TextureCache {
    budget_bytes: usize,
    entries: HashMap<TextureKey, CacheEntry>,
    /// Ожидающие декодирования: ключ → задание пула и оценка размера.
    pending: HashMap<TextureKey, PendingDecode>,
    /// Ошибки декодирования: чтобы не перезапускать декодирование каждый кадр.
    failed: HashMap<TextureKey, String>,
    /// Ключи, отмеченные видимыми в текущем кадре (включая ещё не загруженные).
    visible_keys: HashSet<TextureKey>,
    /// Ключи, вытесненные из-за давления бюджета: не перезапрашиваются, пока
    /// видимый набор (кэш + ожидания + оценка ключа) не помещается в бюджет.
    budget_evicted: HashSet<TextureKey>,
    tick: u64,
    frame: u64,
    /// Общий пул воркеров Task 6; создаётся лениво при первом декодировании.
    pool: Option<WorkerPool>,
}

impl TextureCache {
    /// Создаёт кэш с бюджетом по умолчанию 256 МиБ.
    #[must_use]
    pub fn new() -> Self {
        Self::with_budget(TEXTURE_CACHE_BUDGET_BYTES)
    }

    /// Создаёт кэш с явным бюджетом в байтах (используется в тестах и для
    /// настройки политики памяти).
    #[must_use]
    pub fn with_budget(budget_bytes: usize) -> Self {
        Self {
            budget_bytes,
            entries: HashMap::new(),
            pending: HashMap::new(),
            failed: HashMap::new(),
            visible_keys: HashSet::new(),
            budget_evicted: HashSet::new(),
            tick: 0,
            frame: 0,
            pool: None,
        }
    }

    /// Текущий бюджет кэша в байтах.
    #[must_use]
    pub fn budget_bytes(&self) -> usize {
        self.budget_bytes
    }

    /// Суммарная оценка памяти закэшированных текстур (`width * height * 4`).
    #[must_use]
    pub fn used_bytes(&self) -> usize {
        self.entries.values().map(|entry| entry.bytes).sum()
    }

    /// Количество закэшированных текстур.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Пуст ли кэш.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Есть ли готовая текстура для пары `(вкладка, ассет)`.
    #[must_use]
    pub fn contains(&self, tab_id: TabId, asset_id: &crate::model::AssetId) -> bool {
        self.entries.contains_key(&(tab_id, asset_id.clone()))
    }

    /// Количество декодирований, ожидающих загрузки в главном потоке.
    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// Ждёт ли текстура `(вкладка, ассет)` фонового декодирования.
    #[must_use]
    pub fn is_pending(&self, tab_id: TabId, asset_id: &crate::model::AssetId) -> bool {
        self.pending.contains_key(&(tab_id, asset_id.clone()))
    }

    /// Текст последней ошибки декодирования для пары `(вкладка, ассет)`.
    #[must_use]
    pub fn failure(&self, tab_id: TabId, asset_id: &crate::model::AssetId) -> Option<&str> {
        self.failed
            .get(&(tab_id, asset_id.clone()))
            .map(String::as_str)
    }

    /// Был ли ключ вытеснен из-за нехватки бюджета и отложен ли он сейчас.
    ///
    /// Отложенная текстура не декодируется повторно, пока видимый набор не
    /// помещается в бюджет. Рендерер показывает для неё заглушку с пояснением;
    /// когда набор помещается (например, после панорамирования), [`Self::request`]
    /// снова запускает декодирование.
    #[must_use]
    pub fn is_budget_deferred(&self, tab_id: TabId, asset_id: &crate::model::AssetId) -> bool {
        self.budget_evicted.contains(&(tab_id, asset_id.clone()))
    }

    /// Начинает новый кадр: отмечает границу для приоритета видимых текстур.
    ///
    /// Вызывается рендерером один раз за кадр до [`TextureCache::request`] и
    /// [`TextureCache::poll`].
    pub fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        self.tick = self.tick.wrapping_add(1);
        self.visible_keys.clear();
    }

    /// Отмечает текстуру видимой в текущем кадре и обновляет её LRU-позицию.
    ///
    /// Видимые в текущем кадре текстуры вытесняются только после всех
    /// невидимых (и только если бюджет всё равно превышен). Отметка запоминается
    /// и для ещё декодируемой текстуры — она станет видимой сразу после загрузки.
    pub fn mark_visible(&mut self, tab_id: TabId, asset_id: &crate::model::AssetId) {
        let key = (tab_id, asset_id.clone());
        self.visible_keys.insert(key.clone());
        if let Some(entry) = self.entries.get_mut(&key) {
            self.tick = self.tick.wrapping_add(1);
            entry.last_used = self.tick;
            entry.last_visible_frame = Some(self.frame);
        }
    }

    /// Возвращает готовую текстуру, обновляя её LRU-позицию.
    #[must_use]
    pub fn get(
        &mut self,
        tab_id: TabId,
        asset_id: &crate::model::AssetId,
    ) -> Option<&TextureHandle> {
        let key = (tab_id, asset_id.clone());
        if let Some(entry) = self.entries.get_mut(&key) {
            self.tick = self.tick.wrapping_add(1);
            entry.last_used = self.tick;
            return Some(&entry.texture);
        }
        None
    }

    /// Возвращает готовую текстуру без обновления LRU-позиции.
    #[must_use]
    pub fn peek(&self, tab_id: TabId, asset_id: &crate::model::AssetId) -> Option<&TextureHandle> {
        self.entries
            .get(&(tab_id, asset_id.clone()))
            .map(|entry| &entry.texture)
    }

    /// Загружает готовое изображение в `egui` (только главный поток).
    ///
    /// Оценка памяти — `width * height * 4`. Если изображение само больше
    /// бюджета, оно не кэшируется и метод возвращает `None`. После вставки
    /// выполняется LRU-вытеснение до бюджета с приоритетом видимых текстур.
    pub fn insert(
        &mut self,
        ctx: &Context,
        tab_id: TabId,
        asset_id: crate::model::AssetId,
        image: ColorImage,
    ) -> Option<&TextureHandle> {
        let [width, height] = image.resolution();
        let bytes = texture_byte_size(width, height);
        let key = (tab_id, asset_id.clone());
        if width == 0 || height == 0 || bytes > self.budget_bytes {
            self.remove(tab_id, &asset_id);
            return None;
        }
        // Не допускаем debug-панику `Context::load_texture` на текстурах больше
        // предела стороны, сообщённого текущим контекстом egui.
        let max_side = ctx.input(|input| input.max_texture_side);
        if width > max_side || height > max_side {
            self.remove(tab_id, &asset_id);
            self.failed.insert(
                key,
                format!("изображение {width}×{height} превышает лимит текстуры {max_side} px"),
            );
            return None;
        }

        self.tick = self.tick.wrapping_add(1);
        let asset_name = asset_id.as_str();
        let texture = ctx.load_texture(
            format!("atlas:{tab_id:?}:{asset_name}"),
            image,
            TextureOptions::LINEAR,
        );
        let entry = CacheEntry {
            texture,
            bytes,
            last_used: self.tick,
            last_visible_frame: self.visible_keys.contains(&key).then_some(self.frame),
        };
        self.entries.insert(key.clone(), entry);
        self.pending.remove(&key);
        self.failed.remove(&key);
        self.budget_evicted.remove(&key);
        self.evict_to_budget();
        self.entries.get(&key).map(|entry| &entry.texture)
    }

    /// Загружает декодированное RGBA-изображение в `egui` (только главный поток).
    ///
    /// Буфер `decoded.rgba` освобождается сразу после создания `ColorImage` и
    /// не сохраняется в кэше. Возвращает `true`, если текстура загружена.
    pub fn insert_decoded(
        &mut self,
        ctx: &Context,
        tab_id: TabId,
        asset_id: crate::model::AssetId,
        decoded: DecodedImage,
    ) -> bool {
        let width = decoded.width as usize;
        let height = decoded.height as usize;
        let bytes = texture_byte_size(width, height);
        if width == 0 || height == 0 || decoded.rgba.len() != bytes {
            self.failed.insert(
                (tab_id, asset_id),
                "декодированное изображение имеет некорректный размер".to_owned(),
            );
            return false;
        }
        if bytes > self.budget_bytes {
            self.failed.insert(
                (tab_id, asset_id),
                "изображение превышает бюджет кэша текстур".to_owned(),
            );
            return false;
        }
        let image = ColorImage::from_rgba_unmultiplied([width, height], &decoded.rgba);
        drop(decoded);
        self.insert(ctx, tab_id, asset_id, image).is_some()
    }

    /// Запускает фоновое декодирование ассета, если текстуры ещё нет.
    ///
    /// Вызывается рендерером только для локаций, пересекающих видимую область
    /// с запасом [`VISIBILITY_MARGIN_WORLD`]. Для уже готовой текстуры лишь
    /// обновляет LRU/видимость; для ожидающей или упавшей — ничего не делает.
    /// Декодирование ставится задачей `Decode` в общий [`WorkerPool`]; загрузка
    /// в `egui` произойдёт в главном потоке при следующем [`TextureCache::poll`].
    /// Для одного ассета сначала пробуется `original_data_url`, а при ошибке
    /// декодирования — `avif_data_url` (если он отличается).
    ///
    /// Ключ, вытесненный из-за нехватки бюджета, повторно не декодируется,
    /// пока сумма видимых в текущем кадре текстур, видимых ожиданий и оценки
    /// размера этого ассета превышает бюджет. Если видимый набор уменьшился
    /// и помещается, декодирование запускается снова.
    pub fn request(&mut self, tab_id: TabId, asset_id: &crate::model::AssetId, asset: &ImageAsset) {
        let key = (tab_id, asset_id.clone());
        if self.entries.contains_key(&key) {
            self.mark_visible(tab_id, asset_id);
            return;
        }
        self.visible_keys.insert(key.clone());
        if self.pending.contains_key(&key) || self.failed.contains_key(&key) {
            return;
        }

        let asset_bytes = texture_byte_size(asset.width as usize, asset.height as usize);
        if asset_bytes > self.budget_bytes {
            self.failed
                .insert(key, "изображение превышает бюджет кэша текстур".to_owned());
            return;
        }
        if self.budget_evicted.contains(&key) {
            let visible_bytes = self
                .visible_cached_bytes()
                .saturating_add(self.visible_pending_bytes())
                .saturating_add(asset_bytes);
            if visible_bytes > self.budget_bytes {
                // Видимый набор не помещается в бюджет: не запускаем повторное
                // декодирование, иначе получим цикл decode → upload → evict.
                return;
            }
            self.budget_evicted.remove(&key);
        }

        let mut sources = Vec::with_capacity(2);
        if !asset.original_data_url.is_empty() {
            sources.push(asset.original_data_url.clone());
        }
        if let Some(avif) = &asset.avif_data_url
            && !avif.is_empty()
            && !sources.iter().any(|existing| existing == avif)
        {
            sources.push(avif.clone());
        }
        let mut sources_iter = sources.into_iter();
        let Some(primary) = sources_iter.next() else {
            self.failed
                .insert(key, "у изображения отсутствует data URL".to_owned());
            return;
        };
        let fallback_data_url = sources_iter.next();
        let token = self
            .ensure_pool()
            .enqueue_decode(tab_id, Some(asset_id.clone()), primary);
        self.pending.insert(
            key,
            PendingDecode {
                bytes: asset_bytes,
                token: Some(token),
                fallback_data_url,
            },
        );
    }

    /// Забирает готовые результаты фонового декодирования и загружает
    /// текстуры в `egui`. Вызывается только в главном потоке раз в кадр.
    ///
    /// Возвращает количество загруженных за этот вызов текстур. Результаты
    /// для закрытых вкладок или удалённых ключей игнорируются и освобождаются
    /// без загрузки в GPU.
    ///
    /// Пока после обработки остаются ожидающие декодирования текстуры,
    /// запрашивает у `egui` перерисовку через [`TEXTURE_POLL_INTERVAL`], чтобы
    /// кадр не «заснул» в reactive-режиме с заглушкой «Загрузка изображения…».
    /// Когда ожиданий нет, перерисовка не запрашивается.
    pub fn poll(&mut self, ctx: &Context) -> usize {
        let events = self
            .pool
            .as_ref()
            .map(WorkerPool::drain_events)
            .unwrap_or_default();
        let mut uploaded = 0;
        for event in events {
            match event {
                PipelineEvent::Decoded {
                    job,
                    asset_id: Some(asset_id),
                    image,
                    ..
                } => {
                    let key = (job.tab_id, asset_id);
                    let Some(pending) = self.pending.remove(&key) else {
                        // Результат устарел: вкладка закрыта, ключ удалён или
                        // уже загружен другим событием.
                        continue;
                    };
                    if pending.token != Some(job) {
                        // Событие старого поколения/запроса: возвращаем ожидание.
                        self.pending.insert(key, pending);
                        continue;
                    }
                    let decoded = Arc::unwrap_or_clone(image);
                    if self.insert_decoded(ctx, key.0, key.1, decoded) {
                        uploaded += 1;
                    }
                }
                PipelineEvent::DecodeFailed {
                    job,
                    asset_id: Some(asset_id),
                    error,
                } => {
                    let key = (job.tab_id, asset_id);
                    let Some(pending) = self.pending.remove(&key) else {
                        continue;
                    };
                    if pending.token != Some(job) {
                        self.pending.insert(key, pending);
                        continue;
                    }
                    if let Some(fallback) = pending.fallback_data_url
                        && let Some(pool) = self.pool.as_ref()
                    {
                        // Основной data URL не декодировался — пробуем AVIF-запас.
                        let token = pool.enqueue_decode(job.tab_id, Some(key.1.clone()), fallback);
                        self.pending.insert(
                            key,
                            PendingDecode {
                                bytes: pending.bytes,
                                token: Some(token),
                                fallback_data_url: None,
                            },
                        );
                        continue;
                    }
                    self.failed.insert(key, error);
                }
                // Пул выделен под декодирование текстур; прочие события
                // (Progress, AVIF-задачи) не относятся к кэшу и игнорируются.
                _ => {}
            }
        }
        if !self.pending.is_empty() {
            ctx.request_repaint_after(TEXTURE_POLL_INTERVAL);
        }
        uploaded
    }

    /// Удаляет текстуру и связанные состояния из кэша. Возвращает `true`,
    /// если готовая текстура была удалена.
    pub fn remove(&mut self, tab_id: TabId, asset_id: &crate::model::AssetId) -> bool {
        let key = (tab_id, asset_id.clone());
        self.pending.remove(&key);
        self.failed.remove(&key);
        self.visible_keys.remove(&key);
        self.budget_evicted.remove(&key);
        self.entries.remove(&key).is_some()
    }

    /// Удаляет все текстуры и ожидания указанной вкладки (при её закрытии).
    ///
    /// Отменяет задачи вкладки в общем пуле (`WorkerPool::cancel_tab`), поэтому
    /// поздние результаты декодирования закрытой вкладки игнорируются, а новые
    /// запросы этой вкладки (если она снова откроется) получат новое поколение
    /// автоматически при постановке задачи в пул.
    /// Возвращает количество удалённых готовых текстур.
    pub fn clear_tab(&mut self, tab_id: TabId) -> usize {
        if let Some(pool) = &self.pool {
            pool.cancel_tab(tab_id);
        }
        let before = self.entries.len();
        self.entries.retain(|key, _| key.0 != tab_id);
        self.pending.retain(|key, _| key.0 != tab_id);
        self.failed.retain(|key, _| key.0 != tab_id);
        self.visible_keys.retain(|key| key.0 != tab_id);
        self.budget_evicted.retain(|key| key.0 != tab_id);
        before - self.entries.len()
    }

    /// Полностью очищает кэш (все вкладки, ожидания и ошибки).
    pub fn clear(&mut self) {
        if let Some(pool) = &self.pool {
            let tabs: HashSet<TabId> = self.pending.keys().map(|(tab_id, _)| *tab_id).collect();
            for tab in tabs {
                pool.cancel_tab(tab);
            }
        }
        self.entries.clear();
        self.pending.clear();
        self.failed.clear();
        self.visible_keys.clear();
        self.budget_evicted.clear();
    }

    /// Суммарная оценка текстур, отмеченных видимыми в текущем кадре.
    fn visible_cached_bytes(&self) -> usize {
        self.entries
            .values()
            .filter(|entry| entry.last_visible_frame == Some(self.frame))
            .map(|entry| entry.bytes)
            .sum()
    }

    /// Суммарная оценка видимых текстур, ещё ожидающих декодирования.
    fn visible_pending_bytes(&self) -> usize {
        self.pending
            .iter()
            .filter(|(key, _)| self.visible_keys.contains(*key))
            .map(|(_, pending)| pending.bytes)
            .sum()
    }

    /// Вытесняет записи по LRU, пока оценка памяти превышает бюджет.
    ///
    /// Сначала вытесняются текстуры, не отмеченные видимыми в текущем кадре
    /// (от самых давно использованных). Если бюджет всё ещё превышен, то же
    /// правило применяется к видимым текстурам. Вытесненный ключ помечается
    /// как отложенный по бюджету, чтобы не перезапускать цикл декодирования,
    /// пока видимый набор не помещается в бюджет.
    fn evict_to_budget(&mut self) {
        while self.used_bytes() > self.budget_bytes && !self.entries.is_empty() {
            let victim = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| {
                    (
                        entry.last_visible_frame == Some(self.frame),
                        entry.last_used,
                    )
                })
                .map(|(key, _)| key)
                .cloned();
            let Some(key) = victim else {
                break;
            };
            if self.entries.remove(&key).is_some() {
                self.budget_evicted.insert(key);
            }
        }
    }

    /// Лениво создаёт общий пул воркеров Task 6 при первом декодировании.
    fn ensure_pool(&mut self) -> &WorkerPool {
        self.pool.get_or_insert_with(WorkerPool::new)
    }
}

impl Default for TextureCache {
    fn default() -> Self {
        Self::new()
    }
}
