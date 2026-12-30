//! The user's notes: one folder of Markdown files, one file for each project.
//!
//! These files can be the only copy of what someone wrote, and other programs edit them too. So a
//! change touches single lines and keeps every other byte, a file is only written if it is still
//! the version that was read, and it is replaced in one step. The interface names files relative to
//! the folder; `resolve` makes sure that they are in it.

use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, OpenOptions},
    hash::{DefaultHasher, Hash, Hasher},
    io::Write,
    ops::Range,
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicU32, Ordering},
        Mutex, MutexGuard,
    },
};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, Kind, Result};

const PROJECTS: [&str; 2] = ["Projects", "Projeler"];
const IDEAS: [&str; 2] = ["Ideas", "Fikirler"];
const IDEA_FILES: [&str; 2] = ["Ideas.md", "Fikirler.md"];
const BOM: char = '\u{feff}';

/// Serialises everything that reads a file and then writes it.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lang {
    En,
    Tr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Active,
    Waiting,
    Maintenance,
    Done,
}

impl Status {
    const NAMES: [(Status, &'static str, &'static str); 4] = [
        (Status::Active, "active", "aktif"),
        (Status::Waiting, "waiting", "beklemede"),
        (Status::Maintenance, "maintenance", "bakım"),
        (Status::Done, "done", "bitti"),
    ];

    fn read(text: &str) -> Option<(Self, Lang)> {
        let text = fold(text);
        Self::NAMES.iter().find_map(|(status, en, tr)| {
            if text == *en {
                Some((*status, Lang::En))
            } else {
                (text == fold(tr)).then_some((*status, Lang::Tr))
            }
        })
    }

    fn name(self, lang: Lang) -> &'static str {
        let (_, en, tr) = Self::NAMES[self as usize];
        match lang {
            Lang::En => en,
            Lang::Tr => tr,
        }
    }
}

/// For comparing words: "BAKIM", "Bakım" and "bakim" are the same one.
fn fold(text: &str) -> String {
    let text = text.trim().to_lowercase();
    text.replace('\u{307}', "").replace('ı', "i")
}

/// What the interface may change. The other fields are read only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    Status,
    Next,
    Repo,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    /// The file, relative to the notes folder.
    pub id: String,
    pub name: String,
    pub version: String,
    /// `None` if it is empty or not known.
    pub status: Option<Status>,
    pub next: String,
    pub repo: String,
    pub url: String,
    pub extra_hours: f64,
    /// Written in a way that is left alone, such as over several lines.
    pub locked: Vec<Field>,
}

#[derive(Debug, Serialize)]
pub struct Problem {
    pub name: String,
    pub error: AppError,
}

#[derive(Debug, Default, Serialize)]
pub struct Board {
    pub projects: Vec<Project>,
    pub problems: Vec<Problem>,
}

#[derive(Debug, Serialize)]
pub struct NoteText {
    pub text: String,
    pub version: String,
}

// ---- Front matter

/// Offsets of the lines between the two `---`, and of what follows.
struct Front {
    fields: Range<usize>,
    body: usize,
}

fn front(text: &str) -> Option<Front> {
    let mut at = if text.starts_with(BOM) { BOM.len_utf8() } else { 0 };
    let mut lines = text[at..].split_inclusive('\n');
    let first = lines.next()?;
    if first.trim_end() != "---" {
        return None;
    }
    at += first.len();
    let start = at;
    let (mut has_field, mut has_other) = (false, false);
    for line in lines {
        if line.trim_end() == "---" {
            // A text between two rulers is not a list of fields.
            return (has_field || !has_other).then_some(Front {
                fields: start..at,
                body: at + line.len(),
            });
        }
        has_field |= split_field(line).is_some();
        has_other |= !line.trim().is_empty() && !line.starts_with('#');
        at += line.len();
    }
    None
}

/// Name and the offset of what follows the colon.
fn split_field(line: &str) -> Option<(&str, usize)> {
    if line.starts_with([' ', '\t', '#', '-']) {
        return None;
    }
    let colon = line.find(':')?;
    let rest = &line[colon + 1..];
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let name = line[..colon].trim_end().trim_matches(['"', '\'']);
    (!name.is_empty()).then_some((name, colon + 1))
}

/// A value on one line. `range` is what a new one replaces, with `before` and `after` around it.
#[derive(Debug, Default)]
struct Scalar {
    text: String,
    quoted: bool,
    range: Range<usize>,
    before: &'static str,
    after: &'static str,
}

enum Value {
    Scalar(Scalar),
    Other,
}

fn find_field(text: &str, front: &Front, name: &str) -> Option<Value> {
    let mut at = front.fields.start;
    let mut lines = text[front.fields.clone()].split_inclusive('\n').peekable();
    let mut found = None;
    while let Some(line) = lines.next() {
        let start = at;
        at += line.len();
        let Some((key, value)) = split_field(line) else {
            continue;
        };
        if !key.eq_ignore_ascii_case(name) {
            continue;
        }
        if found.is_some() {
            // Nobody can say which one counts.
            return Some(Value::Other);
        }
        let mut rest = lines.clone().skip_while(|l| l.trim().is_empty());
        let continues = rest.next().is_some_and(|l| l.starts_with([' ', '\t', '-']));
        found = Some(match read_scalar(line[value..].trim_end_matches(['\r', '\n'])) {
            Some(mut scalar) if !continues => {
                scalar.range = start + value + scalar.range.start..start + value + scalar.range.end;
                Value::Scalar(scalar)
            }
            _ => Value::Other,
        });
    }
    found
}

fn read_scalar(raw: &str) -> Option<Scalar> {
    let lead = raw.len() - raw.trim_start().len();
    let rest = &raw[lead..];
    if rest.is_empty() || (rest.starts_with('#') && lead > 0) {
        return Some(Scalar {
            range: 0..lead,
            before: " ",
            after: if rest.is_empty() { "" } else { " " },
            ..Scalar::default()
        });
    }
    let first = rest.chars().next()?;
    let (text, len) = match first {
        '"' => read_double(rest)?,
        '\'' => read_single(rest)?,
        '[' | ']' | '{' | '}' | '|' | '>' | '&' | '*' | '!' | '%' | '@' | '`' | '#' | ',' => return None,
        _ if ["-", "?"].contains(&rest.split_whitespace().next()?) => return None,
        _ => {
            let comment = rest
                .match_indices('#')
                .map(|(i, _)| i)
                .find(|&i| rest[..i].ends_with([' ', '\t']));
            let text = rest[..comment.unwrap_or(rest.len())].trim_end();
            let value = if matches!(text, "~" | "null" | "Null" | "NULL") {
                ""
            } else {
                text
            };
            (value.to_owned(), text.len())
        }
    };
    let tail = &rest[len..];
    let ends =
        tail.trim().is_empty() || (tail.starts_with([' ', '\t']) && tail.trim_start().starts_with('#'));
    // The interface edits single lines.
    if !ends || text.contains(['\n', '\r']) {
        return None;
    }
    Some(Scalar {
        text,
        quoted: first == '"',
        range: lead..lead + len,
        ..Scalar::default()
    })
}

/// Text and length of a value in single quotes, where `''` stands for one.
fn read_single(raw: &str) -> Option<(String, usize)> {
    let mut text = String::new();
    let mut chars = raw.char_indices().skip(1).peekable();
    while let Some((i, c)) = chars.next() {
        if c != '\'' {
            text.push(c);
        } else if chars.next_if(|(_, c)| *c == '\'').is_some() {
            text.push('\'');
        } else {
            return Some((text, i + 1));
        }
    }
    None
}

fn read_double(raw: &str) -> Option<(String, usize)> {
    let mut text = String::new();
    let mut chars = raw.char_indices().skip(1);
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((text, i + 1)),
            '\\' => {
                let digits = match chars.next()?.1 {
                    c @ ('"' | '\\' | '/' | ' ') => {
                        text.push(c);
                        continue;
                    }
                    't' => {
                        text.push('\t');
                        continue;
                    }
                    'x' => 2,
                    'u' => 4,
                    'U' => 8,
                    _ => return None,
                };
                let code: String = chars.by_ref().take(digits).map(|(_, c)| c).collect();
                if code.len() != digits {
                    return None;
                }
                text.push(char::from_u32(u32::from_str_radix(&code, 16).ok()?)?);
            }
            c => text.push(c),
        }
    }
    None
}

