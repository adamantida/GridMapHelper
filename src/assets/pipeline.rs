//! Фоновый пул воркеров для декодирования и AVIF-кодирования ассетов.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::model::{AssetId, TabId};

use super::avif::encode_avif;
use super::decode::decode_image;
use super::{AssetStatus, AssetStore, DecodedImage, decode_data_url, encode_data_url};

/// Максимальная сторона превью ассета в пикселях.
pub const THUMBNAIL_MAX_SIDE: u32 = 160;

/// Максимальное число потоков пула по умолчанию.
pub const WORKER_THREAD_LIMIT: usize = 4;

/// Сколько `WorkerPool::drop` ждёт завершения потоков, прежде чем детачить оставшиеся.
const WORKER_SHUTDOWN_GRACE: Duration = Duration::from_millis(250);

/// Токен задачи: номер задачи, вкладка и поколение её очереди.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct JobToken {
    pub job_id: u64,
    pub tab_id: TabId,
    pub generation: u64,
}

/// Событие, которое пул отправляет основному потоку.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineEvent {
    /// Завершена очередная задача вкладки в текущем поколении: `completed` из `total`.
    Progress {
        tab_id: TabId,
        generation: u64,
        completed: usize,
        total: usize,
    },
    /// Успешное фоновое декодирование изображения (для кэша текстур или превью).
    Decoded {
        job: JobToken,
        asset_id: Option<AssetId>,
        image: Arc<DecodedImage>,
        thumbnail: Arc<DecodedImage>,
    },
    /// Ошибка фонового декодирования.
    DecodeFailed {
        job: JobToken,
        asset_id: Option<AssetId>,
        error: String,
    },
    /// Успешное AVIF-кодирование: готовый data URL и превью для `AssetStore`.
    AvifEncoded {
        job: JobToken,
        asset_id: AssetId,
        avif_data_url: String,
        thumbnail: Arc<DecodedImage>,
    },
    /// Ошибка AVIF-кодирования: ассет переходит в `Failed`, сохраняется исходник.
    AvifFailed {
        job: JobToken,
        asset_id: AssetId,
        error: String,
    },
}

impl PipelineEvent {
    /// Токен задачи для событий результата; `None` для `Progress`.
    pub fn job(&self) -> Option<JobToken> {
        match self {
            Self::Progress { .. } => None,
            Self::Decoded { job, .. }
            | Self::DecodeFailed { job, .. }
            | Self::AvifEncoded { job, .. }
            | Self::AvifFailed { job, .. } => Some(*job),
        }
    }

    /// Текст ошибки для событий `DecodeFailed` и `AvifFailed`.
    pub fn warning(&self) -> Option<&str> {
        match self {
            Self::DecodeFailed { error, .. } | Self::AvifFailed { error, .. } => Some(error),
            _ => None,
        }
    }
}

/// Итог применения события к `AssetStore`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyOutcome {
    /// Событие применено к хранилищу.
    Applied,
    /// Поколение вкладки устарело: событие проигнорировано.
    Stale,
    /// Событие не изменило хранилище.
    Ignored,
}

enum Job {
    Decode {
        asset_id: Option<AssetId>,
        data_url: String,
    },
    EncodeAvif {
        asset_id: AssetId,
        original_data_url: String,
        quality: f32,
    },
}

struct QueuedJob {
    token: JobToken,
    job: Job,
}

#[derive(Debug, Default)]
struct ProgressCounters {
    completed: usize,
    total: usize,
}

#[derive(Debug, Default)]
struct PoolState {
    next_job_id: u64,
    generations: HashMap<TabId, u64>,
    progress: HashMap<(TabId, u64), ProgressCounters>,
    active_jobs: usize,
    living_workers: usize,
}

impl PoolState {
    fn current_generation(&mut self, tab_id: TabId) -> u64 {
        *self.generations.entry(tab_id).or_insert(1)
    }

    fn current_generation_value(&self, tab_id: TabId) -> u64 {
        self.generations.get(&tab_id).copied().unwrap_or(1)
    }
}

struct Shared {
    state: Mutex<PoolState>,
    idle: Condvar,
    workers_done: Condvar,
    event_tx: Sender<PipelineEvent>,
    job_rx: Mutex<Receiver<QueuedJob>>,
    shutdown: AtomicBool,
}

