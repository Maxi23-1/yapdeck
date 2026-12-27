//! Names, icons and family ties of programs.

use std::{collections::HashMap, ffi::c_void, path::Path};
use windows::{
    core::{Result, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{CloseHandle, SIZE},
        Graphics::Gdi::{
            DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO,
            BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP,
        },
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        System::{
            Com::{CoInitializeEx, COINIT_MULTITHREADED},
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
                TH32CS_SNAPPROCESS,
            },
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY},
    },
};

const ICON_SIZE: i32 = 64;

pub fn path_of(process: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        let found = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(handle);
        found.ok()?;
        Some(String::from_utf16_lossy(&path[..length as usize]))
    }
}

/// For every process, the topmost one of the same program above it. A browser plays sound in one
/// of its many helpers, and recording the first process includes them all.
pub fn family_heads() -> HashMap<u32, u32> {
    heads(&processes())
}

/// Process id, parent and file name.
pub fn processes() -> Vec<(u32, u32, String)> {
    let mut all = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return all;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &mut entry);
        while more.is_ok() {
            let name = String::from_utf16_lossy(&entry.szExeFile);
            let name = name.trim_end_matches('\0').to_lowercase();
            all.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
            more = Process32NextW(snapshot, &mut entry);
        }
        let _ = CloseHandle(snapshot);
    }
    all
}

fn heads(processes: &[(u32, u32, String)]) -> HashMap<u32, u32> {
    let known: HashMap<u32, (u32, &str)> = processes
        .iter()
        .map(|(id, parent, name)| (*id, (*parent, name.as_str())))
        .collect();
    processes
        .iter()
        .map(|(id, _, name)| {
            let mut head = *id;
            // Ids are reused, so a chain of parents could go round in circles.
            for _ in 0..32 {
                let Some((parent, _)) = known.get(&head) else {
                    break;
                };
                match known.get(parent) {
                    Some((_, above)) if above == name && *parent != head => head = *parent,
                    _ => break,
                }
            }
            (*id, head)
        })
        .collect()
}

/// Reading a name means opening the program's file, so each is read once.
#[derive(Default)]
pub struct Names(HashMap<String, String>);

impl Names {
    pub fn of(&mut self, path: &str) -> String {
        if let Some(name) = self.0.get(path) {
            return name.clone();
        }
        let name = description(path).unwrap_or_else(|| {
            let stem = Path::new(path).file_stem().unwrap_or_default();
            stem.to_string_lossy().into_owned()
        });
        self.0.insert(path.to_owned(), name.clone());
        name
    }
}

/// What the program calls itself, such as "Google Chrome".
fn description(path: &str) -> Option<String> {
    unsafe {
        let path = HSTRING::from(path);
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut info = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, info.as_mut_ptr() as *mut c_void).ok()?;
        let query = |name: &str| {
            let (mut value, mut length) = (std::ptr::null_mut(), 0);
            let found = VerQueryValueW(
                info.as_ptr() as *const c_void,
                &HSTRING::from(name),
                &mut value,
                &mut length,
            );
            (found.as_bool() && length > 0).then_some((value, length as usize))
        };
        let (languages, _) = query(r"\VarFileInfo\Translation")?;
        let [language, page] = (languages as *const [u16; 2]).read_unaligned();
        let text = |name: &str| {
            let (text, _) = query(&format!(r"\StringFileInfo\{language:04x}{page:04x}\{name}"))?;
            let text = PCWSTR(text as *const u16).to_string().ok()?;
            Some(text.trim().to_owned()).filter(|text| !text.is_empty())
        };
        // The product is "Discord" where the file is "Discord Helper (Media Engine)". Only what
        // comes with Windows calls its product Windows.
        text("ProductName")
            .filter(|name| !name.contains("Windows"))
            .or_else(|| text("FileDescription"))
    }
}

/// The program's icon as a PNG file. `id` is its path.
pub fn icon(id: &str) -> Option<Vec<u8>> {
    // The shell wants COM, and commands run on threads that may not have it.
    let id = id.to_owned();
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let bitmap = icon_bitmap(&id).ok()?;
        let picture = pixels(bitmap);
        let _ = DeleteObject(bitmap.into());
        let (width, height, pixels) = picture?;
        encode(width, height, &pixels)
    })
    .join()
    .ok()?
}

unsafe fn icon_bitmap(path: &str) -> Result<HBITMAP> {
    let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
    let size = SIZE {
        cx: ICON_SIZE,
        cy: ICON_SIZE,
    };
    item.GetImage(size, SIIGBF_ICONONLY)
}

/// Width, height and RGBA from the top.
unsafe fn pixels(bitmap: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    let mut shape = BITMAP::default();
    let read = GetObjectW(
        bitmap.into(),
        size_of::<BITMAP>() as i32,
        Some(&mut shape as *mut _ as *mut c_void),
    );
    if read == 0 {
        return None;
    }
    let (width, height) = (shape.bmWidth, shape.bmHeight.abs());
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let screen = GetDC(None);
    let lines = GetDIBits(
        screen,
        bitmap,
        0,
        height as u32,
        Some(pixels.as_mut_ptr() as *mut c_void),
        &mut info,
        DIB_RGB_COLORS,
    );
    ReleaseDC(None, screen);
    if lines == 0 {
        return None;
    }
    let has_alpha = pixels.iter().skip(3).step_by(4).any(|alpha| *alpha != 0);
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let [blue, green, red, alpha] = *pixel;
        let alpha = if has_alpha { alpha } else { 255 };
        // The shell multiplies colours by their alpha.
        let plain = |colour: u8| (colour as u32 * 255 / (alpha.max(1) as u32)).min(255) as u8;
        *pixel = [plain(red), plain(green), plain(blue), alpha];
    }
    Some((width as u32, height as u32, pixels))
}

fn encode(width: u32, height: u32, pixels: &[u8]) -> Option<Vec<u8>> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(pixels).ok()?;
    writer.finish().ok()?;
    Some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_is_the_first_process_of_the_same_program() {
        let process = |id, parent, name: &str| (id, parent, name.to_owned());
        let heads = heads(&[
            process(1, 0, "explorer.exe"),
            process(2, 1, "chrome.exe"),
            process(3, 2, "chrome.exe"),
            process(4, 3, "chrome.exe"),
            process(5, 99, "game.exe"),
            process(6, 7, "loop.exe"),
            process(7, 6, "loop.exe"),
        ]);
        assert_eq!((heads[&2], heads[&3], heads[&4]), (2, 2, 2));
        assert_eq!((heads[&1], heads[&5]), (1, 5));
        assert!([6, 7].contains(&heads[&6]));
    }

    #[test]
    fn knows_a_program_every_windows_has() {
        let path = r"c:\windows\explorer.exe";
        assert!(!Names::default().of(path).ends_with(".exe"));
        assert!(icon(path).is_some_and(|file| file.starts_with(b"\x89PNG")));
        assert!(path_of(std::process::id()).is_some());
    }
}