/// Quotes a value that YAML would read as something else than this text.
fn write_scalar(text: &str, quoted: bool) -> String {
    const WORDS: [&str; 10] = ["true", "false", "yes", "no", "on", "off", "null", "y", "n", "~"];
    let plain = !quoted
        && !text.is_empty()
        && text.trim() == text
        && !text.contains(|c: char| ":#\"'\\".contains(c) || needs_escape(c))
        && !text.starts_with(|c: char| c.is_ascii_digit() || "-+.?[]{},&*!|>%@`=~<".contains(c))
        && !WORDS.contains(&text.to_ascii_lowercase().as_str());
    if plain {
        return text.to_owned();
    }
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\t' => out.push_str("\\t"),
            c if needs_escape(c) => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn needs_escape(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | BOM)
}

fn newline(text: &str) -> &'static str {
    match text.find('\n') {
        Some(i) if text[..i].ends_with('\r') => "\r\n",
        _ => "\n",
    }
}

fn scalar(text: &str, names: &[&str]) -> Option<String> {
    let front = front(text)?;
    names.iter().find_map(|n| match find_field(text, &front, n)? {
        Value::Scalar(s) => Some(s.text),
        Value::Other => None,
    })
}

/// Changes one line, or adds one. `names` are the names the field can have; `new` is for adding it.
fn set_field(text: &str, names: &[&str], new: &str, value: &str) -> Result<String> {
    if value.contains(['\n', '\r']) {
        return Err(AppError::new(Kind::Invalid, "more than one line"));
    }
    let end = newline(text);
    let Some(front) = front(text) else {
        let at = if text.starts_with(BOM) { BOM.len_utf8() } else { 0 };
        let (bom, rest) = text.split_at(at);
        let value = write_scalar(value, false);
        return Ok(format!("{bom}---{end}{new}: {value}{end}---{end}{rest}"));
    };
    let found = (names.iter()).find_map(|n| Some((n, find_field(text, &front, n)?)));
    let (range, line) = match found {
        Some((name, Value::Other)) => return Err(AppError::new(Kind::NotEditable, *name)),
        Some((_, Value::Scalar(s))) if s.text == value => return Ok(text.to_owned()),
        Some((_, Value::Scalar(s))) => {
            let value = write_scalar(value, s.quoted);
            (s.range, format!("{}{value}{}", s.before, s.after))
        }
        None => {
            let at = front.fields.end;
            (at..at, format!("{new}: {}{end}", write_scalar(value, false)))
        }
    };
    Ok(format!("{}{line}{}", &text[..range.start], &text[range.end..]))
}

/// The language the fields of a file are written in.
fn language(text: &str) -> Option<Lang> {
    let front = front(text)?;
    let has = |name: &str| find_field(text, &front, name).is_some();
    match scalar(text, &["type"]).map(|t| fold(&t)).as_deref() {
        Some("proje") => Some(Lang::Tr),
        Some("project") => Some(Lang::En),
        _ if has("sonraki") || has("ek_saat") => Some(Lang::Tr),
        _ if has("next") || has("extra_hours") => Some(Lang::En),
        _ => Status::read(&scalar(text, &["status"])?).map(|(_, lang)| lang),
    }
}

// ---- Files

fn version_of(text: &str) -> String {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn gone(e: std::io::Error, name: &str) -> AppError {
    match e.kind() {
        std::io::ErrorKind::NotFound => AppError::new(Kind::FileGone, name),
        _ => AppError::new(Kind::Other, format!("{name}: {e}")),
    }
}

fn outside(name: &str) -> AppError {
    AppError::new(Kind::Invalid, format!("{name}: not in the notes folder"))
}

/// The real place of something in the notes folder, after following links.
fn inside(root: &Path, relative: &str) -> Result<PathBuf> {
    let root = root
        .canonicalize()
        .map_err(|e| gone(e, &root.to_string_lossy()))?;
    let path = root
        .join(relative)
        .canonicalize()
        .map_err(|e| gone(e, relative))?;
    if path.starts_with(&root) {
        Ok(path)
    } else {
        Err(outside(relative))
    }
}

fn is_note(name: &str) -> bool {
    !name.starts_with('.')
        && Path::new(name)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("md"))
}

/// Only what this module lists can be named: projects, and notes about ideas.
fn resolve(root: &Path, id: &str) -> Result<PathBuf> {
    let mut parts = Vec::new();
    for part in Path::new(id).components() {
        match part {
            Component::Normal(p) => parts.push(p.to_str().ok_or_else(|| outside(id))?),
            _ => return Err(outside(id)),
        }
    }
    let known = match parts[..] {
        [folder, _] => PROJECTS.contains(&folder) || IDEAS.contains(&folder),
        [folder, _, _] => PROJECTS.contains(&folder),
        _ => false,
    };
    let hidden = parts.iter().any(|p| p.starts_with('.'));
    // On Windows, a colon names another stream of the same file.
    if !known || hidden || !is_note(parts[parts.len() - 1]) || (cfg!(windows) && id.contains(':')) {
        return Err(outside(id));
    }
    inside(root, id)
}

fn read_text(path: &Path, name: &str) -> Result<String> {
    let bytes = fs::read(path).map_err(|e| gone(e, name))?;
    String::from_utf8(bytes).map_err(|_| AppError::new(Kind::NotText, name))
}

/// Reads a file that is about to be changed, if it is still the version the user saw.
fn read_version(path: &Path, name: &str, version: &str) -> Result<String> {
    let text = read_text(path, name)?;
    if version_of(&text) == version {
        Ok(text)
    } else {
        Err(AppError::new(Kind::Outdated, name))
    }
}

/// Puts `new` in place of `old`. `path` must be the real file, not a link to it.
fn replace(path: &Path, name: &str, old: &str, new: &str) -> Result<()> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    if old == new {
        return Ok(());
    }
    let failed = |e| gone(e, name);
    // Replacing a file would get around its protection.
    if fs::metadata(path).map_err(failed)?.permissions().readonly() {
        let e = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        return Err(gone(e, name));
    }
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".budak-{}-{count}.tmp", std::process::id()));
    let write = || {
        // A copy first: it has the permissions, and on macOS the tags, of the original.
        fs::copy(path, &tmp).map_err(failed)?;
        let mut file = OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(&tmp)
            .map_err(failed)?;
        file.write_all(new.as_bytes()).map_err(failed)?;
        file.sync_all().map_err(failed)?;
        // Another program may have saved in the meantime.
        read_version(path, name, &version_of(old))?;
        fs::rename(&tmp, path).map_err(failed)
    };
    write().inspect_err(|_| drop(fs::remove_file(&tmp)))
}

fn create(path: &Path, name: &str, text: &str) -> Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => AppError::new(Kind::FileExists, name),
            _ => gone(e, name),
        })?;
    let done = file.write_all(text.as_bytes()).and_then(|()| file.sync_all());
    // Half a file would be in the way of the next try.
    done.map_err(|e| {
        let _ = fs::remove_file(path);
        gone(e, name)
    })
}

/// The first of `names` that exists, or else a new folder with the English name.
fn folder(root: &Path, names: [&'static str; 2]) -> Result<&'static str> {
    if let Some(name) = names.into_iter().find(|n| root.join(n).is_dir()) {
        inside(root, name)?;
        return Ok(name);
    }
    fs::create_dir(root.join(names[0])).map_err(|e| gone(e, &root.to_string_lossy()))?;
    Ok(names[0])
}

/// Names in a folder that are not hidden, in order.
fn names_in(path: &Path) -> std::io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(path)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if !name.starts_with('.') {
            names.push(name);
        }
    }
    names.sort_by_key(|n| n.to_lowercase());
    Ok(names)
}

/// The name without `.md`.
fn stem(name: &str) -> String {
    let file = name.rsplit('/').next().unwrap_or(name);
    file[..file.len().saturating_sub(3)].to_owned()
}

