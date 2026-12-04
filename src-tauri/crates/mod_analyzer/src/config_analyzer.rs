//! Reading and safely rewriting Barotrauma's `config_player.xml`.
//!
//! The player config contains a lot of unrelated settings. The writer in this
//! module therefore copies every byte outside the `<regularpackages>` block
//! unchanged, including comments, attributes, the core package and whitespace.
//! A backup is created before the file is replaced and the previous file is
//! restored if the write fails.

use quick_xml::events::Event;
use quick_xml::events::attributes::Attribute;
use quick_xml::{Reader, XmlVersion};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const LOCAL_MODS_PREFIX: &str = "LocalMods";
const DEFAULT_CORE_PACKAGE: &str = "Content/ContentPackages/Vanilla.xml";

/// One `<package>` entry that points into `LocalMods`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnabledPackage {
    /// Normalized path, e.g. `LocalMods/123456789/filelist.xml`.
    path: String,
    /// Folder name below `LocalMods`, e.g. `123456789`.
    folder: String,
    /// Workshop id when the folder name is numeric.
    workshop_id: Option<u64>,
}

impl EnabledPackage {
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    pub fn workshop_id(&self) -> Option<u64> {
        self.workshop_id
    }
}

/// Parsed view of `config_player.xml`.
#[derive(Debug, Clone, Default)]
pub struct BaroConfig {
    core_package: Option<String>,
    packages: Vec<EnabledPackage>,
}

impl BaroConfig {
    pub fn from_file<P: AsRef<Path>>(path: P) -> Result<Self, Box<dyn std::error::Error>> {
        let data = fs::read_to_string(path)?;
        Self::from_str(&data)
    }

    /// Parses XML text. Only structure is read; the original document is
    /// never rewritten by this function.
    pub fn from_str(xml: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let mut reader = Reader::from_str(xml);
        reader.config_mut().trim_text(true);
        let mut buffer = Vec::new();
        let mut in_regular_packages = 0usize;
        let mut core_package = None;
        let mut packages = Vec::new();

        loop {
            match reader.read_event_into(&mut buffer)? {
                Event::Start(element) => {
                    if element.name().as_ref() == b"regularpackages" {
                        in_regular_packages += 1;
                    } else {
                        read_element(
                            &element,
                            &reader,
                            in_regular_packages,
                            &mut core_package,
                            &mut packages,
                        )?;
                    }
                }
                Event::Empty(element) => {
                    if element.name().as_ref() == b"regularpackages" {
                        // An empty block contributes nothing.
                    } else {
                        read_element(
                            &element,
                            &reader,
                            in_regular_packages,
                            &mut core_package,
                            &mut packages,
                        )?;
                    }
                }
                Event::End(element) => {
                    if element.name().as_ref() == b"regularpackages" {
                        in_regular_packages = in_regular_packages.saturating_sub(1);
                    }
                }
                Event::Eof => break,
                _ => {}
            }
            buffer.clear();
        }

        Ok(Self {
            core_package,
            packages,
        })
    }

    pub fn core_package(&self) -> &str {
        self.core_package.as_deref().unwrap_or(DEFAULT_CORE_PACKAGE)
    }

    pub fn base_package_name(&self) -> String {
        self.core_package()
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("Vanilla")
            .trim_end_matches(".xml")
            .to_string()
    }

    pub fn mods(&self) -> &[EnabledPackage] {
        &self.packages
    }

    pub fn enabled_folders(&self) -> Vec<String> {
        self.packages
            .iter()
            .map(|package| package.folder.clone())
            .collect()
    }
}

