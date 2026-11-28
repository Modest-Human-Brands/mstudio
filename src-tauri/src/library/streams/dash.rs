//! The parts of a DASH playlist (`.mpd`) that say which files each quality uses.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::{Manifest, Rendition};

#[derive(Clone, Default)]
struct Template {
    initialization: Option<String>,
    media: Option<String>,
}

/// What an element passes on to the elements inside it.
#[derive(Clone, Default)]
struct Level {
    base: String,
    template: Template,
    /// Files named one by one in a segment list.
    listed: Vec<String>,
    width: Option<u32>,
    height: Option<u32>,
}

#[derive(Default)]
struct Representation {
    id: String,
    bandwidth: String,
}

fn attribute(element: &BytesStart, name: &str) -> Option<String> {
    let found = element.try_get_attribute(name).ok().flatten()?;
    quick_xml::escape::unescape(&found.value)
        .ok()
        .map(|value| value.into_owned())
}

/// Joins a `BaseURL` onto the one outside it. A web address stays as it is, so
/// the files under it are never looked for.
fn join(base: &str, next: &str) -> String {
    if next.contains("://") || next.starts_with('/') {
        return next.to_string();
    }
    match base.rfind('/') {
        Some(end) => format!("{}{next}", &base[..=end]),
        None => next.to_string(),
    }
}

/// Fills in a segment template. Numbers that differ between segments become `*`.
fn expand(template: &str, representation: &Representation) -> String {
    let mut result = String::new();
    // Between each pair of dollar signs is a name, as in `$Number%05d$`.
    for (index, part) in template.split('$').enumerate() {
        if index % 2 == 0 {
            result.push_str(part);
            continue;
        }
        match part.split('%').next().unwrap_or_default() {
            "" => result.push('$'),
            "RepresentationID" => result.push_str(&representation.id),
            "Bandwidth" => result.push_str(&representation.bandwidth),
            _ => result.push('*'),
        }
    }
    result
}

/// A length such as "PT1H2M3.5S", in milliseconds.
fn length(text: &str) -> Option<i64> {
    let time = text.strip_prefix("PT")?;
    let mut seconds = 0.0;
    let mut number = String::new();
    for character in time.chars() {
        let unit = match character {
            'H' => 3600.0,
            'M' => 60.0,
            'S' => 1.0,
            other => {
                number.push(other);
                continue;
            }
        };
        seconds += number.parse::<f64>().ok()? * unit;
        number.clear();
    }
    (seconds > 0.0).then_some((seconds * 1000.0) as i64)
}

fn rendition(level: &Level, representation: &Representation) -> Rendition {
    let from_template: Vec<String> = [&level.template.initialization, &level.template.media]
        .into_iter()
        .flatten()
        .map(|template| join(&level.base, &expand(template, representation)))
        .collect();
    let files = if !from_template.is_empty() {
        from_template
    } else if !level.listed.is_empty() {
        level
            .listed
            .iter()
            .map(|file| join(&level.base, file))
            .collect()
    } else {
        // One file for the whole quality.
        vec![level.base.clone()]
    };
    Rendition {
        size: level.width.zip(level.height),
        files,
    }
}

pub fn parse(text: &str) -> Option<Manifest> {
    let mut reader = Reader::from_str(text);
    let mut manifest = Manifest::default();
    let mut levels = vec![Level::default()];
    let mut representation: Option<Representation> = None;
    // The text of the `BaseURL` being read, which can arrive in several events.
    let mut base: Option<String> = None;
    let mut seen_root = false;
    loop {
        let event = reader.read_event().ok()?;
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(element) | Event::Empty(element) => {
                let name = element.local_name();
                let name = name.as_ref();
                if !seen_root {
                    if name != "MPD" {
                        return None;
                    }
                    seen_root = true;
                    manifest.duration =
                        attribute(&element, "mediaPresentationDuration").and_then(|v| length(&v));
                }
                match name {
                    "Period" | "AdaptationSet" | "Representation" => {
                        let mut level = levels.last()?.clone();
                        let number = |name| attribute(&element, name).and_then(|v| v.parse().ok());
                        level.width = number("width").or(level.width);
                        level.height = number("height").or(level.height);
                        if name == "Representation" {
                            let found = Representation {
                                id: attribute(&element, "id").unwrap_or_default(),
                                bandwidth: attribute(&element, "bandwidth").unwrap_or_default(),
                            };
                            if empty {
                                manifest.renditions.push(rendition(&level, &found));
                            } else {
                                representation = Some(found);
                            }
                        }
                        if !empty {
                            levels.push(level);
                        }
                    }
                    "BaseURL" => base = (!empty).then(String::new),
                    "SegmentTemplate" => {
                        let template = &mut levels.last_mut()?.template;
                        template.initialization = attribute(&element, "initialization")
                            .or(template.initialization.take());
                        template.media = attribute(&element, "media").or(template.media.take());
                    }
                    "Initialization" => {
                        if let Some(file) = attribute(&element, "sourceURL") {
                            levels.last_mut()?.listed.insert(0, file);
                        }
                    }
                    "SegmentURL" => {
                        if let Some(file) = attribute(&element, "media") {
                            levels.last_mut()?.listed.push(file);
                        }
                    }
                    _ => {}
                }
            }
            Event::Text(content) => {
                if let Some(text) = &mut base {
                    text.push_str(&content.into_inner());
                }
            }
            // `&amp;` and the like.
            Event::GeneralRef(name) => {
                if let Some(text) = &mut base {
                    text.push_str(&format!("&{};", name.into_inner()));
                }
            }
            Event::End(element) => match element.local_name().as_ref() {
                "BaseURL" => {
                    if let Some(text) = base.take() {
                        let text = quick_xml::escape::unescape(text.trim()).ok()?;
                        let level = levels.last_mut()?;
                        level.base = join(&level.base, &text);
                    }
                }
                "Representation" => {
                    let level = levels.pop()?;
                    if let Some(found) = representation.take() {
                        manifest.renditions.push(rendition(&level, &found));
                    }
                }
                "Period" | "AdaptationSet" => {
                    levels.pop()?;
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    seen_root.then_some(manifest)
}