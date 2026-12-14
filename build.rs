fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        // Крейт x11 объявляет функции, но не линкует библиотеку сам.
        println!("cargo:rustc-link-lib=X11");
    }

    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(
            tauri_build::AppManifest::new().commands(&[
                "get_settings",
                "save_settings",
                "reset_settings",
                "preview_settings",
                "begin_screen_capture",
                "end_screen_capture",
                "capture_frame",
                "capture_bench",
                "capture_stages",
                "capture_diag",
                "capture_frames",
                "capture_grab_bench",
                "audio_start",
                "audio_stop",
                "audio_pull",
                "audio_diag",
                "restart_client",
                "native_notify",
                "set_unread",
            ]),
        ),
    )
    .expect("не удалось выполнить tauri-build");
}
