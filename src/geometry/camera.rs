//! Камера полотна: world↔screen, зум к курсору, панорама и «Вписать».
//!
//! Семантика совпадает с макетом: `screen = world * zoom + (x, y)`, где
//! `screen` — координаты относительно левого верхнего угла области полотна.
//! Поля `x`, `y`, `zoom` соответствуют `Viewport` модели.

use crate::model::Viewport;

use super::base::Rect;

/// Минимальный масштаб камеры (35%).
pub const MIN_ZOOM: f32 = 0.35;

/// Максимальный масштаб камеры (220%).
pub const MAX_ZOOM: f32 = 2.2;

/// Масштаб по умолчанию (100%).
pub const DEFAULT_ZOOM: f32 = 1.0;

/// Чувствительность колеса мыши: `exp(deltaY * 0.0012)`.
pub const WHEEL_ZOOM_SENSITIVITY: f32 = 0.0012;

/// Порог ширины области, начиная с которого «Вписать» использует широкие отступы.
pub const FIT_WIDE_VIEWPORT_MIN_WIDTH: f32 = 700.0;

/// Левый отступ «Вписать» на широкой области.
pub const FIT_INSET_LEFT_WIDE: f32 = 96.0;
/// Левый отступ «Вписать» на узкой области.
pub const FIT_INSET_LEFT_NARROW: f32 = 24.0;
/// Правый отступ «Вписать» на широкой области.
pub const FIT_INSET_RIGHT_WIDE: f32 = 34.0;
/// Правый отступ «Вписать» на узкой области.
pub const FIT_INSET_RIGHT_NARROW: f32 = 20.0;
/// Верхний отступ «Вписать».
pub const FIT_INSET_TOP: f32 = 40.0;
/// Нижний отступ «Вписать» (место плавающей панели инструментов).
pub const FIT_INSET_BOTTOM: f32 = 76.0;
/// Минимальная доступная ширина области «Вписать».
pub const FIT_MIN_AVAIL_WIDTH: f32 = 180.0;
/// Минимальная доступная высота области «Вписать».
pub const FIT_MIN_AVAIL_HEIGHT: f32 = 140.0;
/// Верхняя граница масштаба «Вписать» (как в макете: `min(..., 1.04)`).
pub const FIT_MAX_ZOOM: f32 = 1.04;

/// Ограничивает масштаб диапазоном `[MIN_ZOOM, MAX_ZOOM]`; неконечное значение даёт `DEFAULT_ZOOM`.
pub fn clamp_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() {
        zoom.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        DEFAULT_ZOOM
    }
}

/// Множитель масштаба для колеса мыши по вертикальной прокрутке.
///
/// В egui/winit положительная вертикальная дельта — колесо от себя (вверх),
/// поэтому она приближает; отрицательная (колесо на себя, вниз) — отдаляет.
pub fn wheel_zoom_factor(scroll_delta_y: f32) -> f32 {
    if scroll_delta_y.is_finite() {
        (scroll_delta_y * WHEEL_ZOOM_SENSITIVITY).exp()
    } else {
        1.0
    }
}

/// Камера полотна: смещение мира в экранных координатах и масштаб.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// Горизонтальное смещение мира на экране (экранные px).
    pub x: f32,
    /// Вертикальное смещение мира на экране (экранные px).
    pub y: f32,
    /// Масштаб: экранные px на мировую единицу.
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            zoom: DEFAULT_ZOOM,
        }
    }
}

impl Camera {
    /// Создаёт камеру без ограничения масштаба (для `fit_view`/тестов используйте `clamp_zoom`).
    pub const fn new(x: f32, y: f32, zoom: f32) -> Self {
        Self { x, y, zoom }
    }

    /// Создаёт камеру из сохранённого `Viewport`, ограничивая масштаб как в макете.
    pub fn from_viewport(viewport: &Viewport) -> Self {
        Self {
            x: viewport.x,
            y: viewport.y,
            zoom: clamp_zoom(viewport.zoom),
        }
    }

    /// Преобразует камеру в `Viewport` для сохранения.
    pub fn to_viewport(&self) -> Viewport {
        Viewport {
            x: self.x,
            y: self.y,
            zoom: self.zoom,
        }
    }

    /// Мировые координаты → экранные (относительно левого верхнего угла полотна).
    pub fn world_to_screen(&self, world: [f32; 2]) -> [f32; 2] {
        [world[0] * self.zoom + self.x, world[1] * self.zoom + self.y]
    }