/// Пул фоновых потоков: задачи `Decode` и `EncodeAvif`, события прогресса и отмена по поколению.
///
/// По умолчанию создаёт `min(available_parallelism, 4)` потоков. При уничтожении пул
/// закрывает очередь и ждёт завершения потоков не дольше 250 мс: быстрые задачи
/// успевают завершиться, а потоки, занятые длинным `EncodeAvif`, детачатся и выходят
/// после текущей задачи, увидев shutdown. Оставшиеся в очереди задачи не запускаются;
/// результаты устаревших поколений отбрасываются.
pub struct WorkerPool {
    job_tx: Option<Sender<QueuedJob>>,
    event_rx: Receiver<PipelineEvent>,
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
}

impl WorkerPool {
    /// Создаёт пул с числом потоков `min(available_parallelism, WORKER_THREAD_LIMIT)`.
    pub fn new() -> Self {
        Self::with_worker_count(default_worker_count())
    }

    /// Создаёт пул с заданным числом потоков (не меньше одного).
    pub fn with_worker_count(worker_count: usize) -> Self {
        let worker_count = worker_count.max(1);
        let (job_tx, job_rx) = mpsc::channel::<QueuedJob>();
        let (event_tx, event_rx) = mpsc::channel::<PipelineEvent>();
        let shared = Arc::new(Shared {
            state: Mutex::new(PoolState {
                living_workers: worker_count,
                ..PoolState::default()
            }),
            idle: Condvar::new(),
            workers_done: Condvar::new(),
            event_tx,
            job_rx: Mutex::new(job_rx),
            shutdown: AtomicBool::new(false),
        });

        let mut workers = Vec::with_capacity(worker_count);
        for index in 0..worker_count {
            let named_shared = Arc::clone(&shared);
            let fallback_shared = Arc::clone(&shared);
            let handle = thread::Builder::new()
                .name(format!("gridmap-asset-{index}"))
                .spawn(move || worker_loop(&named_shared))
                .unwrap_or_else(|_| thread::spawn(move || worker_loop(&fallback_shared)));
            workers.push(handle);
        }

        Self {
            job_tx: Some(job_tx),
            event_rx,
            shared,
            workers,
        }
    }

    /// Число потоков пула.
    pub fn worker_count(&self) -> usize {
        self.workers.len()
    }

    /// Текущее поколение вкладки (для новой вкладки — 1).
    pub fn current_generation(&self, tab_id: TabId) -> u64 {
        lock(&self.shared.state).current_generation_value(tab_id)
    }

    /// Проверяет, что поколение вкладки ещё актуально.
    pub fn is_current(&self, tab_id: TabId, generation: u64) -> bool {
        self.current_generation(tab_id) == generation
    }

    /// Инвалидирует текущее поколение вкладки: новые задачи получат новое поколение,
    /// а события старых задач будут проигнорированы. Возвращает новое поколение.
    pub fn cancel_tab(&self, tab_id: TabId) -> u64 {
        let mut state = lock(&self.shared.state);
        let generation = state.current_generation(tab_id) + 1;
        state.generations.insert(tab_id, generation);
        state.progress.retain(|&(tab, _), _| tab != tab_id);
        generation
    }

    /// Ставит в очередь фоновое декодирование изображения из data URL.
    pub fn enqueue_decode(
        &self,
        tab_id: TabId,
        asset_id: Option<AssetId>,
        data_url: impl Into<String>,
    ) -> JobToken {
        let tokens = self.submit_jobs(
            tab_id,
            vec![Job::Decode {
                asset_id,
                data_url: data_url.into(),
            }],
        );
        tokens.into_iter().next().expect("worker pool is shut down")
    }