fn read_element(
    element: &quick_xml::events::BytesStart<'_>,
    reader: &Reader<&[u8]>,
    in_regular_packages: usize,
    core_package: &mut Option<String>,
    packages: &mut Vec<EnabledPackage>,
) -> Result<(), Box<dyn std::error::Error>> {
    match element.name().as_ref() {
        b"corepackage" => {
            if let Some(path) = attribute(element, reader, b"path")? {
                *core_package = Some(path.replace('\\', "/"));
            }
        }
        b"package" if in_regular_packages > 0 => {
            if let Some(path) = attribute(element, reader, b"path")? {
                if let Some(package) = parse_enabled_package(&path) {
                    if !packages
                        .iter()
                        .any(|existing| existing.folder == package.folder)
                    {
                        packages.push(package);
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn attribute(
    element: &quick_xml::events::BytesStart<'_>,
    reader: &Reader<&[u8]>,
    name: &[u8],
) -> Result<Option<String>, Box<dyn std::error::Error>> {
    for attribute in element.attributes().flatten() {
        if attribute.key.as_ref() == name {
            return decoded_value(&attribute, reader).map(Some);
        }
    }
    Ok(None)
}

fn decoded_value(
    attribute: &Attribute<'_>,
    reader: &Reader<&[u8]>,
) -> Result<String, Box<dyn std::error::Error>> {
    Ok(attribute
        .decoded_and_normalized_value(XmlVersion::Implicit1_0, reader.decoder())?
        .into_owned())
}

fn parse_enabled_package(path: &str) -> Option<EnabledPackage> {
    let normalized = path.replace('\\', "/");
    let segments = normalized
        .split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect::<Vec<_>>();
    let index = segments
        .iter()
        .rposition(|segment| *segment == LOCAL_MODS_PREFIX)?;
    let folder = (*segments.get(index + 1)?).to_string();
    let normalized_path = segments.join("/");
    Some(EnabledPackage {
        workshop_id: folder.parse::<u64>().ok(),
        folder,
        path: normalized_path,
    })
}

/// Result of applying a mod list to a player config.
#[derive(Debug, Clone)]
pub struct ConfigWriteReport {
    pub changed: bool,
    pub backup: Option<PathBuf>,
}

/// Replaces the contents of `<regularpackages>` with the supplied folder
/// names. Everything else in the document is preserved byte for byte.
pub fn write_enabled_mods(
    config_file: &Path,
    folders: &[String],
    backup_dir: &Path,
    keep_backups: usize,
) -> Result<ConfigWriteReport, String> {
    if !config_file.is_file() {
        return Err(format!(
            "Player config not found: {}",
            config_file.display()
        ));
    }

    let mut unique = Vec::with_capacity(folders.len());
    for folder in folders {
        crate::config_analyzer::validate_folder(folder)?;
        if !unique.contains(folder) {
            unique.push(folder.clone());
        }
    }

    let original = fs::read_to_string(config_file)
        .map_err(|e| format!("Failed to read {}: {e}", config_file.display()))?;
    let updated = rewrite_regular_packages(&original, &unique)?;
    if updated == original {
        return Ok(ConfigWriteReport {
            changed: false,
            backup: None,
        });
    }

    let backup = backup_config_file(config_file, backup_dir, keep_backups)?;
    if let Err(error) = write_atomic(config_file, &updated) {
        let rollback = fs::copy(&backup, config_file);
        let suffix = match rollback {
            Ok(_) => "The previous config was restored from the backup.".to_string(),
            Err(restore_error) => format!(
                "Automatic rollback also failed ({restore_error}); the backup is at {}.",
                backup.display()
            ),
        };
        return Err(format!(
            "Failed to write {}: {error}. {suffix}",
            config_file.display()
        ));
    }

    Ok(ConfigWriteReport {
        changed: true,
        backup: Some(backup),
    })
}

fn validate_folder(folder: &str) -> Result<(), String> {
    mod_targets::validate_folder_name(folder)
        .map_err(|e| format!("Invalid mod folder name in profile: {e}"))
}

fn write_atomic(path: &Path, contents: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("Invalid config path: {}", path.display()))?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config_player.xml");
    let temporary = parent.join(format!(".{file_name}.barobaro.tmp"));
    fs::write(&temporary, contents).map_err(|e| {
        format!(
            "Failed to write temporary file {}: {e}",
            temporary.display()
        )
    })?;

    #[cfg(windows)]
    if path.exists() {
        if let Err(error) = fs::remove_file(path) {
            let _ = fs::remove_file(&temporary);
            return Err(format!("Failed to replace {}: {error}", path.display()));
        }
    }

    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(format!(
            "Failed to replace {} with the temporary file: {error}",
            path.display()
        ));
    }
    Ok(())
}

/// Creates `backup_dir/config_player_<millis>.xml` and prunes older backups.
pub fn backup_config_file(
    config_file: &Path,
    backup_dir: &Path,
    keep: usize,
) -> Result<PathBuf, String> {
    if !config_file.is_file() {
        return Err(format!(
            "Player config not found: {}",
            config_file.display()
        ));
    }
    fs::create_dir_all(backup_dir).map_err(|e| {
        format!(
            "Failed to create backup directory {}: {e}",
            backup_dir.display()
        )
    })?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| format!("System clock error: {e}"))?
        .as_millis();
    let mut backup = backup_dir.join(format!("config_player_{stamp}.xml"));
    let mut suffix = 0u32;
    while backup.exists() {
        suffix += 1;
        backup = backup_dir.join(format!("config_player_{stamp}-{suffix}.xml"));
    }
    fs::copy(config_file, &backup).map_err(|e| {
        format!(
            "Failed to back up {} to {}: {e}",
            config_file.display(),
            backup.display()
        )
    })?;
    prune_backups(backup_dir, keep)?;
    Ok(backup)
}

/// Lists backup files, newest first.
pub fn list_backups(backup_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = match fs::read_dir(backup_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(format!(
                "Failed to read backup directory {}: {error}",
                backup_dir.display()
            ));
        }
    };
    let mut backups: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| name.starts_with("config_player_") && name.ends_with(".xml"))
                .unwrap_or(false)
        })
        .collect();
    backups.sort_by(|a, b| b.cmp(a));
    Ok(backups)
}

