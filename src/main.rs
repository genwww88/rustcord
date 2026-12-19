#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Rustcord — нативный клиент Discord на Rust.
//!
//! Окно WebView2 открывает официальный веб-клиент discord.com/app, Rust
//! отвечает за трей, поведение окна и кастомизацию: цвета, снег, масштаб.
//! Настройки меняются в отдельном окне и хранятся в JSON.

mod capture;
#[cfg(windows)]
mod audio;
#[cfg(target_os = "linux")]
mod audio_linux;
#[cfg(windows)]
mod duplication;
mod injection;
mod proxy;
mod settings;

use std::sync::{Mutex, OnceLock};

use settings::Settings;
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

const DISCORD_URL: &str = "https://discord.com/app";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Единственное состояние приложения: текущие настройки под мьютексом.
struct AppState {
    settings: Mutex<Settings>,
}

/// Аргументы WebView2 должны совпадать у всех окон: профиль один, и при
/// разных аргументах WebView2 падает с 0x8007139F.
/// Готовый аргумент `--proxy-server` (для прокси с авторизацией — локальный мост).
static PROXY_SERVER: Mutex<Option<String>> = Mutex::new(None);

/// Аргументы WebView2, с которыми было создано главное окно. Все остальные
/// окна обязаны использовать ровно их же, иначе WebView2 падает с 0x8007139F.
static WEBVIEW_ARGS: OnceLock<String> = OnceLock::new();

fn shared_browser_args() -> String {
    WEBVIEW_ARGS
        .get()
        .cloned()
        .unwrap_or_else(|| browser_args(&settings::default()))
}

fn browser_args(settings: &Settings) -> String {
    let cdp = std::env::var_os("RC_CDP").is_some();
    let source = std::env::var("RC_SOURCE").ok();

    // Без этих флагов Chromium засыпает, когда окно перекрыто игрой:
    // таймеры режутся до 1 раза в секунду, и демонстрация «замирает».
    let mut parts: Vec<String> = vec![
        "--disable-background-timer-throttling".into(),
        "--disable-backgrounding-occluded-windows".into(),
        "--disable-renderer-backgrounding".into(),
    ];

    if settings.proxy.enabled {
        if let Ok(slot) = PROXY_SERVER.lock() {
            if let Some(argument) = slot.as_ref() {
                parts.push(format!("--proxy-server={argument}"));
            }
        }
        // Без VPN UDP до Discord блокируется. Этот режим заставляет WebRTC
        // ходить только через TURN (TCP/TLS через прокси), а не напрямую.
        parts.push("--force-webrtc-ip-handling-policy=disable_non_proxied_udp".into());
        let bypass = settings.proxy.bypass.trim();
        if !bypass.is_empty() {
            parts.push(format!("--proxy-bypass-list={bypass}"));
        }
    }

    if cdp {
        parts.push("--remote-debugging-port=9222".into());
    }
    if let Some(source) = source {
        parts.push(format!("--auto-select-desktop-capture-source=\"{source}\""));
    }
    parts.join(" ")
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn open_settings(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("settings") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        return;
    }

    let args = shared_browser_args();
    let builder = WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("settings.html".into()))
        .title("Rustcord — настройки")
        .inner_size(780.0, 760.0)
        .min_inner_size(640.0, 560.0)
        .center()
        .theme(Some(tauri::Theme::Dark))
        // Аргументы должны совпадать с главным окном, даже если настройки
        // прокси на диске уже изменились после его создания.
        .additional_browser_args(&args);

    if let Err(err) = builder.build() {
        eprintln!("не удалось открыть окно настроек: {err}");
    }
}

/// Применяет настройки к окну Discord без перезагрузки страницы.
fn push_to_main(app: &AppHandle, settings: &Settings) {
    let Some(main) = app.get_webview_window("main") else {
        return;
    };
    let _ = main.set_zoom(settings.zoom);
    if let Ok(json) = serde_json::to_string(settings) {
        let _ = main.eval(format!("window.__RC_APPLY__ && window.__RC_APPLY__({json})"));
    }
}

fn check_window(window: &WebviewWindow) -> Result<(), String> {
    let label = window.label();
    if label == "settings" || label == "main" {
        Ok(())
    } else {
        Err("команда доступна только из окон клиента".into())
    }
}

/// Применяет настройки к окну Discord, не сохраняя их на диск (предпросмотр).
#[tauri::command]
fn preview_settings(window: WebviewWindow, app: AppHandle, settings: Settings) -> Result<(), String> {
    check_window(&window)?;
    push_to_main(&app, &settings);
    Ok(())
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Settings {
    state
        .settings
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default()
}

/// Нативное уведомление (вызывается из шима Notification в странице).
#[tauri::command]
fn native_notify(app: AppHandle, title: String, body: String) -> Result<(), String> {
    use tauri_plugin_notification::NotificationExt;
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|e| e.to_string())
}

/// Обновляет подсказку в трее числом непрочитанных.
#[tauri::command]
fn set_unread(app: AppHandle, count: u32) {
    if let Some(tray) = app.tray_by_id("main-tray") {
        let tip = if count > 0 {
            format!("Rustcord — {count} непрочитанных")
        } else {
            "Rustcord".to_string()
        };
        let _ = tray.set_tooltip(Some(&tip));
    }
}