    /// Низкоуровневая постановка AVIF-кодирования в очередь: не читает и не меняет
    /// `AssetStore`, поэтому статус `Encoding` должен выставить вызывающий.
    /// Для одиночного ассета из хранилища используйте [`Self::enqueue_encode_asset`]
    /// или [`Self::enqueue_pending`].
    ///
    /// `quality` передаётся в кодировщик без изменений; допустимый диапазон
    /// 1.0..=100.0 проверяет [`super::avif::encode_avif_rgba`]. При некорректном
    /// значении задача завершается событием `AvifFailed` (исходник сохраняется).
    pub fn enqueue_encode(
        &self,
        tab_id: TabId,
        asset_id: AssetId,
        original_data_url: impl Into<String>,
        quality: f32,
    ) -> JobToken {
        let tokens = self.submit_jobs(
            tab_id,
            vec![Job::EncodeAvif {
                asset_id,
                original_data_url: original_data_url.into(),
                quality,
            }],
        );
        tokens.into_iter().next().expect("worker pool is shut down")
    }

    /// Ставит в очередь AVIF-кодирование ассета из хранилища с заданным качеством
    /// и переводит его в `Encoding` до отправки. Возвращает `None` без изменения
    /// хранилища, если ассета нет, он уже `Ready`/`Encoding` или у него есть
    /// `avif_data_url`. `quality` должен быть в диапазоне 1.0..=100.0; при
    /// некорректном значении задача завершится `AvifFailed` (исходник сохраняется).
    pub fn enqueue_encode_asset(
        &self,
        tab_id: TabId,
        asset_id: &AssetId,
        store: &mut AssetStore,
        quality: f32,
    ) -> Option<JobToken> {
        let original_data_url = {
            let asset = store.get_mut(asset_id)?;
            if asset.avif_data_url.is_some()
                || matches!(asset.status, AssetStatus::Ready | AssetStatus::Encoding)
            {
                return None;
            }
            asset.status = AssetStatus::Encoding;
            asset.original_data_url.clone()
        };
        Some(self.enqueue_encode(tab_id, asset_id.clone(), original_data_url, quality))
    }

    /// Ставит в очередь все `Pending`/`Failed` ассеты без AVIF с заданным качеством
    /// и переводит их в `Encoding`. `quality` должен быть в диапазоне 1.0..=100.0;
    /// при некорректном значении все задачи завершатся `AvifFailed` (исходники сохраняются).
    pub fn enqueue_pending(
        &self,
        tab_id: TabId,
        store: &mut AssetStore,
        quality: f32,
    ) -> Vec<JobToken> {
        let mut ids: Vec<AssetId> = store
            .values()
            .filter(|asset| {
                asset.avif_data_url.is_none()
                    && matches!(asset.status, AssetStatus::Pending | AssetStatus::Failed)
            })
            .map(|asset| asset.id.clone())
            .collect();
        ids.sort();

        let mut jobs = Vec::with_capacity(ids.len());
        for id in &ids {
            if let Some(asset) = store.get_mut(id) {
                asset.status = AssetStatus::Encoding;
                jobs.push(Job::EncodeAvif {
                    asset_id: id.clone(),
                    original_data_url: asset.original_data_url.clone(),
                    quality,
                });
            }
        }
        self.submit_jobs(tab_id, jobs)
    }

    /// Неблокирующе извлекает следующее событие.
    pub fn try_recv(&self) -> Option<PipelineEvent> {
        self.event_rx.try_recv().ok()
    }

    /// Ожидает следующее событие не дольше `timeout`.
    pub fn recv_timeout(&self, timeout: Duration) -> Result<PipelineEvent, RecvTimeoutError> {
        self.event_rx.recv_timeout(timeout)
    }

