// VerseKit — companion for Star Citizen.
// Copyright (C) 2026 HoboKit contributors
//
// SPDX-License-Identifier: GPL-3.0-only
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, version 3.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! What the desk says, in English where the program does not speak Russian. The desk is written in Russian, and its
//! logic compares Russian words; they are translated only where they are drawn or read out. The table is `en.txt`, one
//! text in a line; `{}` stands for a part of its own, and `#` begins the two letters of a small button.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

use versekit_core::language::{self, Lang};

type Template = (Vec<&'static str>, &'static str);

static TABLE: LazyLock<HashMap<&'static str, &'static str>> =
    LazyLock::new(|| include_str!("en.txt").lines().filter_map(|line| line.trim_end().split_once(" = ")).collect());

/// The texts with parts of their own, the most telling first.
static TEMPLATES: LazyLock<Vec<Template>> = LazyLock::new(|| {
    let mut list: Vec<Template> =
        TABLE.iter().filter(|(ru, _)| ru.contains("{}")).map(|(ru, en)| (ru.split("{}").collect(), *en)).collect();
    list.sort_by_key(|(parts, _)| (std::cmp::Reverse(parts.concat().len()), parts.concat()));
    list
});

fn cyrillic(text: &str) -> bool {
    text.chars().any(|ch| matches!(ch, '\u{400}'..='\u{52f}'))
}

/// `text` with its first letter turned by `turn`.
fn first<I: Iterator<Item = char>>(text: &str, turn: impl Fn(char) -> I) -> String {
    let mut chars = text.chars();
    chars.next().map(|ch| turn(ch).chain(chars).collect()).unwrap_or_default()
}

/// The parts of `text` that stand where the template has its `{}`.
fn matched(text: &str, parts: &[&str]) -> Option<Vec<String>> {
    let mut rest = text.strip_prefix(parts[0])?;
    let mut found = Vec::new();
    for (at, part) in parts.iter().enumerate().skip(1) {
        let last = at + 1 == parts.len();
        let end = if last { rest.strip_suffix(part)?.len() } else { rest.find(part)? };
        found.push(rest[..end].to_string());
        rest = &rest[end + part.len()..];
    }
    Some(found)
}

fn english(text: &str) -> Option<String> {
    if let Some(en) = TABLE.get(text) {
        return Some((*en).to_string());
    }
    // The same word at the beginning of a line, or in capitals.
    if let Some(en) = TABLE.get(first(text, char::to_lowercase).as_str()) {
        return Some(first(en, char::to_uppercase));
    }
    let small = text.to_lowercase();
    if text == text.to_uppercase()
        && let Some(en) = TABLE.get(small.as_str()).or_else(|| TABLE.get(first(&small, char::to_uppercase).as_str()))
    {
        return Some(en.to_uppercase());
    }
    TEMPLATES.iter().find_map(|(parts, en)| {
        let found = matched(text, parts)?;
        let mut said = String::new();
        for (at, piece) in en.split("{}").enumerate() {
            if at > 0 {
                let own = &found[at - 1];
                said += &english(own).unwrap_or_else(|| own.clone());
            }
            said += piece;
        }
        Some(said)
    })
}

/// Whether the program speaks Russian.
pub fn russian() -> bool {
    language::current() == Lang::Ru
}

/// `text` in the language of the program. What the player wrote stays as it is.
pub fn tr(text: &str) -> Cow<'_, str> {
    if russian() || !cyrillic(text) {
        return Cow::Borrowed(text);
    }
    english(text).map_or(Cow::Borrowed(text), Cow::Owned)
}

/// The two letters of a small button named `name`.
pub fn short(letters: &str, name: &str) -> String {
    if russian() || !cyrillic(letters) {
        return letters.to_string();
    }
    let known = TABLE.get(format!("#{letters}").as_str());
    known.map_or_else(|| tr(name).chars().take(2).collect(), |en| (*en).to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// The Russian texts of a file that are neither a test nor a comment.
    fn texts(source: &str) -> Vec<&str> {
        let program = source.lines().take_while(|line| !line.starts_with("mod tests"));
        let code = program.filter(|line| !line.trim_start().starts_with("//"));
        code.flat_map(|line| line.split('"').skip(1).step_by(2)).filter(|text| cyrillic(text)).collect()
    }

    /// `{name}` written as `{}`.
    fn plain(text: &str) -> String {
        let mut pieces = text.split('{');
        let start = pieces.next().unwrap_or_default().to_string();
        pieces.fold(start, |all, piece| all + "{}" + piece.split_once('}').map_or("", |(_, rest)| rest))
    }

    fn walk(value: &Value, key: &str, missing: &mut Vec<String>) {
        match value {
            Value::String(text) if cyrillic(text) => {
                // Two letters written like a word are taken from the English word itself.
                let of_word = key == "ab" && text.chars().nth(1).is_some_and(char::is_lowercase);
                let asked = if key == "ab" { format!("#{text}") } else { text.clone() };
                if !of_word && !TABLE.contains_key(asked.as_str()) {
                    missing.push(asked);
                }
            }
            Value::Array(list) => list.iter().for_each(|one| walk(one, key, missing)),
            Value::Object(map) => map.iter().for_each(|(key, one)| walk(one, key, missing)),
            _ => {}
        }
    }

    #[test]
    fn every_text_of_the_desk_has_its_english_one() {
        let sources = [
            include_str!("boxes.rs"),
            include_str!("decor.rs"),
            include_str!("draw.rs"),
            include_str!("edit.rs"),
            include_str!("holo.rs"),
            include_str!("live.rs"),
            include_str!("page.rs"),
            include_str!("page/foot.rs"),
            include_str!("paint.rs"),
            include_str!("reach.rs"),
            include_str!("state.rs"),
            include_str!("tabs.rs"),
        ];
        let mut missing: Vec<String> = sources
            .iter()
            .flat_map(|source| texts(source))
            // A piece that is put together with another one stands in a text with parts.
            .filter(|text| !TEMPLATES.iter().any(|(parts, _)| parts.contains(text)))
            .filter(|text| !TABLE.contains_key(plain(text).as_str()))
            .map(str::to_string)
            .collect();
        walk(&serde_json::from_str(include_str!("data.json")).unwrap(), "", &mut missing);
        assert!(missing.is_empty(), "without an English text in en.txt: {missing:#?}");
        let parts = |text: &str| text.matches("{}").count();
        let odd: Vec<_> = TABLE.iter().filter(|(ru, en)| cyrillic(en) || parts(ru) != parts(en)).collect();
        assert!(odd.is_empty(), "{odd:?}");
    }

    #[test]
    fn a_text_with_parts_in_capitals_or_at_the_beginning_of_a_line_is_found() {
        for (ru, en) in [
            ("НЕТ ЩИТА: ПЕРЕД", "NO SHIELD: FRONT"),
            ("Наведение", "Aligning"),
            ("Двери: нужно 6 × 4 мм", "Doors: needs 6 × 4 mm"),
            ("120 м/с", "120 m/s"),
            ("Закреплено: Бой", "Pinned: Combat"),
        ] {
            assert_eq!(english(ru).as_deref(), Some(en), "{ru}");
        }
        assert_eq!(english("Моя вкладка"), None);
    }
}
