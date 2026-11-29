//! Package identity of the Windows Terminal window owning the attached console.

use std::path::Path;

fn host_package_family(image: &Path, family: &str) -> Option<&'static str> {
    if !image
        .file_name()?
        .eq_ignore_ascii_case("WindowsTerminal.exe")
    {
        return None;
    }
    [
        "Microsoft.WindowsTerminal_8wekyb3d8bbwe",
        "Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe",
        "Microsoft.WindowsTerminalCanary_8wekyb3d8bbwe",
    ]
    .into_iter()
    .find(|known| known.eq_ignore_ascii_case(family))
}

#[cfg(windows)]
fn console_owner_pid() -> Option<u32> {
    use windows_sys::Win32::System::Console::GetConsoleWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindow, GetWindowThreadProcessId, GW_OWNER,
    };

    // ConPTY exposes a hidden window for this console. Windows Terminal sets its
    // own HWND as that window's owner, including when a console is handed off.
    // SAFETY: the window handles are borrowed and each lookup can return null.
    let console = unsafe { GetConsoleWindow() };
    if console.is_null() {
        return None;
    }
    let owner = unsafe { GetWindow(console, GW_OWNER) };
    if owner.is_null() {
        return None;
    }
    let mut pid = 0;
    // SAFETY: pid is writable. An invalidated HWND gives a zero thread ID.
    let thread = unsafe { GetWindowThreadProcessId(owner, &mut pid) };
    (thread != 0).then_some(pid)
}

#[cfg(windows)]
pub(super) fn current_package_family() -> Option<String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::Storage::Packaging::Appx::{
        GetPackageFamilyName, PACKAGE_FAMILY_NAME_MAX_LENGTH,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    let pid = console_owner_pid()?;
    // SAFETY: OpenProcess takes a PID and returns null or a new owned handle.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return None;
    }
    // SAFETY: ownership of the successful OpenProcess handle transfers once.
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };

    let mut family = [0; PACKAGE_FAMILY_NAME_MAX_LENGTH as usize + 1];
    let mut length = family.len() as u32;
    // SAFETY: the handle is live and length is the buffer capacity in WCHARs.
    let result =
        unsafe { GetPackageFamilyName(process.as_raw_handle(), &mut length, family.as_mut_ptr()) };
    if result != ERROR_SUCCESS {
        return None;
    }
    // GetPackageFamilyName includes the terminator in its returned length.
    let family = String::from_utf16(family.get(..length as usize)?.strip_suffix(&[0])?).ok()?;

    // An extended-length Win32 path can contain 32,767 WCHARs plus a terminator.
    let mut image = vec![0; 32_768];
    let mut length = image.len() as u32;
    // SAFETY: the image buffer has length writable WCHARs and the handle is live.
    if unsafe {
        QueryFullProcessImageNameW(
            process.as_raw_handle(),
            PROCESS_NAME_WIN32,
            image.as_mut_ptr(),
            &mut length,
        )
    } == 0
    {
        return None;
    }
    let image = OsString::from_wide(image.get(..length as usize)?);
    let family = host_package_family(Path::new(&image), &family)?;

    // A tab can move or close between the window lookup and OpenProcess. Recheck
    // the owner while the process handle pins the PID against reuse.
    (console_owner_pid() == Some(pid)).then(|| family.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const STABLE: &str = "Microsoft.WindowsTerminal_8wekyb3d8bbwe";
    const PREVIEW: &str = "Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe";
    const CANARY: &str = "Microsoft.WindowsTerminalCanary_8wekyb3d8bbwe";

    #[test]
    fn recognizes_both_packaged_windows_terminal_hosts() {
        let image = Path::new("package/WindowsTerminal.exe");
        assert_eq!(host_package_family(image, STABLE), Some(STABLE));
        assert_eq!(host_package_family(image, PREVIEW), Some(PREVIEW));
        assert_eq!(host_package_family(image, CANARY), Some(CANARY));
    }

    #[test]
    fn returns_the_canonical_package_family_regardless_of_case() {
        let image = Path::new("package/WINDOWSTERMINAL.EXE");
        assert_eq!(
            host_package_family(image, &PREVIEW.to_lowercase()),
            Some(PREVIEW)
        );
    }

    #[test]
    fn rejects_other_packages_and_unpacked_hosts() {
        let image = Path::new("package/WindowsTerminal.exe");
        for family in [
            "",
            "Microsoft.WindowsTerminal_abcdefghijklm",
            "Microsoft.WindowsTerminalUnknown_8wekyb3d8bbwe",
            "Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe.extra",
        ] {
            assert_eq!(host_package_family(image, family), None, "{family}");
        }
    }

    #[test]
    fn rejects_shared_console_backends_and_other_package_processes() {
        for image in [
            "OpenConsole.exe",
            "conhost.exe",
            "wt.exe",
            "WindowsTerminal.exe.bak",
        ] {
            assert_eq!(
                host_package_family(Path::new(image), STABLE),
                None,
                "{image}"
            );
        }
    }
}
