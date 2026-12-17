//! Entry resolution and explicit sibling modules for local applications.
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

const DEFAULT_ENTRY: &str = "src/main.isk";

/// A checked-source input is ordered entry first, then explicit sibling imports.
pub struct Sources {
    text: String,
    files: Vec<(PathBuf, usize, usize)>,
}

impl std::ops::Deref for Sources {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl Sources {
    pub fn entry_len(&self) -> usize {
        self.files
            .get(1)
            .map_or(self.text.len(), |(_, offset, _)| offset - 1)
    }

    pub fn location(&self, line: usize) -> (&Path, usize) {
        let (file, _, base) = self
            .files
            .iter()
            .rev()
            .find(|(_, _, start)| *start < line)
            .unwrap_or(&self.files[0]);
        (file, line.saturating_sub(*base))
    }
    pub fn span(&self, offset: usize) -> (&Path, usize) {
        let (file, base, _) = self
            .files
            .iter()
            .rev()
            .find(|(_, start, _)| *start <= offset)
            .unwrap_or(&self.files[0]);
        (file, offset - *base)
    }
    pub fn multiple(&self) -> bool {
        self.files.len() > 1
    }

    pub fn file_at(&self, offset: usize) -> (&Path, &str) {
        let index = self.files.partition_point(|(_, start, _)| *start <= offset) - 1;
        let (path, start, _) = &self.files[index];
        let end = self
            .files
            .get(index + 1)
            .map_or(self.text.len(), |(_, next, _)| next - 1);
        (path, &self.text[*start..end])
    }
}

pub fn load(entry: &Path) -> Result<Sources, String> {
    let read = |file: &Path| {
        fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))
    };
    let mut text = read(entry)?;
    let mut files = vec![(entry.to_owned(), 0, 0)];
    if text.trim_start().starts_with("use") {
        let Ok(tokens) = super::lex(&text) else {
            return Ok(Sources { text, files });
        };
        // Let normal analysis report malformed imports in the requested format.
        let Ok(imports) = super::Parser::new(tokens).imports() else {
            return Ok(Sources { text, files });
        };
        let mut lines = text.bytes().filter(|c| *c == b'\n').count();
        for module in imports {
            let file = entry.with_file_name(format!("{module}.isk"));
            if resolve(&file)?.parent() != resolve(entry)?.parent() {
                return Err(format!(
                    "{}: module must be a sibling of the entry",
                    file.display()
                ));
            }
            if !fs::symlink_metadata(&file)
                .map_err(|e| format!("{}: {e}", file.display()))?
                .is_file()
            {
                return Err(format!(
                    "{}: expected a regular module file",
                    file.display()
                ));
            }
            let body = read(&file)?;
            let tokens = super::lex(&body).map_err(|e| format!("{}: {e}", file.display()))?;
            use super::TokenKind::{Ident, Semicolon};
            if !matches!(tokens.as_slice(),[a,b,c,..] if a.kind==Ident("module".into()) && b.kind==Ident(module.clone()) && c.kind==Semicolon)
            {
                return Err(format!(
                    "{}: expected `module {module};` (nested imports unsupported)",
                    file.display()
                ));
            }
            text.push('\n');
            lines += 1;
            files.push((file, text.len(), lines));
            lines += body.bytes().filter(|c| *c == b'\n').count();
            text.push_str(&body);
        }
    }
    Ok(Sources { text, files })
}

/// Resolve the entry of an explicitly selected application root.
pub fn application_entry(root: &Path) -> Result<PathBuf, String> {
    let base = resolve(root)?;
    let manifest = base.join("isk.toml");
    let error = |message: &str| format!("{}: ISK-PROJECT-001: {message}", manifest.display());
    match fs::symlink_metadata(&manifest) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return resolve_entry(&base, Path::new(DEFAULT_ENTRY));
        }
        Err(err) => return Err(error(&format!("cannot inspect manifest: {err}"))),
        Ok(metadata) if !metadata.is_file() => {
            return Err(error(
                "expected a regular isk.toml file in the project directory",
            ))
        }
        Ok(_) => {}
    }
    let source = fs::read_to_string(&manifest)
        .map_err(|err| error(&format!("cannot read manifest: {err}")))?;
    let document = toml::from_str::<toml::Table>(&source)
        .map_err(|err| error(&format!("invalid TOML: {err}")))?;
    let package = document
        .get("package")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| error("expected a [package] table"))?;
    if let Some(key) = document.keys().find(|key| *key != "package") {
        return Err(error(&format!("unknown manifest key `{key}`")));
    }
    if let Some(key) = package
        .keys()
        .find(|key| !matches!(key.as_str(), "name" | "version" | "entry"))
    {
        return Err(error(&format!("unknown package key `{key}`")));
    }
    let string_field = |key| {
        package
            .get(key)
            .and_then(toml::Value::as_str)
            .ok_or_else(|| error(&format!("expected a string for package.{key}")))
    };
    let name = string_field("name")?;
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        return Err(error(
            "package.name must be nonempty and contain no control characters",
        ));
    }
    semver::Version::parse(string_field("version")?)
        .map_err(|err| error(&format!("invalid package.version: {err}")))?;
    let entry = Path::new(if package.contains_key("entry") {
        string_field("entry")?
    } else {
        DEFAULT_ENTRY
    });
    if entry.extension().and_then(|ext| ext.to_str()) != Some("isk")
        || !entry
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
    {
        return Err(error(
            "package.entry must be a relative .isk path without `..`",
        ));
    }
    resolve_entry(&base, entry).map_err(|message| error(&message))
}

fn resolve(path: &Path) -> Result<PathBuf, String> {
    fs::canonicalize(path).map_err(|error| format!("cannot resolve {}: {error}", path.display()))
}

fn resolve_entry(base: &Path, entry: &Path) -> Result<PathBuf, String> {
    let entry = base.join(entry);
    let actual = fs::canonicalize(&entry)
        .map_err(|error| format!("cannot resolve entry {}: {error}", entry.display()))?;
    if !actual.starts_with(base) {
        return Err(format!(
            "application entry {} resolves outside its project",
            entry.display()
        ));
    }
    if !actual.is_file() {
        return Err(format!(
            "application entry {} must be a regular file",
            entry.display()
        ));
    }
    // Validate the target but retain the final link for rename's symlink check.
    Ok(entry)
}
