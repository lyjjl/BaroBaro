//! Best-effort verification of Barotrauma's `expectedhash`.
//!
//! The game calculates an MD5 over the hashes of the files listed in
//! `filelist.xml`, followed by the package name and mod version. Text files are
//! hashed with whitespace removed, submarine files byte-perfect, and a few
//! content types contribute a blank hash. This mirrors
//! `ContentPackage.CalculateHash` and `ContentFile.CalculateHash`.

use crate::BarotraumaMod;
use md5::{Digest, Md5};
use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};
use std::fs;
use std::path::{Path, PathBuf};

use crate::mods::HashStatus;

#[derive(Debug, Clone)]
pub struct IntegrityResult {
    pub status: HashStatus,
    pub actual_hash: Option<String>,
    pub detail: Option<String>,
    pub content_files: u64,
}

const HASH_COMPATIBLE_VERSION: [u32; 4] = [1, 1, 0, 0];

pub fn verify_content_package(
    filelist: &Path,
    mod_dir: &Path,
    package: &BarotraumaMod,
) -> IntegrityResult {
    let expected = package.expected_hash.trim();
    if expected.is_empty() {
        let content_files = read_file_elements(filelist)
            .map(|files| files.len() as u64)
            .unwrap_or(0);
        return IntegrityResult {
            status: HashStatus::NotProvided,
            actual_hash: None,
            detail: None,
            content_files,
        };
    }

    if let Some(version) = parse_version(&package.game_version)
        && version < HASH_COMPATIBLE_VERSION
    {
        let content_files = read_file_elements(filelist)
            .map(|files| files.len() as u64)
            .unwrap_or(0);
        return IntegrityResult {
            status: HashStatus::Legacy,
            actual_hash: None,
            detail: Some(format!(
                "gameversion {} predates hash verification",
                package.game_version
            )),
            content_files,
        };
    }

    let files = match read_file_elements(filelist) {
        Ok(files) => files,
        Err(error) => {
            return IntegrityResult {
                status: HashStatus::Unknown,
                actual_hash: None,
                detail: Some(error),
                content_files: 0,
            };
        }
    };

    let content_files = files.len() as u64;
    let mut package_hasher = Md5::new();
    for element in files {
        let Some(raw_path) = element.file else {
            continue;
        };
        let path = resolve_path(&raw_path, mod_dir);
        if !path.is_file() {
            return IntegrityResult {
                status: HashStatus::Missing,
                actual_hash: None,
                detail: Some(format!("missing file: {}", path.display())),
                content_files: 1,
            };
        }

        let mode = hash_mode(&element.name);
        let digest = match mode {
            HashMode::Blank => [0u8; 16],
            HashMode::BytePerfect => match fs::read(&path) {
                Ok(bytes) => Md5::digest(bytes).into(),
                Err(error) => {
                    return IntegrityResult {
                        status: HashStatus::Missing,
                        actual_hash: None,
                        detail: Some(format!("cannot read {}: {error}", path.display())),
                        content_files: 1,
                    };
                }
            },
            HashMode::Text => match fs::read(&path) {
                Ok(bytes) => {
                    // .NET's File.ReadAllText detects and strips a UTF-8 BOM.
                    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
                    let text = String::from_utf8_lossy(bytes);
                    let stripped: String = text.chars().filter(|c| !c.is_whitespace()).collect();
                    Md5::digest(stripped.as_bytes()).into()
                }
                Err(error) => {
                    return IntegrityResult {
                        status: HashStatus::Missing,
                        actual_hash: None,
                        detail: Some(format!("cannot read {}: {error}", path.display())),
                        content_files: 1,
                    };
                }
            },
        };
        package_hasher.update(digest);
    }

    package_hasher.update(package.name.trim().as_bytes());
    let mod_version = if package.mod_version.is_empty() {
        "1.0.0"
    } else {
        package.mod_version.as_str()
    };
    package_hasher.update(mod_version.as_bytes());
    let actual: String = package_hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect();

    let status = if actual.eq_ignore_ascii_case(expected) {
        HashStatus::Verified
    } else {
        HashStatus::Mismatch
    };
    IntegrityResult {
        status,
        actual_hash: Some(actual),
        detail: None,
        content_files,
    }
}

#[derive(Debug, Clone, Copy)]
enum HashMode {
    Blank,
    BytePerfect,
    Text,
}

