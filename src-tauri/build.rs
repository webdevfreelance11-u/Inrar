use tauri_build::try_build;

fn main() {
    try_build(
        tauri_build::Attributes::new()
            .windows_attributes(tauri_build::WindowsAttributes::new().window_icon_path("icons/icon.ico")),
    ).expect("failed to run build script");
}