fn prune_backups(backup_dir: &Path, keep: usize) -> Result<(), String> {
    let backups = list_backups(backup_dir)?;
    for backup in backups.into_iter().skip(keep.max(1)) {
        fs::remove_file(&backup)
            .map_err(|e| format!("Failed to prune backup {}: {e}", backup.display()))?;
    }
    Ok(())
}

/// Restores a backup, first saving the current file so the restore itself can
/// be undone.
pub fn restore_config_backup(
    config_file: &Path,
    backup_file: &Path,
    backup_dir: &Path,
    keep_backups: usize,
) -> Result<Option<PathBuf>, String> {
    if !backup_file.is_file() {
        return Err(format!("Backup not found: {}", backup_file.display()));
    }
    let current_backup = if config_file.is_file() {
        Some(backup_config_file(config_file, backup_dir, keep_backups)?)
    } else {
        None
    };
    let contents = fs::read_to_string(backup_file)
        .map_err(|e| format!("Failed to read backup {}: {e}", backup_file.display()))?;
    write_atomic(config_file, &contents)?;
    Ok(current_backup)
}

/// Rewrites the `<regularpackages>` block while preserving all other bytes.
pub fn rewrite_regular_packages(original: &str, folders: &[String]) -> Result<String, String> {
    let newline = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let section = find_open_tag(original, "regularpackages", 0);

    if let Some(section) = section {
        let line_start = original[..section.start]
            .rfind('\n')
            .map(|index| index + 1)
            .unwrap_or(0);
        let leading = &original[line_start..section.start];
        let section_indent = if leading.chars().all(|c| c == ' ' || c == '\t') {
            leading
        } else {
            ""
        };
        let child_indent = format!("{section_indent}  ");
        let foreign = foreign_packages(original, Some(section));
        let inner = render_packages(folders, &foreign, newline, section_indent, &child_indent)?;

        if section.self_closing {
            let replacement = format!("<regularpackages>{inner}</regularpackages>");
            return Ok(format!(
                "{}{}{}",
                &original[..section.start],
                replacement,
                &original[section.end..]
            ));
        }

        let close = find_close_tag(original, "regularpackages", section.end)
            .ok_or("Malformed config: found <regularpackages> but no closing tag.")?;
        return Ok(format!(
            "{}{}{}",
            &original[..section.end],
            inner,
            &original[close.start..]
        ));
    }

    let close = find_close_tag(original, "contentpackages", 0)
        .ok_or("Malformed config: <contentpackages> section not found.")?;
    let line_start = original[..close.start]
        .rfind('\n')
        .map(|index| index + 1)
        .unwrap_or(0);
    let leading = &original[line_start..close.start];
    let section_indent = if leading.chars().all(|c| c == ' ' || c == '\t') {
        leading
    } else {
        ""
    };
    let child_indent = format!("{section_indent}  ");
    let inner = render_packages(folders, &[], newline, section_indent, &child_indent)?;
    let section = format!("<regularpackages>{inner}</regularpackages>{newline}");
    Ok(format!(
        "{}{}{}",
        &original[..close.start],
        section,
        &original[close.start..]
    ))
}