    /// Неблокирующе извлекает все накопившиеся события.
    pub fn drain_events(&self) -> Vec<PipelineEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.event_rx.try_recv() {
            events.push(event);
        }
        events
    }

    /// Число задач в очереди и в работе.
    pub fn active_jobs(&self) -> usize {
        lock(&self.shared.state).active_jobs
    }

    /// Истина, если все поставленные задачи завершены или отброшены как устаревшие.
    pub fn is_idle(&self) -> bool {
        self.active_jobs() == 0
    }

    /// Ожидает завершения всех активных задач не дольше `timeout`; `true`, если пул простаивает.
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let started = Instant::now();
        let mut state = lock(&self.shared.state);
        loop {
            if state.active_jobs == 0 {
                return true;
            }
            let remaining = timeout.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                return state.active_jobs == 0;
            }
            let (next_state, _) = self
                .shared
                .idle
                .wait_timeout(state, remaining)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state = next_state;
        }
    }

    /// Применяет событие к `AssetStore` с учётом актуальности поколения вкладки.
    ///
    /// `AvifEncoded` → `Ready` + `avif_data_url` + превью; `AvifFailed` → `Failed`
    /// с сохранением исходника; `Decoded` с `asset_id` заполняет отсутствующее превью.
    pub fn apply_event(&self, store: &mut AssetStore, event: &PipelineEvent) -> ApplyOutcome {
        match event {
            PipelineEvent::Progress {
                tab_id, generation, ..
            } => {
                if self.is_current(*tab_id, *generation) {
                    ApplyOutcome::Ignored
                } else {
                    ApplyOutcome::Stale
                }
            }
            PipelineEvent::Decoded {
                job,
                asset_id,
                thumbnail,
                ..
            } => {
                if !self.is_current(job.tab_id, job.generation) {
                    return ApplyOutcome::Stale;
                }
                let Some(asset_id) = asset_id else {
                    return ApplyOutcome::Ignored;
                };
                match store.get_mut(asset_id) {
                    Some(asset) if asset.thumbnail.is_none() => {
                        asset.thumbnail = Some(Arc::clone(thumbnail));
                        ApplyOutcome::Applied
                    }
                    _ => ApplyOutcome::Ignored,
                }
            }
            PipelineEvent::DecodeFailed { job, .. } => {
                if self.is_current(job.tab_id, job.generation) {
                    ApplyOutcome::Ignored
                } else {
                    ApplyOutcome::Stale
                }
            }
            PipelineEvent::AvifEncoded {
                job,
                asset_id,
                avif_data_url,
                thumbnail,
            } => {
                if !self.is_current(job.tab_id, job.generation) {
                    return ApplyOutcome::Stale;
                }
                match store.get_mut(asset_id) {
                    Some(asset) => {
                        asset.avif_data_url = Some(avif_data_url.clone());
                        asset.thumbnail = Some(Arc::clone(thumbnail));
                        asset.status = AssetStatus::Ready;
                        ApplyOutcome::Applied
                    }
                    None => ApplyOutcome::Ignored,
                }
            }
            PipelineEvent::AvifFailed { job, asset_id, .. } => {
                if !self.is_current(job.tab_id, job.generation) {
                    return ApplyOutcome::Stale;
                }
                match store.get_mut(asset_id) {
                    Some(asset) => {
                        asset.avif_data_url = None;
                        asset.status = AssetStatus::Failed;
                        ApplyOutcome::Applied
                    }
                    None => ApplyOutcome::Ignored,
                }
            }
        }
    }

    fn submit_jobs(&self, tab_id: TabId, jobs: Vec<Job>) -> Vec<JobToken> {
        if jobs.is_empty() {
            return Vec::new();
        }
        let Some(sender) = self.job_tx.as_ref() else {
            return Vec::new();
        };

        let tokens = {
            let mut state = lock(&self.shared.state);
            let generation = state.current_generation(tab_id);
            let count = jobs.len();
            state
                .progress
                .entry((tab_id, generation))
                .or_default()
                .total += count;
            state.active_jobs += count;
            let mut tokens = Vec::with_capacity(count);
            for _ in 0..count {
                state.next_job_id += 1;
                tokens.push(JobToken {
                    job_id: state.next_job_id,
                    tab_id,
                    generation,
                });
            }
            tokens
        };

        let mut failed = 0usize;
        for (token, job) in tokens.iter().copied().zip(jobs) {
            if sender.send(QueuedJob { token, job }).is_err() {
                failed += 1;
            }
        }
        if failed > 0 {
            let mut state = lock(&self.shared.state);
            state.active_jobs = state.active_jobs.saturating_sub(failed);
            if let Some(counters) = state.progress.get_mut(&(tab_id, tokens[0].generation)) {
                counters.total = counters.total.saturating_sub(failed);
            }
            let idle = state.active_jobs == 0;
            drop(state);
            if idle {
                self.shared.idle.notify_all();
            }
        }
        tokens
    }
}