/// These end up as file names, also on another computer.
fn check_name(name: &str) -> Result<()> {
    let device = name.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    let numbered = |p: &str| {
        let rest = device.strip_prefix(p);
        rest.is_some_and(|n| n.len() == 1 && n != "0" && n.as_bytes()[0].is_ascii_digit())
    };
    let bad = name.is_empty()
        || name.len() > 200
        || name.contains(|c: char| "/\\:*?\"<>|".contains(c) || c.is_control())
        || name.starts_with(|c: char| c == '.' || c.is_whitespace())
        || name.ends_with(|c: char| c == '.' || c.is_whitespace())
        || ["CON", "PRN", "AUX", "NUL"].contains(&device.as_str())
        || numbered("COM")
        || numbered("LPT");
    if bad {
        Err(AppError::new(Kind::FileName, name))
    } else {
        Ok(())
    }
}

// ---- Projects

fn project(id: &str, text: &str) -> Project {
    let front = front(text);
    let mut locked = Vec::new();
    let mut read = |field: Option<Field>, names: &[&str]| {
        let front = front.as_ref()?;
        match names.iter().find_map(|n| find_field(text, front, n))? {
            Value::Scalar(s) => Some(s.text),
            Value::Other => {
                locked.extend(field);
                None
            }
        }
    };
    let status = read(Some(Field::Status), &["status"]).and_then(|s| Some(Status::read(&s)?.0));
    let next = read(Some(Field::Next), &["next", "sonraki"]).unwrap_or_default();
    let repo = read(Some(Field::Repo), &["repo"]).unwrap_or_default();
    let url = read(None, &["url"]).unwrap_or_default();
    let hours = read(None, &["extra_hours", "ek_saat"]).unwrap_or_default();
    let hours = hours.trim().replace(',', ".").parse().unwrap_or(0.0);
    Project {
        id: id.to_owned(),
        name: stem(id),
        version: version_of(text),
        status,
        next,
        repo,
        url,
        extra_hours: if f64::is_finite(hours) && hours > 0.0 {
            hours
        } else {
            0.0
        },
        locked,
    }
}

fn is_project(text: &str, nested: bool) -> bool {
    let kind = front(text).and_then(|f| find_field(text, &f, "type"));
    match kind {
        None => !nested,
        Some(Value::Other) => false,
        Some(Value::Scalar(s)) if s.text.is_empty() => !nested,
        Some(Value::Scalar(s)) => ["project", "proje"].contains(&fold(&s.text).as_str()),
    }
}

/// Calls `found` with every project. One bad file must not hide the others.
fn each_project(root: &Path, problems: &mut Vec<Problem>, mut found: impl FnMut(&str, &str)) -> Result<()> {
    let real = inside(root, "")?;
    let mut problem = |name: &str, error| {
        problems.push(Problem {
            name: name.to_owned(),
            error,
        });
    };
    let mut files: Vec<(String, bool)> = Vec::new();
    for top in PROJECTS.into_iter().filter(|n| real.join(n).is_dir()) {
        let mut folders = vec![(top.to_owned(), false)];
        while let Some((folder, nested)) = folders.pop() {
            let names = inside(root, &folder).and_then(|p| names_in(&p).map_err(|e| gone(e, &folder)));
            for name in names.unwrap_or_else(|e| (problem(&folder, e), Vec::new()).1) {
                let id = format!("{folder}/{name}");
                if real.join(&id).is_dir() {
                    if !nested {
                        folders.push((id, true));
                    }
                } else if is_note(&name) {
                    files.push((id, nested));
                }
            }
        }
    }
    let mut seen = HashSet::new();
    for (id, nested) in files {
        let text = resolve(root, &id).and_then(|path| {
            // On a disk that ignores case, or through a link, a file can be found twice.
            if seen.insert(path.clone()) {
                read_text(&path, &id).map(Some)
            } else {
                Ok(None)
            }
        });
        match text {
            Ok(Some(text)) if is_project(&text, nested) => found(&id, &text),
            Ok(_) => {}
            Err(e) => problem(&id, e),
        }
    }
    Ok(())
}

pub fn board(root: &Path) -> Result<Board> {
    let mut board = Board::default();
    let projects = &mut board.projects;
    each_project(root, &mut board.problems, |id, text| {
        projects.push(project(id, text));
    })?;
    board.projects.sort_by_key(|p| p.name.to_lowercase());
    Ok(board)
}

/// The language most projects are written in.
fn folder_language(root: &Path) -> Result<Lang> {
    let mut turkish = 0;
    each_project(root, &mut Vec::new(), |_, text| match language(text) {
        Some(Lang::Tr) => turkish += 1,
        Some(Lang::En) => turkish -= 1,
        None => {}
    })?;
    Ok(if turkish > 0 { Lang::Tr } else { Lang::En })
}

pub fn create_project(root: &Path, name: &str, repo: Option<&str>, status: Status) -> Result<Project> {
    let _guard = lock();
    add_project(root, name, repo, status, "")
}

fn add_project(root: &Path, name: &str, repo: Option<&str>, status: Status, body: &str) -> Result<Project> {
    check_name(name)?;
    let repo = repo.unwrap_or("").trim();
    if repo.contains(['\n', '\r']) {
        return Err(AppError::new(Kind::Invalid, "more than one line"));
    }
    let mut taken = false;
    each_project(root, &mut Vec::new(), |id, _| {
        taken |= stem(id).to_lowercase() == name.to_lowercase();
    })?;
    if taken {
        return Err(AppError::new(Kind::FileExists, name));
    }
    let lang = folder_language(root)?;
    let folder = folder(root, PROJECTS)?;
    let id = format!("{folder}/{name}.md");
    let (kind, next, hours) = match lang {
        Lang::En => ("project", "next", "extra_hours"),
        Lang::Tr => ("proje", "sonraki", "ek_saat"),
    };
    let status = status.name(lang);
    let repo = if repo.is_empty() {
        String::new()
    } else {
        format!(" {}", write_scalar(repo, false))
    };
    let mut text = format!(
        "---\ntype: {kind}\nstatus: {status}\n{next}:\nrepo:{repo}\nurl:\n{hours}:\n---\n\n# {name}\n"
    );
    if !body.is_empty() {
        text.push_str(&format!("\n{body}\n"));
    }
    create(&inside(root, folder)?.join(format!("{name}.md")), &id, &text)?;
    Ok(project(&id, &text))
}

pub fn set_project_field(root: &Path, id: &str, version: &str, field: Field, value: &str) -> Result<Project> {
    let _guard = lock();
    let path = resolve(root, id)?;
    let old = read_version(&path, id, version)?;
    let lang = |own: Option<Lang>| {
        own.or_else(|| language(&old))
            .map_or_else(|| folder_language(root), Ok)
    };
    let new = match field {
        Field::Status => {
            let status = Status::NAMES.iter().find(|(_, name, _)| *name == value);
            let (status, ..) = status.ok_or_else(|| AppError::new(Kind::Invalid, value))?;
            let now = scalar(&old, &["status"]).and_then(|s| Status::read(&s));
            if now.is_some_and(|(now, _)| now == *status) {
                return Ok(project(id, &old));
            }
            let name = status.name(lang(now.map(|(_, lang)| lang))?);
            set_field(&old, &["status"], "status", name)?
        }
        Field::Next => {
            let new = match lang(None)? {
                Lang::En => "next",
                Lang::Tr => "sonraki",
            };
            set_field(&old, &["next", "sonraki"], new, value)?
        }
        Field::Repo => set_field(&old, &["repo"], "repo", value)?,
    };
    replace(&path, id, &old, &new)?;
    Ok(project(id, &new))
}

// ---- The text below the fields

/// Where the text starts. Empty lines after the fields are kept, but not shown.
fn body_start(text: &str) -> usize {
    let Some(front) = front(text) else {
        return if text.starts_with(BOM) { BOM.len_utf8() } else { 0 };
    };
    let blank = text[front.body..]
        .split_inclusive('\n')
        .take_while(|l| l.trim().is_empty());
    front.body + blank.map(str::len).sum::<usize>()
}

/// Lines and how each of them ends.
fn split_lines(text: &str) -> Vec<(&str, &str)> {
    let mut lines = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find(['\n', '\r']).unwrap_or(rest.len());
        let len = match &rest[end..] {
            e if e.starts_with("\r\n") => 2,
            e => e.len().min(1),
        };
        lines.push((&rest[..end], &rest[end..end + len]));
        rest = &rest[end + len..];
    }
    lines
}

