//! Soundpad's `.spl` lists. `<Soundlist>` holds every `<Sound>` in order, followed by
//! `<Categories>` whose entries point back at them by position, counting from zero.

use std::path::{Path, PathBuf};

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use super::{app_data, keys, title_from};
use crate::{ImportedSound, SourceError};

pub(super) fn locations() -> Vec<PathBuf> {
    let list = app_data().map(|folder| folder.join("Leppsoft").join("soundlist.spl"));
    list.into_iter().collect()
}

pub(super) fn parse(text: &str, base: &Path) -> Result<Vec<ImportedSound>, SourceError> {
    let mut reader = Reader::from_str(text);
    let mut sounds = Vec::new();
    // Names of the open categories. Built-in ones, such as the list of all sounds, have none.
    let mut categories: Vec<Option<String>> = Vec::new();
    let mut is_soundlist = false;
    loop {
        let (tag, is_empty) = match reader.read_event().map_err(broken)? {
            Event::Start(tag) => (tag, false),
            Event::Empty(tag) => (tag, true),
            Event::End(tag) => {
                if tag.name().as_ref() == "Category" {
                    categories.pop();
                }
                continue;
            }
            Event::Eof => break,
            _ => continue,
        };
        match tag.name().as_ref() {
            "Soundlist" => is_soundlist = true,
            "Category" if !is_empty => categories.push(attribute(&tag, "name")?),
            "Sound" => match attribute(&tag, "url")? {
                Some(url) => sounds.push(read_sound(&tag, base.join(url))?),
                None => {
                    let index = attribute(&tag, "id")?.and_then(|id| id.parse::<usize>().ok());
                    let sound = index.and_then(|index| sounds.get_mut(index));
                    let name = categories.iter().rev().flatten().next();
                    if let (Some(sound), Some(name)) = (sound, name) {
                        sound.category.get_or_insert_with(|| name.clone());
                    }
                }
            },
            _ => {}
        }
    }
    if is_soundlist {
        Ok(sounds)
    } else {
        Err(SourceError::Unsupported("not a Soundpad list".into()))
    }
}

fn read_sound(tag: &BytesStart, path: PathBuf) -> Result<ImportedSound, SourceError> {
    let title = attribute(tag, "title")?.unwrap_or_else(|| title_from(&path));
    let number = |name| Ok::<_, SourceError>(attribute(tag, name)?.and_then(|n| n.parse().ok()));
    let hotkey = match number("hotkeyKey")? {
        Some(key) => hotkey(key, number("hotkeyKeyModifiers")?.unwrap_or(0)),
        None => None,
    };
    Ok(ImportedSound {
        path,
        title,
        category: None,
        hotkey,
        volume: None,
    })
}

/// Modifiers use the bits of the Windows function `RegisterHotKey`. Soundpad can also tell left
/// from right; those combinations have no equivalent here and are left out.
fn hotkey(key: u32, modifiers: u32) -> Option<String> {
    const BITS: [(u32, &str); 4] = [(2, "Ctrl"), (1, "Alt"), (4, "Shift"), (8, "Win")];
    if modifiers > 15 {
        return None;
    }
    let held = BITS.iter().filter(|(bit, _)| modifiers & bit != 0);
    let held: Vec<_> = held.map(|(_, name)| *name).collect();
    keys::combination(&held, key)
}

/// Value of an attribute, or `None` when it is missing or empty.
fn attribute(tag: &BytesStart, name: &str) -> Result<Option<String>, SourceError> {
    let Some(attribute) = tag.try_get_attribute(name).map_err(broken)? else {
        return Ok(None);
    };
    let value = attribute
        .normalized_value(XmlVersion::Implicit1_0)
        .map_err(broken)?;
    let value = value.trim();
    Ok((!value.is_empty()).then(|| value.to_owned()))
}

fn broken(error: impl std::fmt::Display) -> SourceError {
    SourceError::Other(format!("the list is damaged: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
        <Soundlist>
          <Sound hash="1-2-3" url="C:\Sounds\horn &amp; bell.mp3" artist="" title="Horn &amp; bell"
                 duration="0:02" addedOn="2025-01-01" hotkeyKey="97" hotkeyKeyModifiers="2"/>
          <Sound url="C:\Sounds\rain.wav" artist="" title="" duration="0:03"/>
          <Sound url="C:\Sounds\wind.wav" title="Wind" hotkeyKey="65" hotkeyKeyModifiers="64"/>
          <Categories>
            <Category type="1" icon="list"/>
            <Category hidden="true" icon="home">
              <Sound id="0"/><Sound id="2"/>
            </Category>
            <Category name="Weather" icon="home">
              <Sound id="1"/>
              <Category name="Storm"><Sound id="2"/></Category>
              <Sound id="99"/>
            </Category>
          </Categories>
          <Hotbar><HotbarPage/></Hotbar>
        </Soundlist>"#;

    #[test]
    fn reads_sounds_categories_and_hotkeys() {
        let sounds = parse(LIST, Path::new("")).unwrap();
        assert_eq!(sounds.len(), 3);
        assert_eq!(sounds[0].title, "Horn & bell");
        assert_eq!(sounds[0].path, Path::new(r"C:\Sounds\horn & bell.mp3"));
        assert_eq!(sounds[0].hotkey.as_deref(), Some("Ctrl+Num1"));
        assert_eq!(sounds[0].category, None);
        assert_eq!(sounds[1].category.as_deref(), Some("Weather"));
        assert_eq!(sounds[2].category.as_deref(), Some("Storm"));
        assert_eq!(sounds[2].hotkey, None);
    }

    #[test]
    fn refuses_other_files() {
        assert!(parse("<Stats><Sound hash=\"1\"/></Stats>", Path::new("")).is_err());
        assert!(parse("<Soundlist><Sound url=\"a.mp3\"", Path::new("")).is_err());
        assert!(parse("", Path::new("")).is_err());
    }
}
