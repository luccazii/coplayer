#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::{process::Stdio, time::Duration};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use tokio::{process::Command, time::timeout};

fn is_allowed_browser_url(url: &str) -> bool {
    let valid_scheme = url.starts_with("https://") || url.starts_with("http://");

    valid_scheme && !url.chars().any(char::is_control)
}

#[cfg(target_os = "linux")]
fn host_browser_command(
    environment: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
) -> Command {
    let environment: std::collections::HashMap<_, _> = environment.into_iter().collect();
    let appdir = environment.get(std::ffi::OsStr::new("APPDIR"));
    let mut command = Command::new("/usr/bin/xdg-open");
    command.env_clear().envs(&environment);
    if environment.contains_key(std::ffi::OsStr::new("COPLAYER_LAUNCHER_X11")) {
        command
            .env_remove("GDK_BACKEND")
            .env_remove("COPLAYER_LAUNCHER_X11");
    }

    if appdir.is_some() {
        // AppImage libraries belong to Coplayer. Host launchers/Flatpak must use
        // the system libraries, while retaining the desktop session and portal.
        for key in [
            "LD_LIBRARY_PATH",
            "LD_PRELOAD",
            "GTK_PATH",
            "GTK_EXE_PREFIX",
            "GTK_DATA_PREFIX",
            "GIO_MODULE_DIR",
            "GIO_EXTRA_MODULES",
            "GDK_PIXBUF_MODULE_FILE",
            "GDK_PIXBUF_MODULEDIR",
            "GSETTINGS_SCHEMA_DIR",
            "QT_PLUGIN_PATH",
            "QT_QPA_PLATFORM_PLUGIN_PATH",
        ] {
            command.env_remove(key);
        }

        if let Some(appdir) = appdir.filter(|value| !value.is_empty()) {
            for key in ["PATH", "XDG_DATA_DIRS"] {
                if let Some(value) = environment.get(std::ffi::OsStr::new(key)) {
                    let paths = std::env::split_paths(value)
                        .filter(|path| !path.starts_with(std::path::Path::new(appdir)));
                    if let Ok(value) = std::env::join_paths(paths) {
                        command.env(key, value);
                    }
                }
            }
        }
    }

    command
}

pub async fn open_browser(url: &str) -> bool {
    if !is_allowed_browser_url(url) {
        return false;
    }

    #[cfg(target_os = "linux")]
    let mut command = host_browser_command(std::env::vars_os());
    #[cfg(target_os = "macos")]
    let mut command = Command::new("/usr/bin/open");

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        command
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        timeout(Duration::from_secs(10), command.status())
            .await
            .is_ok_and(|result| result.is_ok_and(|status| status.success()))
    }

    #[cfg(target_os = "windows")]
    {
        let target = url.to_owned();

        tokio::task::spawn_blocking(move || open_windows_browser(&target))
            .await
            .unwrap_or(false)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

#[cfg(target_os = "windows")]
fn open_windows_browser(url: &str) -> bool {
    use std::iter::once;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = std::ffi::OsStr::new("open")
        .encode_wide()
        .chain(once(0))
        .collect();
    let target: Vec<u16> = std::ffi::OsStr::new(url)
        .encode_wide()
        .chain(once(0))
        .collect();

    // ShellExecuteW returns a value > 32 on success without invoking cmd.exe.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };

    (result as usize) > 32
}

#[cfg(test)]
mod url_tests {
    use super::is_allowed_browser_url;

    #[test]
    fn browser_url_allows_only_http_and_https_without_control_chars() {
        assert!(is_allowed_browser_url("https://auth.openai.com/oauth"));
        assert!(is_allowed_browser_url("http://127.0.0.1:1455/callback"));
        assert!(!is_allowed_browser_url(
            "file:///C:/Windows/System32/calc.exe"
        ));
        assert!(!is_allowed_browser_url("cmd.exe /c calc"));
        assert!(!is_allowed_browser_url("https://example.com/\nnewline"));
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::{collections::HashMap, ffi::OsString};

    #[tokio::test]
    async fn appimage_browser_uses_host_libraries_and_preserves_desktop_session() {
        let environment = [
            ("APPDIR", "/tmp/Coplayer Test.AppDir"),
            ("LD_LIBRARY_PATH", "/tmp/Coplayer Test.AppDir/usr/lib"),
            ("LD_PRELOAD", "/tmp/Coplayer Test.AppDir/preload.so"),
            ("GIO_MODULE_DIR", "/tmp/Coplayer Test.AppDir/usr/lib/gio"),
            ("GTK_PATH", "/tmp/Coplayer Test.AppDir/usr/lib/gtk"),
            ("QT_PLUGIN_PATH", "/tmp/Coplayer Test.AppDir/usr/lib/qt"),
            ("PATH", "/tmp/Coplayer Test.AppDir/usr/bin:/usr/bin:/bin"),
            (
                "XDG_DATA_DIRS",
                "/tmp/Coplayer Test.AppDir/usr/share:/usr/share:/var/lib/flatpak/exports/share",
            ),
            ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus"),
            ("WAYLAND_DISPLAY", "wayland-0"),
            ("DISPLAY", ":0"),
            ("XDG_RUNTIME_DIR", "/run/user/1000"),
            ("HOME", "/home/test"),
            ("GDK_BACKEND", "x11"),
            ("COPLAYER_LAUNCHER_X11", "1"),
        ];
        let command = host_browser_command(
            environment.map(|(key, value)| (OsString::from(key), OsString::from(value))),
        );
        // Exercise inheritance in a real child without opening a browser or
        // passing an authentication URL to the test process.
        let mut probe = Command::new("/usr/bin/env");
        probe.env_clear();
        for (key, value) in command.as_std().get_envs() {
            if let Some(value) = value {
                probe.env(key, value);
            }
        }
        let output = probe.output().await.unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        let actual: HashMap<_, _> = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .collect();
        for key in [
            "LD_LIBRARY_PATH",
            "LD_PRELOAD",
            "GIO_MODULE_DIR",
            "GTK_PATH",
            "QT_PLUGIN_PATH",
            "GDK_BACKEND",
            "COPLAYER_LAUNCHER_X11",
        ] {
            assert!(!actual.contains_key(key), "{key} leaked into host launcher");
        }
        assert_eq!(actual["PATH"], "/usr/bin:/bin");
        assert_eq!(
            actual["XDG_DATA_DIRS"],
            "/usr/share:/var/lib/flatpak/exports/share"
        );
        for (key, value) in environment.into_iter().skip(8).take(5) {
            assert_eq!(actual[key], value);
        }
    }

    #[test]
    fn unpackaged_browser_preserves_custom_environment() {
        let command = host_browser_command([
            (
                OsString::from("LD_LIBRARY_PATH"),
                OsString::from("/opt/custom/lib"),
            ),
            (
                OsString::from("PATH"),
                OsString::from("/opt/custom/bin:/usr/bin"),
            ),
        ]);
        let actual: HashMap<_, _> = command.as_std().get_envs().collect();
        assert_eq!(
            actual[std::ffi::OsStr::new("LD_LIBRARY_PATH")],
            Some(std::ffi::OsStr::new("/opt/custom/lib"))
        );
        assert_eq!(
            actual[std::ffi::OsStr::new("PATH")],
            Some(std::ffi::OsStr::new("/opt/custom/bin:/usr/bin"))
        );
    }
}