/// The interface only knows `\n`. Lines that did not change keep the ending they had.
fn with_endings(old: &str, new: &str) -> String {
    let (before, after) = (split_lines(old), split_lines(new));
    let same = |a: &(&str, &str), b: &(&str, &str)| a.0 == b.0 && a.1.is_empty() == b.1.is_empty();
    let start = before.iter().zip(&after).take_while(|(a, b)| same(a, b)).count();
    let end = before[start..]
        .iter()
        .rev()
        .zip(after[start..].iter().rev())
        .take_while(|(a, b)| same(a, b))
        .count();
    let ending = newline(old);
    let mut out = String::new();
    for (i, (line, end_of_line)) in after.iter().enumerate() {
        out.push_str(line);
        if i < start {
            out.push_str(before[i].1);
        } else if i >= after.len() - end {
            out.push_str(before[before.len() - (after.len() - i)].1);
        } else if !end_of_line.is_empty() {
            out.push_str(ending);
        }
    }
    out
}

pub fn read_note(root: &Path, id: &str) -> Result<NoteText> {
    let text = read_text(&resolve(root, id)?, id)?;
    let body = &text[body_start(&text)..];
    Ok(NoteText {
        text: body.replace("\r\n", "\n").replace('\r', "\n"),
        version: version_of(&text),
    })
}

/// Returns the new version.
pub fn save_note(root: &Path, id: &str, version: &str, body: &str) -> Result<String> {
    let _guard = lock();
    let path = resolve(root, id)?;
    let old = read_version(&path, id, version)?;
    let (head, old_body) = old.split_at(body_start(&old));
    let mut new = head.to_owned();
    // A file can end right after the fields.
    if front(&old).is_some() && !body.is_empty() && !head.ends_with('\n') {
        new.push_str(newline(&old));
    }
    let ends_like = if old_body.is_empty() { head } else { old_body };
    new.push_str(&if old_body.is_empty() {
        body.replace('\n', newline(ends_like))
    } else {
        with_endings(old_body, body)
    });
    replace(&path, id, &old, &new)?;
    Ok(version_of(&new))
}

/// What was typed and is not saved yet.
#[derive(Debug, Clone, Deserialize)]
pub struct Draft {
    version: String,
    text: Option<String>,
    next: Option<String>,
}

type Drafts = BTreeMap<(PathBuf, String), Draft>;
static DRAFTS: Mutex<Drafts> = Mutex::new(BTreeMap::new());

/// Remembers a draft in case the app is closed before the interface saves it.
pub fn hold(root: &Path, id: String, draft: Option<Draft>) {
    let mut drafts = DRAFTS.lock().unwrap_or_else(|e| e.into_inner());
    let key = (root.to_owned(), id);
    match draft {
        Some(draft) => drafts.insert(key, draft),
        None => drafts.remove(&key),
    };
}

/// When the app closes. The interface keeps what cannot be saved for the next start.
pub fn save_drafts() {
    let drafts = std::mem::take(&mut *DRAFTS.lock().unwrap_or_else(|e| e.into_inner()));
    for ((root, id), mut draft) in drafts {
        if let Some(next) = draft.next {
            if let Ok(p) = set_project_field(&root, &id, &draft.version, Field::Next, next.trim()) {
                draft.version = p.version;
            }
        }
        if let Some(text) = draft.text {
            let _ = save_note(&root, &id, &draft.version, &text);
        }
    }
}

// ---- Ideas

#[derive(Debug, Serialize)]
pub struct Ideas {
    pub groups: Vec<Group>,
    /// Longer notes, one file each.
    pub notes: Vec<IdeaNote>,
    /// Empty while there is no file.
    pub version: String,
}

#[derive(Debug, Serialize)]
pub struct Group {
    pub title: String,
    pub ideas: Vec<Idea>,
}