    /// Экранные координаты (относительно полотна) → мировые.
    pub fn screen_to_world(&self, screen: [f32; 2]) -> [f32; 2] {
        [
            (screen[0] - self.x) / self.zoom,
            (screen[1] - self.y) / self.zoom,
        ]
    }

    /// Устанавливает абсолютный масштаб `zoom`, сохраняя мировую точку под `screen_anchor`.
    ///
    /// Масштаб ограничивается `[MIN_ZOOM, MAX_ZOOM]`. Возвращает фактический масштаб.
    pub fn zoom_to(&mut self, screen_anchor: [f32; 2], zoom: f32) -> f32 {
        let new_zoom = clamp_zoom(zoom);
        if screen_anchor[0].is_finite()
            && screen_anchor[1].is_finite()
            && self.zoom.is_finite()
            && self.zoom > 0.0
        {
            let world = self.screen_to_world(screen_anchor);
            self.zoom = new_zoom;
            self.x = screen_anchor[0] - world[0] * new_zoom;
            self.y = screen_anchor[1] - world[1] * new_zoom;
        } else {
            self.zoom = new_zoom;
        }
        new_zoom
    }

    /// Умножает масштаб на `factor` (зум колесом/кнопками), сохраняя мировую точку под `screen_anchor`.
    ///
    /// Неконечный или неположительный множитель игнорируется. Возвращает фактический масштаб.
    pub fn zoom_at(&mut self, screen_anchor: [f32; 2], factor: f32) -> f32 {
        if !factor.is_finite() || factor <= 0.0 {
            return self.zoom;
        }
        self.zoom_to(screen_anchor, self.zoom * factor)
    }

    /// Панорамирование: сдвиг мира на `screen_delta` экранных px (как drag полотна в макете).
    pub fn pan_by(&mut self, screen_delta: [f32; 2]) {
        self.x += screen_delta[0];
        self.y += screen_delta[1];
    }

    /// «Вписать всё»: вписывает мировые `bounds` в область `viewport_size` (экранные px).
    ///
    /// Формула совпадает с `fitView` макета, включая отступы, минимальную доступную
    /// область и ограничение масштаба. Для пустых/некорректных `bounds` (или нулевой
    /// области) камера центрирует пустой атлас: `x = vw/2`, `y = vh/2`, `zoom = 1`.
    pub fn fit_view(&mut self, bounds: Rect, viewport_size: [f32; 2]) {
        let vw = if viewport_size[0].is_finite() {
            viewport_size[0].max(0.0)
        } else {
            0.0
        };
        let vh = if viewport_size[1].is_finite() {
            viewport_size[1].max(0.0)
        } else {
            0.0
        };
        let bounds_valid = bounds.x.is_finite()
            && bounds.y.is_finite()
            && bounds.width.is_finite()
            && bounds.height.is_finite()
            && bounds.width > 0.0
            && bounds.height > 0.0;
        if !bounds_valid || vw <= 0.0 || vh <= 0.0 {
            self.x = vw * 0.5;
            self.y = vh * 0.5;
            self.zoom = DEFAULT_ZOOM;
            return;
        }

        let wide = vw > FIT_WIDE_VIEWPORT_MIN_WIDTH;
        let (inset_left, inset_right) = if wide {
            (FIT_INSET_LEFT_WIDE, FIT_INSET_RIGHT_WIDE)
        } else {
            (FIT_INSET_LEFT_NARROW, FIT_INSET_RIGHT_NARROW)
        };
        let avail_w = (vw - inset_left - inset_right).max(FIT_MIN_AVAIL_WIDTH);
        let avail_h = (vh - FIT_INSET_TOP - FIT_INSET_BOTTOM).max(FIT_MIN_AVAIL_HEIGHT);
        let bw = bounds.width.max(1.0);
        let bh = bounds.height.max(1.0);
        let zoom = (avail_w / bw)
            .min(avail_h / bh)
            .min(FIT_MAX_ZOOM)
            .clamp(MIN_ZOOM, MAX_ZOOM);
        self.zoom = zoom;
        self.x = inset_left + (avail_w - bw * zoom) * 0.5 - bounds.x * zoom;
        self.y = FIT_INSET_TOP + (avail_h - bh * zoom) * 0.5 - bounds.y * zoom;
    }
}

impl From<&Viewport> for Camera {
    fn from(viewport: &Viewport) -> Self {
        Camera::from_viewport(viewport)
    }
}

impl From<Camera> for Viewport {
    fn from(camera: Camera) -> Self {
        camera.to_viewport()
    }
}