#[derive(Debug)]
struct FileElement {
    name: String,
    file: Option<String>,
}

fn hash_mode(name: &str) -> HashMode {
    match name.to_ascii_lowercase().as_str() {
        "other"
        | "none"
        | "uistyle"
        | "sounds"
        | "particles"
        | "backgroundcreatureprefabs"
        | "serverexecutable" => HashMode::Blank,
        "submarine" | "outpost" | "outpostmodule" | "beaconstation" | "wreck"
        | "nonplayersubmarine" | "enemysubmarine" => HashMode::BytePerfect,
        _ => HashMode::Text,
    }
}

fn read_file_elements(filelist: &Path) -> Result<Vec<FileElement>, String> {
    let xml = fs::read_to_string(filelist)
        .map_err(|error| format!("cannot read {}: {error}", filelist.display()))?;
    let mut reader = Reader::from_str(&xml);
    reader.config_mut().trim_text(true);
    let mut buffer = Vec::new();
    let mut direct = Vec::new();
    let mut groups: Vec<Vec<FileElement>> = Vec::new();
    let mut group_depth = 0usize;
    let mut root_depth = 0usize;

    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(element)) => {
                let name = String::from_utf8_lossy(element.name().as_ref()).to_string();
                if root_depth == 0 {
                    root_depth = 1;
                } else if group_depth == 0 && name.eq_ignore_ascii_case("FileGroup") {
                    group_depth = 1;
                    groups.push(Vec::new());
                } else if group_depth > 0 {
                    if !name.eq_ignore_ascii_case("Conditional") {
                        if let Some(file) = attribute(&element, &reader, b"file")? {
                            groups.last_mut().unwrap().push(FileElement {
                                name,
                                file: Some(file),
                            });
                        }
                    }
                    group_depth += 1;
                } else if !name.eq_ignore_ascii_case("Dependency") {
                    if let Some(file) = attribute(&element, &reader, b"file")? {
                        direct.push(FileElement {
                            name,
                            file: Some(file),
                        });
                    }
                }
            }
            Ok(Event::Empty(element)) => {
                let name = String::from_utf8_lossy(element.name().as_ref()).to_string();
                if root_depth == 0 {
                    root_depth = 1;
                } else if group_depth > 0 {
                    if !name.eq_ignore_ascii_case("Conditional")
                        && let Some(file) = attribute(&element, &reader, b"file")?
                    {
                        groups.last_mut().unwrap().push(FileElement {
                            name,
                            file: Some(file),
                        });
                    }
                } else if !name.eq_ignore_ascii_case("Dependency")
                    && !name.eq_ignore_ascii_case("FileGroup")
                    && let Some(file) = attribute(&element, &reader, b"file")?
                {
                    direct.push(FileElement {
                        name,
                        file: Some(file),
                    });
                }
            }
            Ok(Event::End(element)) => {
                if group_depth > 0 {
                    group_depth -= 1;
                } else if element
                    .name()
                    .as_ref()
                    .eq_ignore_ascii_case(b"contentpackage")
                {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(error) => return Err(format!("cannot parse {}: {error}", filelist.display())),
            _ => {}
        }
        buffer.clear();
    }

    direct.extend(groups.into_iter().flatten());
    Ok(direct)
}

fn attribute(
    element: &quick_xml::events::BytesStart<'_>,
    reader: &Reader<&[u8]>,
    name: &[u8],
) -> Result<Option<String>, String> {
    for attribute in element.attributes().flatten() {
        if attribute.key.as_ref() == name {
            return attribute
                .decoded_and_normalized_value(XmlVersion::Implicit1_0, reader.decoder())
                .map(|value| Some(value.into_owned()))
                .map_err(|error| error.to_string());
        }
    }
    Ok(None)
}

fn resolve_path(raw: &str, mod_dir: &Path) -> PathBuf {
    let mut value = raw.replace('\\', "/");
    if value.len() >= "%ModDir%".len() && value[.."%ModDir%".len()].eq_ignore_ascii_case("%ModDir%")
    {
        value.replace_range(.."%ModDir%".len(), &mod_dir.to_string_lossy());
    }
    let path = PathBuf::from(value);
    if path.is_absolute() {
        path
    } else {
        mod_dir.join(path)
    }
}