fn render_packages(
    folders: &[String],
    foreign: &[String],
    newline: &str,
    section_indent: &str,
    child_indent: &str,
) -> Result<String, String> {
    if folders.is_empty() && foreign.is_empty() {
        return Ok(format!("{newline}{section_indent}"));
    }
    let mut inner = String::new();
    for folder in folders {
        inner.push_str(newline);
        inner.push_str(child_indent);
        inner.push_str("<package path=\"LocalMods/");
        inner.push_str(&escape_attr(folder));
        inner.push_str("/filelist.xml\" />");
    }
    for element in foreign {
        inner.push_str(newline);
        inner.push_str(child_indent);
        inner.push_str(element);
    }
    inner.push_str(newline);
    inner.push_str(section_indent);
    Ok(inner)
}

/// Collects `<package>` elements that point outside `LocalMods`, so they are
/// preserved when the enabled local mods are rewritten.
fn foreign_packages(original: &str, section: Option<TagSpan>) -> Vec<String> {
    let Some(section) = section else {
        return Vec::new();
    };
    if section.self_closing {
        return Vec::new();
    }
    let Some(close) = find_close_tag(original, "regularpackages", section.end) else {
        return Vec::new();
    };
    let inner = &original[section.end..close.start];
    let mut foreign = Vec::new();
    let mut cursor = 0usize;
    while let Some(tag) = find_open_tag(inner, "package", cursor) {
        let end = if tag.self_closing {
            tag.end
        } else {
            find_close_tag(inner, "package", tag.end)
                .map(|close| close.end)
                .unwrap_or(tag.end)
        };
        let raw = &inner[tag.start..end];
        match attribute_from_raw(raw, "path") {
            Some(path) if !is_local_mods_path(&path) => foreign.push(raw.to_string()),
            _ => {}
        }
        cursor = end.max(tag.end);
    }
    foreign
}

fn attribute_from_raw(raw: &str, name: &str) -> Option<String> {
    let index = raw.find(name)?;
    let after_name = index + name.len();
    let rest = &raw[after_name..];
    let equals = rest.find('=')?;
    let value = rest[equals + 1..].trim_start();
    let quote = value.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let end = value[1..].find(quote)?;
    Some(unescape_attr(&value[1..1 + end]))
}

fn unescape_attr(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn is_local_mods_path(path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    normalized
        .split('/')
        .any(|segment| segment == LOCAL_MODS_PREFIX)
}

fn escape_attr(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            other => escaped.push(other),
        }
    }
    escaped
}

#[derive(Debug, Clone, Copy)]
struct TagSpan {
    start: usize,
    end: usize,
    self_closing: bool,
}

fn is_whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
}

fn skip_until(text: &str, from: usize, terminator: &str) -> usize {
    text[from..]
        .find(terminator)
        .map(|offset| from + offset + terminator.len())
        .unwrap_or(text.len())
}

/// Finds the next opening tag with the given name, skipping comments, CDATA
/// sections and processing instructions.
fn find_open_tag(text: &str, name: &str, from: usize) -> Option<TagSpan> {
    let bytes = text.as_bytes();
    let mut index = from;
    while index < bytes.len() {
        if bytes[index] != b'<' {
            index += 1;
            continue;
        }
        let rest = &text[index..];
        if rest.starts_with("<!--") {
            index = skip_until(text, index + 4, "-->");
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            index = skip_until(text, index + 9, "]]>");
            continue;
        }
        if rest.starts_with("<?") {
            index = skip_until(text, index + 2, "?>");
            continue;
        }
        if rest.starts_with("<!") {
            index = skip_until(text, index + 2, ">");
            continue;
        }

        let mut cursor = index + 1;
        if cursor < bytes.len() && matches!(bytes[cursor], b'/' | b'?' | b'!') {
            index = cursor;
            continue;
        }
        let name_start = cursor;
        while cursor < bytes.len()
            && !is_whitespace(bytes[cursor])
            && !matches!(bytes[cursor], b'>' | b'/')
        {
            cursor += 1;
        }
        let tag_name = &text[name_start..cursor];
        if tag_name != name {
            index = cursor.max(index + 1);
            continue;
        }

        let mut quote = 0u8;
        while cursor < bytes.len() {
            let byte = bytes[cursor];
            if quote != 0 {
                if byte == quote {
                    quote = 0;
                }
            } else if byte == b'"' || byte == b'\'' {
                quote = byte;
            } else if byte == b'>' {
                break;
            }
            cursor += 1;
        }
        if cursor >= bytes.len() {
            return None;
        }
        let self_closing = text[name_start..cursor].trim_end().ends_with('/');
        return Some(TagSpan {
            start: index,
            end: cursor + 1,
            self_closing,
        });
    }
    None
}