impl Default for WorkerPool {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for WorkerPool {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::Release);
        drop(self.job_tx.take());

        let started = Instant::now();
        let mut state = lock(&self.shared.state);
        while state.living_workers > 0 {
            let remaining = WORKER_SHUTDOWN_GRACE.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                break;
            }
            let (next_state, _) = self
                .shared
                .workers_done
                .wait_timeout(state, remaining)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state = next_state;
        }
        drop(state);

        // Оставшиеся потоки детачим: они завершат текущую задачу и выйдут по shutdown.
        self.workers.clear();
    }
}

fn default_worker_count() -> usize {
    thread::available_parallelism()
        .map(|parallelism| parallelism.get())
        .unwrap_or(1)
        .min(WORKER_THREAD_LIMIT)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn worker_loop(shared: &Shared) {
    loop {
        if shared.shutdown.load(Ordering::Acquire) {
            break;
        }
        let job = {
            let receiver = lock(&shared.job_rx);
            match receiver.recv() {
                Ok(job) => job,
                Err(_) => break,
            }
        };
        if shared.shutdown.load(Ordering::Acquire) {
            break;
        }
        process_job(shared, job);
    }

    let mut state = lock(&shared.state);
    state.living_workers = state.living_workers.saturating_sub(1);
    let all_done = state.living_workers == 0;
    drop(state);
    if all_done {
        shared.workers_done.notify_all();
    }
}

fn process_job(shared: &Shared, job: QueuedJob) {
    if !generation_is_current(shared, job.token) {
        finish_stale_job(shared);
        return;
    }

    let token = job.token;
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        execute_job(&token, &job.job)
    }));
    let event = match outcome {
        Ok(event) => event,
        Err(_) => failure_event(
            &token,
            &job.job,
            "внутренняя ошибка обработки задачи изображения".to_owned(),
        ),
    };
    complete_job(shared, &token, event);
}

fn generation_is_current(shared: &Shared, token: JobToken) -> bool {
    lock(&shared.state).current_generation_value(token.tab_id) == token.generation
}

fn finish_stale_job(shared: &Shared) {
    let mut state = lock(&shared.state);
    state.active_jobs = state.active_jobs.saturating_sub(1);
    let idle = state.active_jobs == 0;
    drop(state);
    if idle {
        shared.idle.notify_all();
    }
}

fn complete_job(shared: &Shared, token: &JobToken, event: PipelineEvent) {
    let mut state = lock(&shared.state);
    state.active_jobs = state.active_jobs.saturating_sub(1);
    if state.current_generation_value(token.tab_id) == token.generation {
        let _ = shared.event_tx.send(event);
        if let Some(counters) = state.progress.get_mut(&(token.tab_id, token.generation)) {
            counters.completed += 1;
            let _ = shared.event_tx.send(PipelineEvent::Progress {
                tab_id: token.tab_id,
                generation: token.generation,
                completed: counters.completed,
                total: counters.total,
            });
        }
    }
    let idle = state.active_jobs == 0;
    drop(state);
    if idle {
        shared.idle.notify_all();
    }
}

fn execute_job(token: &JobToken, job: &Job) -> PipelineEvent {
    match job {
        Job::Decode { asset_id, data_url } => match decode_from_data_url(data_url) {
            Ok(decoded) => {
                let thumbnail = Arc::new(make_thumbnail(&decoded));
                PipelineEvent::Decoded {
                    job: *token,
                    asset_id: asset_id.clone(),
                    image: Arc::new(decoded),
                    thumbnail,
                }
            }
            Err(error) => PipelineEvent::DecodeFailed {
                job: *token,
                asset_id: asset_id.clone(),
                error,
            },
        },
        Job::EncodeAvif {
            asset_id,
            original_data_url,
            quality,
        } => match encode_original(original_data_url, *quality) {
            Ok((avif_data_url, thumbnail)) => PipelineEvent::AvifEncoded {
                job: *token,
                asset_id: asset_id.clone(),
                avif_data_url,
                thumbnail: Arc::new(thumbnail),
            },
            Err(error) => PipelineEvent::AvifFailed {
                job: *token,
                asset_id: asset_id.clone(),
                error,
            },
        },
    }
}