fn parse_version(value: &str) -> Option<[u32; 4]> {
    let mut parts = [0u32; 4];
    for (index, part) in value.split('.').take(4).enumerate() {
        parts[index] = part.parse().ok()?;
    }
    Some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn package(name: &str, version: &str, expected: &str) -> BarotraumaMod {
        BarotraumaMod {
            name: name.to_string(),
            mod_version: version.to_string(),
            expected_hash: expected.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn verifies_a_hashless_only_package() {
        let dir = TempDir::new().unwrap();
        let filelist = dir.path().join("filelist.xml");
        fs::write(
            &filelist,
            r#"<contentpackage name="Test" modversion="1.0" expectedhash="0" gameversion="1.15.34.1"><Other file="%ModDir%/image.png"/></contentpackage>"#,
        )
        .unwrap();
        fs::write(dir.path().join("image.png"), b"not hashed").unwrap();
        let expected = {
            let mut hasher = Md5::new();
            hasher.update([0u8; 16]);
            hasher.update(b"Test");
            hasher.update(b"1.0");
            hasher
                .finalize()
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<String>()
        };
        let package = package("Test", "1.0", &expected);
        let result = verify_content_package(&filelist, dir.path(), &package);
        assert_eq!(result.status, HashStatus::Verified);
        assert_eq!(result.actual_hash.as_deref(), Some(expected.as_str()));
    }

    #[test]
    fn text_hash_ignores_whitespace_and_reports_mismatch() {
        let dir = TempDir::new().unwrap();
        let filelist = dir.path().join("filelist.xml");
        fs::write(
            &filelist,
            r#"<contentpackage name="Test" modversion="1.0" expectedhash="DEADBEEF" gameversion="1.15.34.1"><Text file="%ModDir%/a.xml"/></contentpackage>"#,
        )
        .unwrap();
        fs::write(dir.path().join("a.xml"), b"<a>\n  x </a>").unwrap();
        let package = package("Test", "1.0", "DEADBEEF");
        let result = verify_content_package(&filelist, dir.path(), &package);
        assert_eq!(result.status, HashStatus::Mismatch);
        assert!(result.actual_hash.is_some());
    }

    #[test]
    fn text_hash_ignores_bom_and_whitespace() {
        let dir = TempDir::new().unwrap();
        let filelist = dir.path().join("filelist.xml");
        fs::write(
            &filelist,
            r#"<contentpackage name="Test" modversion="1.0" expectedhash="DEADBEEF" gameversion="1.15.34.1"><Text file="%ModDir%/a.xml"/></contentpackage>"#,
        )
        .unwrap();
        fs::write(dir.path().join("a.xml"), b"\xEF\xBB\xBF<a> x </a>\n").unwrap();
        let expected = {
            let mut hasher = Md5::new();
            hasher.update(Md5::digest(b"<a>x</a>"));
            hasher.update(b"Test");
            hasher.update(b"1.0");
            hasher
                .finalize()
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<String>()
        };
        let package = package("Test", "1.0", &expected);
        let result = verify_content_package(&filelist, dir.path(), &package);
        assert_eq!(result.status, HashStatus::Verified);
    }

    #[test]
    fn missing_files_are_reported() {
        let dir = TempDir::new().unwrap();
        let filelist = dir.path().join("filelist.xml");
        fs::write(
            &filelist,
            r#"<contentpackage name="Test" modversion="1.0" expectedhash="DEADBEEF" gameversion="1.15.34.1"><Text file="%ModDir%/missing.xml"/></contentpackage>"#,
        )
        .unwrap();
        let package = package("Test", "1.0", "DEADBEEF");
        let result = verify_content_package(&filelist, dir.path(), &package);
        assert_eq!(result.status, HashStatus::Missing);
        assert!(result.detail.unwrap().contains("missing.xml"));
    }

    #[test]
    fn old_game_versions_skip_verification() {
        let dir = TempDir::new().unwrap();
        let filelist = dir.path().join("filelist.xml");
        fs::write(
            &filelist,
            r#"<contentpackage name="Test" modversion="1.0" expectedhash="DEADBEEF" gameversion="1.0.9.0"><Text file="x.xml"/></contentpackage>"#,
        )
        .unwrap();
        let mut package = package("Test", "1.0", "DEADBEEF");
        package.game_version = "1.0.9.0".to_string();
        let result = verify_content_package(&filelist, dir.path(), &package);
        assert_eq!(result.status, HashStatus::Legacy);
    }
}