#[derive(Debug, Serialize)]
pub struct Idea {
    /// Valid only together with the version.
    pub line: usize,
    pub date: Option<String>,
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct IdeaNote {
    pub id: String,
    pub name: String,
}

/// What it takes to bring a deleted idea back.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Removed {
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct Removal {
    pub ideas: Ideas,
    pub removed: Removed,
}

/// A part of the file that matters here; the rest is skipped. Numbers are lines.
#[derive(Debug, PartialEq, Eq)]
enum Block {
    Heading(usize, String),
    /// Includes the indented lines below it.
    Item(Range<usize>, String),
    /// A `-` with nothing after it.
    Empty(usize),
}

/// Length and character of the fence a code block starts with.
fn fence(line: &str) -> Option<(char, usize)> {
    let c = line.chars().next().filter(|c| "`~".contains(*c))?;
    let len = line.chars().take_while(|x| *x == c).count();
    // Three backticks can also be code within a line.
    (len >= 3 && !(c == '`' && line[len..].contains('`'))).then_some((c, len))
}

fn blocks(text: &str) -> Vec<Block> {
    let skipped = front(text).map_or(0, |f| f.body);
    let first = text[..skipped].split_inclusive('\n').count();
    let mut found: Vec<Block> = Vec::new();
    let mut code: Option<(char, usize)> = None;
    let mut in_comment = false;
    // Whether indented lines still belong to the last item.
    let mut in_item = false;
    for (i, line) in text[skipped..].lines().enumerate() {
        let i = i + first;
        let line = line.trim_start_matches(BOM);
        let trimmed = line.trim();
        let indented = line.starts_with([' ', '\t']);
        if in_comment {
            in_comment = !trimmed.contains("-->");
            continue;
        }
        let is_code = code.is_some();
        if let Some((c, len)) = code {
            if fence(trimmed).is_some_and(|(x, n)| x == c && n >= len) && trimmed.chars().all(|x| x == c) {
                code = None;
            }
        } else if let Some(start) = fence(trimmed) {
            code = Some(start);
            in_item &= indented;
        }
        if is_code || code.is_some() || (in_item && indented && !trimmed.is_empty()) {
            if let (true, Some(Block::Item(range, text))) = (in_item, found.last_mut()) {
                range.end = i + 1;
                text.push('\n');
                text.push_str(trimmed);
            }
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        in_item = false;
        if trimmed.starts_with("<!--") {
            in_comment = !trimmed.contains("-->");
            continue;
        }
        let marks = trimmed.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        let is_rule = marks.len() >= 3 && ["-", "*", "_"].iter().any(|m| marks.replace(m, "").is_empty());
        if indented || is_rule {
            continue;
        }
        let level = line.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&level) && line[level..].starts_with([' ', '\t']) {
            let title = line[level..].trim().trim_end_matches('#').trim_end();
            found.push(Block::Heading(i, title.to_owned()));
        } else if ["-", "*", "+"].contains(&trimmed) {
            found.push(Block::Empty(i));
        } else if ["- ", "* ", "+ "].iter().any(|m| line.starts_with(m)) {
            found.push(Block::Item(i..i + 1, line[2..].trim().to_owned()));
            in_item = true;
        }
    }
    found
}

/// Without comments, and with `[[Name]]` as plain text.
fn readable(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("<!--") {
        let Some(len) = rest[start..].find("-->") else {
            break;
        };
        out.push_str(&rest[..start]);
        rest = &rest[start + len + 3..];
    }
    let text = out + rest;
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(start) = rest.find("[[") {
        let Some(len) = rest[start..].find("]]") else {
            break;
        };
        let link = &rest[start + 2..start + len];
        out.push_str(&rest[..start]);
        out.push_str(link.split_once('|').map_or(link, |(_, shown)| shown));
        rest = &rest[start + len + 2..];
    }
    (out + rest).trim().to_owned()
}

fn is_date(text: &str) -> bool {
    let shape = |(i, c): (usize, char)| {
        if i == 4 || i == 7 {
            c == '-'
        } else {
            c.is_ascii_digit()
        }
    };
    text.len() == 10 && text.chars().enumerate().all(shape)
}

/// Takes the date off the beginning.
fn split_date(text: &str) -> (Option<&str>, &str) {
    let Some((date, rest)) = text.split_at_checked(10).filter(|(d, _)| is_date(d)) else {
        return (None, text);
    };
    let idea = rest.trim_start_matches([',', ':', ' ', '\t']);
    if idea.is_empty() || idea.len() == rest.len() {
        (None, text)
    } else {
        (Some(date), idea)
    }
}

fn idea_file(root: &Path) -> Result<Option<(&'static str, PathBuf)>> {
    let real = inside(root, "")?;
    let name = IDEA_FILES.into_iter().find(|n| real.join(n).is_file());
    name.map(|n| Ok((n, inside(root, n)?))).transpose()
}

pub fn ideas(root: &Path) -> Result<Ideas> {
    let text = match idea_file(root)? {
        Some((name, path)) => Some(read_text(&path, name)?),
        None => None,
    };
    let mut groups = vec![Group {
        title: String::new(),
        ideas: Vec::new(),
    }];
    for block in blocks(text.as_deref().unwrap_or("")) {
        match block {
            Block::Heading(_, title) => groups.push(Group {
                title,
                ideas: Vec::new(),
            }),
            Block::Item(range, text) => {
                let (date, idea) = split_date(&text);
                let idea = Idea {
                    line: range.start,
                    date: date.map(str::to_owned),
                    text: readable(idea),
                };
                groups.last_mut().expect("there is always one").ideas.push(idea);
            }
            Block::Empty(_) => {}
        }
    }
    groups.retain(|g| !g.ideas.is_empty());

    let mut notes = Vec::new();
    for folder in IDEAS.into_iter().filter(|n| root.join(n).is_dir()) {
        let names = names_in(&inside(root, folder)?).map_err(|e| gone(e, folder))?;
        notes.extend(names.iter().filter(|n| is_note(n)).map(|n| IdeaNote {
            id: format!("{folder}/{n}"),
            name: stem(n),
        }));
    }
    Ok(Ideas {
        groups,
        notes,
        version: text.map(|t| version_of(&t)).unwrap_or_default(),
    })
}

/// Puts a line at the end of the list of new ideas.
fn with_idea(text: &str, line: &str, title: &str) -> String {
    let end = newline(text);
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let found = blocks(text);
    let is_new = |b: &Block| matches!(b, Block::Heading(_, t) if ["new", "yeni"].contains(&fold(t).as_str()));
    let Some(at) = found.iter().position(is_new) else {
        let gap = match text {
            "" => "",
            t if t.ends_with('\n') => end,
            _ => &format!("{end}{end}"),
        };
        return format!("{text}{gap}## {title}{end}{end}{line}{end}");
    };
    let Block::Heading(heading, _) = found[at] else {
        unreachable!()
    };
    let section = || {
        found[at + 1..]
            .iter()
            .take_while(|b| !matches!(b, Block::Heading(..)))
    };
    let join = |lines: &[&str]| lines.concat();
    if let Some(i) = section().find_map(|b| match b {
        Block::Empty(i) => Some(*i),
        _ => None,
    }) {
        let ending = &lines[i][lines[i].trim_end_matches(['\r', '\n']).len()..];
        return format!("{}{line}{ending}{}", join(&lines[..i]), join(&lines[i + 1..]));
    }
    let last = section().filter_map(|b| match b {
        Block::Item(range, _) => Some(range.end),
        _ => None,
    });
    let (at, gap) = match last.last() {
        Some(at) => (at, ""),
        None => {
            // Below the heading and what is explained there.
            let next = found[at + 1..].iter().find_map(|b| match b {
                Block::Heading(i, _) => Some(*i),
                _ => None,
            });
            let part = heading..next.unwrap_or(lines.len());
            let last = part.rev().find(|i| !lines[*i].trim().is_empty());
            (last.unwrap_or(heading) + 1, end)
        }
    };
    let before = join(&lines[..at]);
    let open = if before.ends_with('\n') { "" } else { end };
    let after = join(&lines[at..]);
    // The next heading or text must not become a part of the idea.
    let close = if gap.is_empty() || after.is_empty() || lines[at].trim().is_empty() {
        ""
    } else {
        end
    };
    format!("{before}{open}{gap}{line}{end}{close}{after}")
}

fn insert_idea(root: &Path, line: &str) -> Result<()> {
    let Some((name, path)) = idea_file(root)? else {
        let name = IDEA_FILES[0];
        return create(
            &inside(root, "")?.join(name),
            name,
            &with_idea("# Ideas\n", line, "New"),
        );
    };
    let old = read_text(&path, name)?;
    let title = if name == IDEA_FILES[0] { "New" } else { "Yeni" };
    replace(&path, name, &old, &with_idea(&old, line, title))
}

/// `today` comes from the interface, which knows the time zone.
pub fn add_idea(root: &Path, text: &str, today: &str) -> Result<Ideas> {
    let _guard = lock();
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_control) || !is_date(today) {
        return Err(AppError::new(Kind::Invalid, text));
    }
    insert_idea(root, &format!("- {today}, {text}"))?;
    ideas(root)
}

struct Place {
    path: PathBuf,
    name: &'static str,
    file: String,
    range: Range<usize>,
    text: String,
}

fn find_idea(root: &Path, version: &str, line: usize) -> Result<Place> {
    let outdated = || AppError::new(Kind::Outdated, "");
    let (name, path) = idea_file(root)?.ok_or_else(outdated)?;
    let file = read_version(&path, name, version)?;
    let (range, text) = (blocks(&file).into_iter())
        .find_map(|b| match b {
            Block::Item(range, text) if range.start == line => Some((range, text)),
            _ => None,
        })
        .ok_or_else(outdated)?;
    Ok(Place {
        path,
        name,
        file,
        range,
        text,
    })
}

/// Takes the lines of an idea out of the file and returns them.
fn cut(place: &Place) -> Result<String> {
    let lines: Vec<&str> = place.file.split_inclusive('\n').collect();
    let (before, rest) = lines.split_at(place.range.start);
    let (cut, after) = rest.split_at(place.range.len());
    let new = before.concat() + &after.concat();
    replace(&place.path, place.name, &place.file, &new)?;
    Ok(cut.concat())
}

pub fn remove_idea(root: &Path, version: &str, line: usize) -> Result<Removal> {
    let _guard = lock();
    let text = cut(&find_idea(root, version, line)?)?;
    Ok(Removal {
        ideas: ideas(root)?,
        removed: Removed { line, text },
    })
}

/// Back where it was, or with the new ideas if the file has changed since.
pub fn put_back_idea(root: &Path, version: &str, removed: &Removed) -> Result<Ideas> {
    let _guard = lock();
    if let Some((name, path)) = idea_file(root)? {
        let old = read_text(&path, name)?;
        let lines: Vec<&str> = old.split_inclusive('\n').collect();
        if version_of(&old) == version && removed.line <= lines.len() {
            let (before, after) = lines.split_at(removed.line);
            let new = before.concat() + &removed.text + &after.concat();
            replace(&path, name, &old, &new)?;
            return ideas(root);
        }
    }
    insert_idea(root, removed.text.trim_end_matches(['\r', '\n']))?;
    ideas(root)
}