fn failure_event(token: &JobToken, job: &Job, error: String) -> PipelineEvent {
    match job {
        Job::Decode { asset_id, .. } => PipelineEvent::DecodeFailed {
            job: *token,
            asset_id: asset_id.clone(),
            error,
        },
        Job::EncodeAvif { asset_id, .. } => PipelineEvent::AvifFailed {
            job: *token,
            asset_id: asset_id.clone(),
            error,
        },
    }
}

fn decode_from_data_url(data_url: &str) -> Result<DecodedImage, String> {
    let payload = decode_data_url(data_url)
        .map_err(|error| format!("не удалось разобрать data URL изображения: {error}"))?;
    decode_image(&payload.bytes)
        .map_err(|error| format!("не удалось декодировать изображение: {error}"))
}

fn encode_original(
    original_data_url: &str,
    quality: f32,
) -> Result<(String, DecodedImage), String> {
    let decoded = decode_from_data_url(original_data_url)
        .map_err(|error| format!("не удалось закодировать изображение в AVIF: {error}"))?;
    let avif_bytes = encode_avif(&decoded, quality)
        .map_err(|error| format!("не удалось закодировать изображение в AVIF: {error}"))?;
    let avif_data_url = encode_data_url("image/avif", &avif_bytes);
    let thumbnail = make_thumbnail(&decoded);
    Ok((avif_data_url, thumbnail))
}

fn make_thumbnail(image: &DecodedImage) -> DecodedImage {
    let width = image.width;
    let height = image.height;
    if width == 0 || height == 0 {
        return image.clone();
    }
    let Some(expected) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
    else {
        return image.clone();
    };
    if image.rgba.len() != expected {
        return image.clone();
    }
    if width <= THUMBNAIL_MAX_SIDE && height <= THUMBNAIL_MAX_SIDE {
        return image.clone();
    }

    let max_side = THUMBNAIL_MAX_SIDE;
    let scale = f64::from(max_side) / f64::from(width.max(height));
    let new_width = ((f64::from(width) * scale).round() as u32).clamp(1, max_side);
    let new_height = ((f64::from(height) * scale).round() as u32).clamp(1, max_side);
    let mut rgba = vec![0u8; new_width as usize * new_height as usize * 4];
    let max_x = (width - 1) as f32;
    let max_y = (height - 1) as f32;

    for y in 0..new_height {
        let source_y =
            ((y as f32 + 0.5) * height as f32 / new_height as f32 - 0.5).clamp(0.0, max_y);
        let y0 = source_y.floor() as u32;
        let y1 = (y0 + 1).min(height - 1);
        let weight_y = source_y - y0 as f32;
        let row0 = y0 as usize * width as usize;
        let row1 = y1 as usize * width as usize;

        for x in 0..new_width {
            let source_x =
                ((x as f32 + 0.5) * width as f32 / new_width as f32 - 0.5).clamp(0.0, max_x);
            let x0 = source_x.floor() as u32;
            let x1 = (x0 + 1).min(width - 1);
            let weight_x = source_x - x0 as f32;

            let p00 = (row0 + x0 as usize) * 4;
            let p10 = (row0 + x1 as usize) * 4;
            let p01 = (row1 + x0 as usize) * 4;
            let p11 = (row1 + x1 as usize) * 4;
            let w00 = (1.0 - weight_x) * (1.0 - weight_y);
            let w10 = weight_x * (1.0 - weight_y);
            let w01 = (1.0 - weight_x) * weight_y;
            let w11 = weight_x * weight_y;

            let mut pixel = [0u8; 4];
            for (channel, value) in pixel.iter_mut().enumerate() {
                let sample = f32::from(image.rgba[p00 + channel]) * w00
                    + f32::from(image.rgba[p10 + channel]) * w10
                    + f32::from(image.rgba[p01 + channel]) * w01
                    + f32::from(image.rgba[p11 + channel]) * w11;
                *value = sample.round().clamp(0.0, 255.0) as u8;
            }
            let destination = (y as usize * new_width as usize + x as usize) * 4;
            rgba[destination..destination + 4].copy_from_slice(&pixel);
        }
    }

    DecodedImage::new(new_width, new_height, rgba)
}