/// Переключает микрофон или наушники в окне Discord.
fn toggle_discord(app: &AppHandle, action: &str) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.eval(format!(
            "window.__RC_TOGGLE__ && window.__RC_TOGGLE__('{action}')"
        ));
    }
}

/// Перезапускает клиент (нужно для применения прокси).
#[tauri::command]
fn restart_client(app: AppHandle) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = format!(
            "Start-Sleep -Seconds 2; Start-Process -FilePath '{}'",
            exe.display().to_string().replace('\'', "''")
        );
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(windows))]
    {
        let script = format!("sleep 2; exec '{}'", exe.display().to_string().replace('\'', "'\\''"));
        std::process::Command::new("sh")
            .args(["-c", &script])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    app.exit(0);
    Ok(())
}

/// Разрешает захват экрана на ближайшие 10 минут.
#[tauri::command]
fn begin_screen_capture(width: Option<u32>, fps: Option<u32>, quality: Option<u32>) -> Result<(), String> {
    capture::arm(
        width.unwrap_or(1152),
        fps.unwrap_or(30),
        quality.unwrap_or(62),
    );
    Ok(())
}

#[tauri::command]
fn end_screen_capture() {
    capture::disarm();
}

/// Один кадр экрана в JPEG. Raw-ответ, чтобы не гонять base64.
/// Кадр уже подготовлен фоновым потоком, поэтому команда синхронная и быстрая.
#[tauri::command]
fn capture_frame() -> Result<tauri::ipc::Response, String> {
    if !capture::is_armed() {
        return Err("захват экрана не разрешён".into());
    }
    let bytes = capture::latest().ok_or("кадр ещё не готов")?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Диагностика: какой бэкенд захвата используется и почему.
#[tauri::command]
fn capture_diag() -> (String, String) {
    capture::diag()
}

/// Диагностика: сколько кадров подготовлено (для замера реального fps).
#[tauri::command]
fn capture_frames() -> u64 {
    capture::produced()
}

#[tauri::command]
fn audio_start() -> Result<(u32, u16), String> {
    #[cfg(windows)]
    {
        crate::audio::start()
    }
    #[cfg(target_os = "linux")]
    {
        crate::audio_linux::start()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Err("захват системного звука на этой платформе не поддержан".into())
    }
}

#[tauri::command]
fn audio_stop() {
    #[cfg(windows)]
    crate::audio::stop();
    #[cfg(target_os = "linux")]
    crate::audio_linux::stop();
}

#[tauri::command]
fn audio_pull(max_bytes: Option<u32>) -> tauri::ipc::Response {
    #[cfg(windows)]
    {
        tauri::ipc::Response::new(crate::audio::pull(max_bytes.unwrap_or(8192) as usize))
    }
    #[cfg(target_os = "linux")]
    {
        tauri::ipc::Response::new(crate::audio_linux::pull(max_bytes.unwrap_or(8192) as usize))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = max_bytes;
        tauri::ipc::Response::new(Vec::<u8>::new())
    }
}

#[tauri::command]
fn audio_diag() -> (u64, u64, String) {
    #[cfg(windows)]
    {
        crate::audio::diag()
    }
    #[cfg(target_os = "linux")]
    {
        crate::audio_linux::diag()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        (0, 0, "захват звука не поддержан".into())
    }
}

/// Диагностика: время одного GPU-снятия кадра.
#[tauri::command]
async fn capture_grab_bench(frames: u32) -> Result<f32, String> {
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || capture::bench_grab(frames))
            .await
            .map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = frames;
        Err("только Windows".into())
    }
}