fn find_close_tag(text: &str, name: &str, from: usize) -> Option<TagSpan> {
    let needle = format!("</{name}");
    let mut search_from = from;
    while let Some(relative) = text[search_from..].find(&needle) {
        let start = search_from + relative;
        let after_name = start + needle.len();
        let bytes = text.as_bytes();
        if after_name < bytes.len()
            && (is_whitespace(bytes[after_name]) || bytes[after_name] == b'>')
        {
            let end = text[after_name..]
                .find('>')
                .map(|offset| after_name + offset + 1)?;
            return Some(TagSpan {
                start,
                end,
                self_closing: false,
            });
        }
        search_from = after_name;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<config language="English" autosaveintervalseconds="300">
  <!-- keep this comment -->
  <graphicssettings width="1920" height="1080" />
  <contentpackages>
    <corepackage path="Content/ContentPackages/Vanilla.xml" />
    <regularpackages>
      <package path="LocalMods/3012187347/filelist.xml" />
      <package path="LocalMods/3008781099/filelist.xml" />
      <package path="Workshop/NotLocal/filelist.xml" />
    </regularpackages>
  </contentpackages>
  <player name="Whth" />
</config>
"#;

    #[test]
    fn parses_core_and_local_packages() {
        let config = BaroConfig::from_str(SAMPLE).unwrap();
        assert_eq!(config.core_package(), "Content/ContentPackages/Vanilla.xml");
        assert_eq!(config.base_package_name(), "Vanilla");
        let folders = config.enabled_folders();
        assert_eq!(folders, vec!["3012187347", "3008781099"]);
        assert_eq!(config.mods()[0].workshop_id(), Some(3012187347));
    }

    #[test]
    fn parses_backslashes_and_ignores_empty_block() {
        let xml = r#"<config><contentpackages><corepackage path="Content\ContentPackages\Vanilla.xml" /><regularpackages><package path="LocalMods\42\filelist.xml" /></regularpackages></contentpackages></config>"#;
        let config = BaroConfig::from_str(xml).unwrap();
        assert_eq!(config.enabled_folders(), vec!["42"]);
        assert_eq!(config.mods()[0].path(), "LocalMods/42/filelist.xml");

        let empty = r#"<config><contentpackages><corepackage path="x.xml" /><regularpackages /></contentpackages></config>"#;
        assert!(BaroConfig::from_str(empty).unwrap().mods().is_empty());
    }

    #[test]
    fn parses_escaped_folder_names() {
        let xml = r#"<config><contentpackages><corepackage path="x.xml" /><regularpackages><package path="LocalMods/A&amp;B/filelist.xml" /></regularpackages></contentpackages></config>"#;
        let config = BaroConfig::from_str(xml).unwrap();
        assert_eq!(config.enabled_folders(), vec!["A&B"]);
    }

    #[test]
    fn rewrite_preserves_unrelated_content_and_order() {
        let updated =
            rewrite_regular_packages(SAMPLE, &["999".to_string(), "111".to_string()]).unwrap();
        assert!(updated.contains("<!-- keep this comment -->"));
        assert!(updated.contains(r#"<config language="English" autosaveintervalseconds="300">"#));
        assert!(updated.contains(r#"<corepackage path="Content/ContentPackages/Vanilla.xml" />"#));
        assert!(updated.contains(r#"<player name="Whth" />"#));
        assert!(updated.contains(r#"<package path="LocalMods/999/filelist.xml" />"#));
        assert!(updated.contains(r#"<package path="LocalMods/111/filelist.xml" />"#));
        assert!(updated.find("LocalMods/999").unwrap() < updated.find("LocalMods/111").unwrap());
        assert!(!updated.contains("3012187347"));
        assert!(updated.contains("Workshop/NotLocal"));
    }

    #[test]
    fn rewrite_handles_self_closing_and_missing_blocks() {
        let self_closing = r#"<config><contentpackages><corepackage path="x.xml" /><regularpackages/></contentpackages></config>"#;
        let updated = rewrite_regular_packages(self_closing, &["7".to_string()]).unwrap();
        assert!(updated.contains("<regularpackages>"));
        assert!(updated.contains(r#"<package path="LocalMods/7/filelist.xml" />"#));

        let missing = r#"<config><contentpackages><corepackage path="x.xml" /></contentpackages><player /></config>"#;
        let updated = rewrite_regular_packages(missing, &["8".to_string()]).unwrap();
        assert!(updated.contains("<regularpackages>"));
        assert!(updated.contains(r#"<package path="LocalMods/8/filelist.xml" />"#));
        assert!(updated.contains("<player />"));
    }

    #[test]
    fn rewrite_preserves_crlf_and_escapes_folder_names() {
        let original = "<config>\r\n<contentpackages>\r\n<regularpackages>\r\n</regularpackages>\r\n</contentpackages>\r\n</config>\r\n";
        let updated = rewrite_regular_packages(original, &["A&B".to_string()]).unwrap();
        assert!(updated.contains("\r\n"));
        assert!(updated.contains("A&amp;B"));
        assert!(!updated.contains("A&B"));
        assert_eq!(
            BaroConfig::from_str(&updated).unwrap().enabled_folders(),
            vec!["A&B"]
        );
    }

    #[test]
    fn rewrite_is_idempotent() {
        let once = rewrite_regular_packages(SAMPLE, &["5".to_string()]).unwrap();
        let twice = rewrite_regular_packages(&once, &["5".to_string()]).unwrap();
        assert_eq!(once, twice);
    }

    #[test]
    fn write_creates_backup_and_can_be_restored() {
        let dir = TempDir::new().unwrap();
        let config = dir.path().join("config_player.xml");
        fs::write(&config, SAMPLE).unwrap();
        let backups = dir.path().join("backups");

        let report = write_enabled_mods(&config, &["9".to_string()], &backups, 5).unwrap();
        assert!(report.changed);
        let backup = report.backup.unwrap();
        assert!(backup.exists());
        assert!(
            fs::read_to_string(&config)
                .unwrap()
                .contains("LocalMods/9/filelist.xml")
        );
        assert!(
            !fs::read_to_string(&backup)
                .unwrap()
                .contains("LocalMods/9/filelist.xml")
        );

        let restored = restore_config_backup(&config, &backup, &backups, 5).unwrap();
        assert!(fs::read_to_string(&config).unwrap().contains("3012187347"));
        assert!(restored.is_some());
    }

    #[test]
    fn write_is_a_no_op_when_order_matches() {
        let dir = TempDir::new().unwrap();
        let config = dir.path().join("config_player.xml");
        fs::write(&config, SAMPLE).unwrap();
        let backups = dir.path().join("backups");
        let report = write_enabled_mods(
            &config,
            &["3012187347".to_string(), "3008781099".to_string()],
            &backups,
            5,
        )
        .unwrap();
        assert!(!report.changed);
        assert!(!backups.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_write_keeps_the_previous_config() {
        use std::os::unix::fs::PermissionsExt;
        if std::env::var("USER").as_deref() == Ok("root") {
            return;
        }
        let dir = TempDir::new().unwrap();
        let config = dir.path().join("config_player.xml");
        fs::write(&config, SAMPLE).unwrap();
        let backups = dir.path().join("backups");

        // Make the config directory read-only so the atomic temporary file
        // cannot be created inside it.
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
        let result = write_enabled_mods(&config, &["9".to_string()], &backups, 5);
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();

        assert!(result.is_err());
        let contents = fs::read_to_string(&config).unwrap();
        assert!(contents.contains("3012187347"));
        assert!(!contents.contains("LocalMods/9/filelist.xml"));
    }

    #[test]
    fn invalid_folder_names_are_rejected() {
        let dir = TempDir::new().unwrap();
        let config = dir.path().join("config_player.xml");
        fs::write(&config, SAMPLE).unwrap();
        let error = write_enabled_mods(&config, &["../x".to_string()], &dir.path().join("b"), 5)
            .unwrap_err();
        assert!(error.contains("single path component"));
        assert!(fs::read_to_string(&config).unwrap().contains("3012187347"));
    }
}