/// The project comes first, so that a failure in between leaves the idea twice and not nowhere.
pub fn idea_to_project(root: &Path, version: &str, line: usize, name: &str) -> Result<Project> {
    let _guard = lock();
    let place = find_idea(root, version, line)?;
    let (_, text) = split_date(&place.text);
    // A name is often shorter than the idea.
    let body = if text == name { "" } else { text };
    let project = add_project(root, name, None, Status::Waiting, body)?;
    cut(&place)?;
    Ok(project)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn notes(files: &[(&str, &str)]) -> TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        dir
    }

    fn read(dir: &TempDir, name: &str) -> String {
        fs::read_to_string(dir.path().join(name)).unwrap()
    }

    fn only(dir: &TempDir) -> Project {
        let mut board = board(dir.path()).unwrap();
        assert!(board.problems.is_empty(), "{:?}", board.problems);
        assert_eq!(board.projects.len(), 1);
        board.projects.remove(0)
    }

    fn set(dir: &TempDir, field: Field, value: &str) -> Result<Project> {
        let p = only(dir);
        set_project_field(dir.path(), &p.id, &p.version, field, value)
    }

    const TURKISH: &str = "---\ntype: proje # tür\nstatus: aktif   # şimdilik\n\nsonraki: \"Kur: başla\"\n# not\nrenk: [a, b]\nliste:\n  - bir\nurl: \nek_saat: 12,5\n---\n\n# Ad\n\n---\nstatus: gövde\n---\n";

    #[test]
    fn changes_only_the_value_of_one_line() {
        let turkish = TURKISH.replace("aktif   #", "bakım   #");
        let crlf = |t: &str| t.replace('\n', "\r\n");
        for (before, after) in [
            (TURKISH.to_owned(), turkish.clone()),
            (crlf(TURKISH), crlf(&turkish)),
            (format!("{BOM}{TURKISH}"), format!("{BOM}{turkish}")),
            (TURKISH.trim_end().to_owned(), turkish.trim_end().to_owned()),
            (
                "---\nstatus:\n---\nx".into(),
                "---\nstatus: maintenance\n---\nx".into(),
            ),
            (
                "---\nstatus:  # c\n---\nx".into(),
                "---\nstatus: maintenance # c\n---\nx".into(),
            ),
            (
                "---\nstatus: 'done'\n---".into(),
                "---\nstatus: maintenance\n---".into(),
            ),
            (
                "---\nnext: a\n---\nx".into(),
                "---\nnext: a\nstatus: maintenance\n---\nx".into(),
            ),
            (
                "---\r\n---\r\nx".into(),
                "---\r\nstatus: maintenance\r\n---\r\nx".into(),
            ),
            (
                "# T\n\nx".into(),
                "---\nstatus: maintenance\n---\n# T\n\nx".into(),
            ),
            (
                "a\r\nb".into(),
                "---\r\nstatus: maintenance\r\n---\r\na\r\nb".into(),
            ),
            (
                format!("{BOM}x"),
                format!("{BOM}---\nstatus: maintenance\n---\nx"),
            ),
            (String::new(), "---\nstatus: maintenance\n---\n".into()),
        ] {
            let dir = notes(&[("Projects/A.md", &before)]);
            let p = set(&dir, Field::Status, "maintenance").unwrap();
            assert_eq!(p.status, Some(Status::Maintenance));
            assert_eq!(read(&dir, "Projects/A.md"), after);
            assert_eq!(only(&dir).version, p.version);
            assert_eq!(fs::read_dir(dir.path().join("Projects")).unwrap().count(), 1);
        }
    }

    #[test]
    fn reads_both_languages_and_keeps_them() {
        let dir = notes(&[("Projeler/A.md", TURKISH)]);
        let p = only(&dir);
        assert_eq!((p.name.as_str(), p.status), ("A", Some(Status::Active)));
        assert_eq!(
            (p.next.as_str(), p.extra_hours, p.url.as_str()),
            ("Kur: başla", 12.5, "")
        );
        set(&dir, Field::Next, "yeni").unwrap();
        assert_eq!(read(&dir, "Projeler/A.md"), TURKISH.replace("Kur: başla", "yeni"));

        // New projects follow the ones that are there.
        create_project(dir.path(), "B", Some("depo"), Status::Waiting).unwrap();
        assert_eq!(
            read(&dir, "Projeler/B.md"),
            "---\ntype: proje\nstatus: beklemede\nsonraki:\nrepo: depo\nurl:\nek_saat:\n---\n\n# B\n"
        );
        let dir = notes(&[]);
        let p = create_project(dir.path(), "B", None, Status::Active).unwrap();
        assert_eq!(p.id, "Projects/B.md");
        assert_eq!(
            read(&dir, "Projects/B.md"),
            "---\ntype: project\nstatus: active\nnext:\nrepo:\nurl:\nextra_hours:\n---\n\n# B\n"
        );
        set(&dir, Field::Next, "go").unwrap();
        assert!(read(&dir, "Projects/B.md").contains("\nnext: go\nrepo:\n"));
        // A missing field gets the name that fits the others.
        let dir = notes(&[("Projeler/A.md", "---\nstatus: bitti\n---\n")]);
        set(&dir, Field::Next, "x").unwrap();
        assert_eq!(
            read(&dir, "Projeler/A.md"),
            "---\nstatus: bitti\nsonraki: x\n---\n"
        );
    }

    #[test]
    fn unusual_words_for_a_status_are_understood_or_kept_visible() {
        for (text, status) in [
            ("BAKIM", Some(Status::Maintenance)),
            ("Aktif", Some(Status::Active)),
            ("BİTTİ", Some(Status::Done)),
            ("\"waiting\"", Some(Status::Waiting)),
            ("later", None),
            ("", None),
        ] {
            let dir = notes(&[("Projects/A.md", &format!("---\nstatus: {text}\n---\n"))]);
            assert_eq!(only(&dir).status, status, "{text}");
        }
    }

    #[test]
    fn any_text_comes_back_as_it_was() {
        for text in [
            "plain",
            "Kur: #1 \"tırnak\" ve 'tek' \\ ğüşıöç İ",
            "- list",
            "[a] b",
            "12",
            "1e3",
            "true",
            "No",
            "null",
            " space ",
            "tab\there",
            "a #b",
            "a\u{85}b\u{2028}c",
            "",
            "@x",
            "don't",
            "🙂",
        ] {
            for before in [
                "next: old",
                "next: \"old\" # c",
                "next: 'old'",
                "next:",
                "other: 1",
            ] {
                let dir = notes(&[("Projects/A.md", &format!("---\n{before}\n---\nbody\n"))]);
                set(&dir, Field::Next, text).unwrap();
                assert_eq!(only(&dir).next, text, "{before}");
                assert!(read(&dir, "Projects/A.md").ends_with("\n---\nbody\n"));
            }
        }
        let dir = notes(&[("Projects/A.md", "x")]);
        assert_eq!(set(&dir, Field::Next, "a\nb").unwrap_err().kind, Kind::Invalid);
        assert_eq!(set(&dir, Field::Status, "later").unwrap_err().kind, Kind::Invalid);
        assert_eq!(read(&dir, "Projects/A.md"), "x");
    }

    #[test]
    fn leaves_values_alone_that_it_does_not_understand() {
        for value in [
            "next: |\n  a\n  b",
            "next: [a, b]",
            "next:\n- a",
            "next: a\n  b",
            "next: \"a",
            "next: \"a\\nb\"",
            "next: a\nnext: b",
            "next: &x a",
        ] {
            let text = format!("---\n{value}\nrepo: r\n---\n");
            let dir = notes(&[("Projects/A.md", &text)]);
            assert_eq!(only(&dir).locked, [Field::Next], "{value}");
            assert_eq!(set(&dir, Field::Next, "x").unwrap_err().kind, Kind::NotEditable);
            assert_eq!(read(&dir, "Projects/A.md"), text);
            assert_eq!(set(&dir, Field::Repo, "s").unwrap().repo, "s");
        }
    }

    #[test]
    fn rulers_in_the_text_are_not_fields() {
        for text in [
            "# T\n---\nstatus: done\n---\n",
            "---\nJust a text\n---\nstatus: done\n",
            "---\nstatus: done\n",
        ] {
            let dir = notes(&[("Projects/A.md", text)]);
            assert_eq!(only(&dir).status, None, "{text}");
            assert_eq!(read_note(dir.path(), "Projects/A.md").unwrap().text, text);
            set(&dir, Field::Status, "active").unwrap();
            assert_eq!(
                read(&dir, "Projects/A.md"),
                format!("---\nstatus: active\n---\n{text}")
            );
        }
    }

    #[test]
    fn never_writes_over_a_version_it_did_not_read() {
        let dir = notes(&[("Projects/A.md", "---\nstatus: active\n---\nold\n")]);
        let p = only(&dir);
        let newer = "---\nstatus: active\n---\nfrom elsewhere\n";
        fs::write(dir.path().join("Projects/A.md"), newer).unwrap();
        let e = save_note(dir.path(), &p.id, &p.version, "mine").unwrap_err();
        assert_eq!(e.kind, Kind::Outdated);
        let e = set_project_field(dir.path(), &p.id, &p.version, Field::Next, "x").unwrap_err();
        assert_eq!(e.kind, Kind::Outdated);
        assert_eq!(read(&dir, "Projects/A.md"), newer);
        fs::remove_file(dir.path().join("Projects/A.md")).unwrap();
        let e = save_note(dir.path(), &p.id, &p.version, "mine").unwrap_err();
        assert_eq!(e.kind, Kind::FileGone);
    }

    #[test]
    fn saving_a_note_keeps_the_fields_and_the_line_endings() {
        for (before, shown, typed, after) in [
            (
                "---\na: 1 # c\n---\n\n\n# T\nx\n",
                "# T\nx\n",
                "# T\ny\n",
                "---\na: 1 # c\n---\n\n\n# T\ny\n",
            ),
            (
                "---\r\na: 1\r\n---\r\n\r\nx\r\ny",
                "x\ny",
                "x\nz\ny",
                "---\r\na: 1\r\n---\r\n\r\nx\r\nz\r\ny",
            ),
            (
                "a\r\nb\nc\rd\n",
                "a\nb\nc\nd\n",
                "a\nb\nc\nd\ne\n",
                "a\r\nb\nc\rd\ne\r\n",
            ),
            ("---\na: 1\n---", "", "x", "---\na: 1\n---\nx"),
            (
                "---\r\na: 1\r\n---\r\n",
                "",
                "x\ny",
                "---\r\na: 1\r\n---\r\nx\r\ny",
            ),
            ("\u{feff}x", "x", "y", "\u{feff}y"),
            ("", "", "x\n", "x\n"),
            ("---\na: 1\n---\nx", "x", "", "---\na: 1\n---\n"),
        ] {
            let dir = notes(&[("Projects/A.md", before)]);
            let note = read_note(dir.path(), "Projects/A.md").unwrap();
            assert_eq!(note.text, shown);
            // Saving what was read changes nothing.
            let same = save_note(dir.path(), "Projects/A.md", &note.version, shown).unwrap();
            assert_eq!(
                (same, read(&dir, "Projects/A.md").as_str()),
                (note.version.clone(), before)
            );
            let version = save_note(dir.path(), "Projects/A.md", &note.version, typed).unwrap();
            assert_eq!(read(&dir, "Projects/A.md"), after);
            let note = read_note(dir.path(), "Projects/A.md").unwrap();
            assert_eq!((note.text.as_str(), note.version), (typed, version));
        }
    }

    #[test]
    fn saves_what_was_typed_when_the_app_closes() {
        let before = "---\nnext: a\n---\nold\n";
        let dir = notes(&[
            ("Projects/A.md", before),
            ("Projects/B.md", before),
            ("Projects/C.md", before),
        ]);
        let version = version_of(before);
        let draft = |version: &str, text: &str| Draft {
            version: version.into(),
            text: Some(text.into()),
            next: Some("b ".into()),
        };
        hold(
            dir.path(),
            "Projects/A.md".into(),
            Some(draft(&version, "typed\n")),
        );
        hold(
            dir.path(),
            "Projects/B.md".into(),
            Some(draft("older", "typed\n")),
        );
        hold(
            dir.path(),
            "Projects/C.md".into(),
            Some(draft(&version, "typed\n")),
        );
        hold(dir.path(), "Projects/C.md".into(), None);
        save_drafts();
        assert_eq!(read(&dir, "Projects/A.md"), "---\nnext: b\n---\ntyped\n");
        assert_eq!(read(&dir, "Projects/B.md"), before);
        assert_eq!(read(&dir, "Projects/C.md"), before);
    }

    #[test]
    fn stays_in_the_folder() {
        let dir = notes(&[
            ("in/Projects/A.md", "x"),
            ("in/Ideas/I.md", "x"),
            ("in/secret.md", "x"),
            ("out.md", "x"),
        ]);
        let root = dir.path().join("in");
        read_note(&root, "Projects/A.md").unwrap();
        read_note(&root, "Ideas/I.md").unwrap();
        let absolute = dir.path().join("out.md").to_string_lossy().into_owned();
        for id in [
            "../out.md",
            "Projects/../../out.md",
            "Projects/../secret.md",
            "./Projects/A.md",
            &absolute,
            "secret.md",
            "",
            "Projects",
            "Projects/A.txt",
            "Projects/.git/a.md",
            "Projects/a/b/c.md",
            "Ideas/a/b.md",
        ] {
            assert_eq!(read_note(&root, id).unwrap_err().kind, Kind::Invalid, "{id}");
            assert_eq!(
                save_note(&root, id, "", "y").unwrap_err().kind,
                Kind::Invalid,
                "{id}"
            );
        }
        assert_eq!(fs::read_to_string(&absolute).unwrap(), "x");
    }

    #[cfg(unix)]
    #[test]
    fn follows_links_only_within_the_folder() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = notes(&[
            ("in/Projects/a/Real.md", "---\ntype: spec\n---\nx"),
            ("out/B.md", "x"),
        ]);
        let root = dir.path().join("in");
        symlink(dir.path().join("out/B.md"), root.join("Projects/B.md")).unwrap();
        symlink(dir.path().join("out"), root.join("Projects/linked")).unwrap();
        symlink("a/Real.md", root.join("Projects/Link.md")).unwrap();
        let real = root.join("Projects/a/Real.md");
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();

        let names: Vec<_> = board(&root)
            .unwrap()
            .problems
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, ["Projects/linked", "Projects/B.md"]);
        assert_eq!(read_note(&root, "Projects/B.md").unwrap_err().kind, Kind::Invalid);

        let note = read_note(&root, "Projects/Link.md").unwrap();
        save_note(&root, "Projects/Link.md", &note.version, "y").unwrap();
        assert!(root.join("Projects/Link.md").is_symlink());
        assert!(fs::read_to_string(&real).unwrap().ends_with("---\ny"));
        assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o640);

        // A file that is protected stays as it is.
        fs::set_permissions(&real, fs::Permissions::from_mode(0o440)).unwrap();
        let note = read_note(&root, "Projects/Link.md").unwrap();
        assert!(save_note(&root, "Projects/Link.md", &note.version, "z").is_err());
        assert!(fs::read_to_string(&real).unwrap().ends_with("---\ny"));

        // A new file must not end up elsewhere either.
        let root = dir.path().join("other");
        fs::create_dir(&root).unwrap();
        symlink(dir.path().join("out"), root.join("Projects")).unwrap();
        assert!(create_project(&root, "C", None, Status::Active).is_err());
        assert!(!dir.path().join("out/C.md").exists());
    }

    #[test]
    fn finds_projects_one_level_down_and_reports_bad_files() {
        let dir = notes(&[
            ("Projeler/A.md", "no fields"),
            ("Projeler/B.md", "---\ntype: log\n---\n"),
            ("Projeler/C/C.md", "---\ntype: proje\n---\n"),
            ("Projeler/C/C SPEC.md", "---\ntype: spec\n---\n"),
            ("Projeler/C/Notes.md", "x"),
            ("Projeler/C/deep/D.md", "---\ntype: proje\n---\n"),
            ("Projeler/.hidden.md", "x"),
            ("Projeler/.obsidian/x.md", "---\ntype: proje\n---\n"),
            ("Projeler/picture.png", "x"),
            ("Other.md", "---\ntype: proje\n---\n"),
        ]);
        fs::write(dir.path().join("Projeler/Bad.md"), b"\xff\xfeA\0").unwrap();
        let board = board(dir.path()).unwrap();
        let ids: Vec<_> = board.projects.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["Projeler/A.md", "Projeler/C/C.md"]);
        assert_eq!(board.problems.len(), 1);
        assert_eq!(board.problems[0].name, "Projeler/Bad.md");
        assert_eq!(board.problems[0].error.kind, Kind::NotText);
        let e = save_note(dir.path(), "Projeler/Bad.md", "", "x").unwrap_err();
        assert_eq!(e.kind, Kind::NotText);
    }

    #[test]
    fn a_new_project_never_replaces_a_file() {
        let dir = notes(&[
            ("Projects/A.md", "---\ntype: log\n---\nmine"),
            ("Projects/b/B.md", "---\ntype: project\n---\n"),
        ]);
        for name in ["A", "B", "b"] {
            let e = create_project(dir.path(), name, None, Status::Active).unwrap_err();
            assert_eq!(e.kind, Kind::FileExists, "{name}");
        }
        assert_eq!(read(&dir, "Projects/A.md"), "---\ntype: log\n---\nmine");
        for name in [
            "",
            " a",
            "a ",
            ".a",
            "a.",
            "a/b",
            "a\\b",
            "a:b",
            "a?",
            "a\nb",
            "con",
            "NUL.txt",
            "Com1",
            "..",
            &"x".repeat(201),
        ] {
            let e = create_project(dir.path(), name, None, Status::Active).unwrap_err();
            assert_eq!(e.kind, Kind::FileName, "{name}");
        }
        for name in ["Yaşam Takip", "console", "Com10", "v1.2", "a & b (c)"] {
            create_project(dir.path(), name, None, Status::Active).unwrap();
        }
        let missing = dir.path().join("missing");
        let e = create_project(&missing, "A", None, Status::Active).unwrap_err();
        assert_eq!(e.kind, Kind::FileGone);
        assert_eq!(board(&missing).unwrap_err().kind, Kind::FileGone);
        assert!(!missing.exists());
    }

    const IDEAS_TEXT: &str = "---\ntype: dizin\n---\n\n# Fikirler\n\n## Yeni\n\n<!-- Buraya: - tarih, fikir\n- örnek\n-->\n\n-\n\n## Notlar\n\n```dataview\n- kod\n```\n\n**Kalın**\n- bir ([[Keyboard]])\n  devamı\n- 2026-01-02, iki [[A|b]] <!-- x -->\n* * *\n    - iç\n";

    fn list(ideas: &Ideas) -> Vec<(String, Option<String>, String)> {
        let row = |g: &Group, i: &Idea| (g.title.clone(), i.date.clone(), i.text.clone());
        let rows = |g: &Group| g.ideas.iter().map(|i| row(g, i)).collect::<Vec<_>>();
        ideas.groups.iter().flat_map(rows).collect()
    }

    #[test]
    fn lists_ideas_without_code_and_comments() {
        let dir = notes(&[
            ("Fikirler.md", IDEAS_TEXT),
            ("Fikirler/Uzun not.md", "x"),
            ("Fikirler/a.txt", "x"),
        ]);
        let ideas = ideas(dir.path()).unwrap();
        assert_eq!(
            list(&ideas),
            [
                ("Notlar".into(), None, "bir (Keyboard)\ndevamı".into()),
                ("Notlar".into(), Some("2026-01-02".into()), "iki b".into()),
            ]
        );
        assert_eq!(ideas.notes.len(), 1);
        assert_eq!(ideas.notes[0].id, "Fikirler/Uzun not.md");
        assert_eq!(ideas.notes[0].name, "Uzun not");
    }

    #[test]
    fn adds_an_idea_below_the_heading() {
        let day = "2026-12-29";
        let dir = notes(&[("Fikirler.md", IDEAS_TEXT)]);
        add_idea(dir.path(), " üç: # şey ", day).unwrap();
        let first = IDEAS_TEXT.replace("\n-\n", "\n- 2026-12-29, üç: # şey\n");
        assert_eq!(read(&dir, "Fikirler.md"), first);
        add_idea(dir.path(), "dört", day).unwrap();
        assert_eq!(
            read(&dir, "Fikirler.md"),
            first.replace("şey\n", "şey\n- 2026-12-29, dört\n")
        );

        for (before, after) in [
            ("# I\n", "# I\n\n## New\n\n- 2026-12-29, x\n"),
            (
                "# I\r\n\r\ntext",
                "# I\r\n\r\ntext\r\n\r\n## New\r\n\r\n- 2026-12-29, x\r\n",
            ),
            ("## New", "## New\n\n- 2026-12-29, x\n"),
            ("## New\n## Old\n", "## New\n\n- 2026-12-29, x\n\n## Old\n"),
            (
                "## New\n\ntext\n\n## Old\n",
                "## New\n\ntext\n\n- 2026-12-29, x\n\n## Old\n",
            ),
            (
                "## new\n- a\n  more\n\n## Old\n- b\n",
                "## new\n- a\n  more\n- 2026-12-29, x\n\n## Old\n- b\n",
            ),
            ("## New\n- a", "## New\n- a\n- 2026-12-29, x\n"),
            ("## New\n-", "## New\n- 2026-12-29, x"),
        ] {
            let dir = notes(&[("Ideas.md", before)]);
            let ideas = add_idea(dir.path(), "x", day).unwrap();
            assert_eq!(read(&dir, "Ideas.md"), after);
            assert!(list(&ideas)
                .iter()
                .any(|(_, d, t)| d.as_deref() == Some(day) && t == "x"));
        }
        let dir = notes(&[]);
        assert_eq!(ideas(dir.path()).unwrap().version, "");
        add_idea(dir.path(), "x", day).unwrap();
        assert_eq!(read(&dir, "Ideas.md"), "# Ideas\n\n## New\n\n- 2026-12-29, x\n");
        for text in ["", " ", "a\nb"] {
            assert!(add_idea(dir.path(), text, day).is_err());
        }
        assert!(add_idea(dir.path(), "x", "today").is_err());
    }

    #[test]
    fn removes_one_idea_and_brings_it_back() {
        for text in [
            IDEAS_TEXT.to_owned(),
            IDEAS_TEXT.replace('\n', "\r\n"),
            "- a\n- b\n  c".into(),
        ] {
            let dir = notes(&[("Ideas.md", &text)]);
            let before = ideas(dir.path()).unwrap();
            for group in &before.groups {
                for idea in &group.ideas {
                    let removal = remove_idea(dir.path(), &before.version, idea.line).unwrap();
                    assert_eq!(list(&removal.ideas).len(), list(&before).len() - 1);
                    let now = read(&dir, "Ideas.md");
                    assert_eq!(text.replacen(&removal.removed.text, "", 1), now);
                    // The old version is no longer valid.
                    let e = remove_idea(dir.path(), &before.version, idea.line).unwrap_err();
                    assert_eq!(e.kind, Kind::Outdated);
                    put_back_idea(dir.path(), &removal.ideas.version, &removal.removed).unwrap();
                    assert_eq!(read(&dir, "Ideas.md"), text);
                }
            }
            // Only ideas can be deleted.
            assert!(remove_idea(dir.path(), &before.version, 99).is_err());
        }
        let dir = notes(&[("Ideas.md", "## New\n- a\n- b\n")]);
        let version = ideas(dir.path()).unwrap().version;
        let removal = remove_idea(dir.path(), &version, 1).unwrap();
        add_idea(dir.path(), "c", "2026-12-29").unwrap();
        put_back_idea(dir.path(), &removal.ideas.version, &removal.removed).unwrap();
        assert_eq!(read(&dir, "Ideas.md"), "## New\n- b\n- 2026-12-29, c\n- a\n");
    }

    #[test]
    fn turns_an_idea_into_a_project_and_loses_nothing() {
        let text = "## New\n- 2026-01-02, Shop: sell [[things]]\n  and more\n- Game\n";
        let dir = notes(&[("Ideas.md", text), ("Projects/Taken.md", "x")]);
        let version = ideas(dir.path()).unwrap().version;
        let e = idea_to_project(dir.path(), &version, 1, "Taken").unwrap_err();
        assert_eq!(e.kind, Kind::FileExists);
        assert_eq!(read(&dir, "Ideas.md"), text);

        let p = idea_to_project(dir.path(), &version, 1, "Shop").unwrap();
        assert_eq!(
            (p.id.as_str(), p.status),
            ("Projects/Shop.md", Some(Status::Waiting))
        );
        assert!(read(&dir, "Projects/Shop.md").ends_with("# Shop\n\nShop: sell [[things]]\nand more\n"));
        assert_eq!(read(&dir, "Ideas.md"), "## New\n- Game\n");
        assert_eq!(
            idea_to_project(dir.path(), &version, 1, "Game").unwrap_err().kind,
            Kind::Outdated
        );
        let version = ideas(dir.path()).unwrap().version;
        idea_to_project(dir.path(), &version, 1, "Game").unwrap();
        assert!(read(&dir, "Projects/Game.md").ends_with("---\n\n# Game\n"));
    }
}