/// Диагностика: сколько миллисекунд занимает подготовка одного кадра.
#[tauri::command]
async fn capture_bench(width: u32, quality: u8, frames: u32) -> Result<f32, String> {
    let frames = frames.clamp(1, 60);
    let total = tauri::async_runtime::spawn_blocking(move || {
        let mut total = 0f32;
        for _ in 0..frames {
            let started = std::time::Instant::now();
            let _ = capture::grab_jpeg(width, quality)?;
            total += started.elapsed().as_secs_f32() * 1000.0;
        }
        Ok::<f32, String>(total)
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(total / frames as f32)
}

/// Диагностика по этапам: снятие экрана, конвертация пикселей, JPEG.
#[tauri::command]
async fn capture_stages(width: u32, quality: u8) -> Result<[f32; 3], String> {
    tauri::async_runtime::spawn_blocking(move || capture::bench_stages(width, quality))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn save_settings(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> Result<(), String> {
    check_window(&window)?;
    if let Ok(mut guard) = state.settings.lock() {
        *guard = settings.clone();
    }
    settings::save(&app, &settings)?;
    push_to_main(&app, &settings);
    Ok(())
}

#[tauri::command]
fn reset_settings(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Settings, String> {
    check_window(&window)?;
    let settings = Settings::default();
    if let Ok(mut guard) = state.settings.lock() {
        *guard = settings.clone();
    }
    settings::save(&app, &settings)?;
    push_to_main(&app, &settings);
    Ok(settings)
}

fn main() {
    tauri::Builder::default()
        // Должен идти первым: второй запуск не открывает новое окно,
        // а фокусирует уже работающее.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        // Запоминает размер/позицию/развёрнутость окон между запусками.
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            reset_settings,
            preview_settings,
            begin_screen_capture,
            end_screen_capture,
            capture_frame,
            capture_bench,
            capture_stages,
            capture_diag,
            capture_frames,
            capture_grab_bench,
            audio_start,
            audio_stop,
            audio_pull,
            audio_diag,
            restart_client,
            native_notify,
            set_unread
        ])
        .setup(|app| {
            let settings = settings::load(&app.handle());

            if settings.proxy.enabled && !settings.proxy.url.trim().is_empty() {
                match proxy::proxy_argument(settings.proxy.url.trim()) {
                    Ok(argument) => {
                        if let Ok(mut slot) = PROXY_SERVER.lock() {
                            *slot = Some(argument);
                        }
                    }
                    Err(err) => eprintln!("прокси: {err}"),
                }
            }

            #[cfg(not(windows))]
            if settings.proxy.enabled {
                if let Ok(slot) = PROXY_SERVER.lock() {
                    if let Some(argument) = slot.as_ref() {
                        // WebKitGTK/libsoup берут прокси из переменных окружения.
                        std::env::set_var("http_proxy", argument);
                        std::env::set_var("https_proxy", argument);
                        std::env::set_var("HTTP_PROXY", argument);
                        std::env::set_var("HTTPS_PROXY", argument);
                    }
                }
            }
            let zoom = settings.zoom;
            app.manage(AppState {
                settings: Mutex::new(settings.clone()),
            });

            let mut main_builder = WebviewWindowBuilder::new(
                app,
                "main",
                WebviewUrl::External(DISCORD_URL.parse().expect("некорректный URL Discord")),
            )
            .title("Rustcord")
            .inner_size(1280.0, 800.0)
            .min_inner_size(940.0, 560.0)
            .center()
            .theme(Some(tauri::Theme::Dark))
            .user_agent(USER_AGENT)
            .initialization_script_for_all_frames(injection::script(&settings))
            // Масштаб нужно выставлять после каждой загрузки страницы.
            .on_page_load(move |window, payload| {
                if payload.event() == tauri::webview::PageLoadEvent::Finished {
                    let zoom = window
                        .app_handle()
                        .state::<AppState>()
                        .settings
                        .lock()
                        .map(|s| s.zoom)
                        .unwrap_or(1.0);
                    let _ = window.set_zoom(zoom);
                }
            });

            let args = browser_args(&settings);
            let _ = WEBVIEW_ARGS.set(args.clone());
            main_builder = main_builder.additional_browser_args(&args);

            let main_window = main_builder.build()?;

            let _ = main_window.set_zoom(zoom);

            let open = MenuItem::with_id(app, "open", "Открыть Rustcord", true, None::<&str>)?;
            let customize =
                MenuItem::with_id(app, "settings", "Настройки…", true, None::<&str>)?;
            let reload = MenuItem::with_id(app, "reload", "Перезагрузить", true, None::<&str>)?;
            let hide = MenuItem::with_id(app, "hide", "Свернуть в трей", true, None::<&str>)?;
            let on_top = CheckMenuItem::with_id(
                app,
                "on_top",
                "Поверх всех окон",
                true,
                false,
                None::<&str>,
            )?;
            let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;

            let menu = Menu::with_items(
                app,
                &[&open, &customize, &reload, &hide, &on_top, &quit],
            )?;

            let on_top_for_handler = on_top.clone();
            let mut tray = TrayIconBuilder::with_id("main-tray")
                .tooltip("Rustcord")
                .menu(&menu)
                // ЛКМ по иконке открывает окно, меню — по правой кнопке.
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "open" => show_main_window(app),
                    "settings" => open_settings(app),
                    "reload" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.reload();
                        }
                    }
                    "hide" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.hide();
                        }
                    }
                    "on_top" => {
                        let checked = on_top_for_handler.is_checked().unwrap_or(false);
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.set_always_on_top(checked);
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            // Глобальные хоткеи: Ctrl+Shift+M — микрофон, Ctrl+Shift+D — наушники.
            {
                use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
                let modifiers = Some(Modifiers::CONTROL | Modifiers::SHIFT);
                let mute = Shortcut::new(modifiers, Code::KeyM);
                let deafen = Shortcut::new(modifiers, Code::KeyD);
                let _ = app.global_shortcut().on_shortcut(mute, |app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        toggle_discord(app, "mute");
                    }
                });
                let _ = app.global_shortcut().on_shortcut(deafen, |app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        toggle_discord(app, "deafen");
                    }
                });
            }

            // `rustcord.exe --settings` открывает настройки сразу.
            if std::env::args().skip(1).any(|arg| arg == "--settings") {
                open_settings(&app.handle().clone());
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            // Крестик прячет основное окно в трей; настройки закрываются как обычно.
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("не удалось запустить Rustcord");
}
