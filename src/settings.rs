//! Настройки клиента: цвета, снег, масштаб.
//!
//! Хранятся в JSON рядом с данными приложения
//! (`%APPDATA%\<identifier>\settings.json`), поэтому переживают перезапуск.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Главный выключатель: если false, в страницу ничего не внедряется.
    pub mods_enabled: bool,
    /// Масштаб интерфейса, 1.0 = 100 %.
    pub zoom: f64,
    /// Размер текста сообщений, 100 = как есть.
    pub font_scale: u32,
    pub colors: Colors,
    pub snow: Snow,
    pub custom: Custom,
    pub bubbles: Bubbles,
    pub auto_night: AutoNight,
    pub screen: Screen,
    /// Захватывать системный звук при демонстрации экрана.
    /// По умолчанию выключено: захват звука нагружает систему и мешает играм.
    pub share_audio: bool,
    /// Подстройка задержки звука относительно видео, мс.
    pub audio_delay_ms: i32,
    /// Просить у Discord повышенный битрейт для звука демонстрации.
    pub audio_hq: bool,
    pub proxy: Proxy,
}

/// Настройки прокси для WebView2.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Proxy {
    pub enabled: bool,
    /// Например `http://127.0.0.1:8080` или `socks5://127.0.0.1:1080`.
    pub url: String,
    /// Список исключений, через запятую: `.local, 192.168.*`.
    pub bypass: String,
}

/// Качество демонстрации экрана.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Screen {
    pub width: u32,
    pub fps: u32,
    pub quality: u32,
}

/// Фон чата как в Telegram: градиент, узор, фото, размытие.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Custom {
    /// Произвольный CSS, применяется последним.
    pub css: String,
    /// Ссылка на картинку: http(s) или data:image/... (файл с диска).
    pub background: String,
    /// Затемнение фона 0..0.85.
    pub dim: f32,
    /// Размытие фона 0..30 px.
    pub blur: f32,
    /// Пресет градиента: dawn, ocean, sunset, forest, graphite.
    pub gradient: String,
    /// Узор поверх фона: dots, diag, lines.
    pub pattern: String,
}

/// Пузыри сообщений в стиле Telegram.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Bubbles {
    pub enabled: bool,
    pub radius: u32,
    pub opacity: f32,
    pub color: String,
}

/// Авто-ночная тема по расписанию.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutoNight {
    pub enabled: bool,
    /// Час, с которого включается ночная тема (0..23).
    pub from: u8,
    /// Час, когда возвращается обычная тема (0..23).
    pub to: u8,
    /// Какой пресет использовать ночью.
    pub preset: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Colors {
    pub preset: String,
    pub accent: String,
    pub bg_primary: String,
    pub bg_secondary: String,
    pub bg_tertiary: String,
    pub text: String,
    pub muted: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Snow {
    pub enabled: bool,
    /// `telegram` — мягкие пушистые снежинки в слоях, `classic` — простые точки.
    pub style: String,
    pub density: u32,
    pub speed: f32,
    pub size: f32,
    pub wind: f32,
    pub color: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mods_enabled: true,
            zoom: 1.0,
            font_scale: 100,
            colors: Colors::default(),
            snow: Snow::default(),
            custom: Custom::default(),
            bubbles: Bubbles::default(),
            auto_night: AutoNight::default(),
            screen: Screen::default(),
            share_audio: false,
            audio_delay_ms: 0,
            audio_hq: true,
            proxy: Proxy::default(),
        }
    }
}

impl Default for Proxy {
    fn default() -> Self {
        Self {
            enabled: false,
            url: String::new(),
            bypass: String::new(),
        }
    }
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            width: 1152,
            fps: 30,
            quality: 62,
        }
    }
}

impl Default for Custom {
    fn default() -> Self {
        Self {
            css: String::new(),
            background: String::new(),
            dim: 0.35,
            blur: 0.0,
            gradient: String::new(),
            pattern: String::new(),
        }
    }
}

impl Default for Bubbles {
    fn default() -> Self {
        Self {
            enabled: false,
            radius: 12,
            opacity: 0.85,
            color: "#2b2d31".into(),
        }
    }
}

impl Default for AutoNight {
    fn default() -> Self {
        Self {
            enabled: false,
            from: 22,
            to: 7,
            preset: "midnight".into(),
        }
    }
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            preset: "discord".into(),
            accent: "#5865f2".into(),
            bg_primary: "#313338".into(),
            bg_secondary: "#2b2d31".into(),
            bg_tertiary: "#1e1f22".into(),
            text: "#dbdee1".into(),
            muted: "#949ba4".into(),
        }
    }
}

impl Default for Snow {
    fn default() -> Self {
        Self {
            enabled: false,
            style: "telegram".into(),
            density: 120,
            speed: 1.0,
            size: 1.6,
            wind: 0.6,
            color: "#ffffff".into(),
        }
    }
}

fn path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|dir| dir.join("settings.json"))
}

pub fn load(app: &AppHandle) -> Settings {
    let Some(file) = path(app) else {
        return Settings::default();
    };
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let file = path(app).ok_or("не удалось определить папку настроек")?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(file, text).map_err(|e| e.to_string())
}
