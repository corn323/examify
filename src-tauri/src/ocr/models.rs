use crate::error::{AppError, AppResult};
use crate::model::{OcrModelConfig, OcrModelFileInfo, OcrModelInfo};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFileSpec {
    pub name: String,
    pub sha256: String,
    pub size_bytes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPackManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub license: String,
    #[serde(default)]
    pub config: Option<OcrModelConfig>,
    pub files: Vec<ModelFileSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryFile {
    pub schema_version: u32,
    #[serde(default)]
    pub models: Vec<ModelPackManifest>,
}

#[derive(Debug, Clone)]
pub struct ResolvedModel {
    pub manifest: ModelPackManifest,
    pub directory: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelFileStatus {
    Present,
    Missing,
    SizeMismatch,
}

const MAX_ID_LENGTH: usize = 64;
const MAX_FILE_NAME_LENGTH: usize = 255;

pub fn sha256_file(path: &Path) -> AppResult<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.len() == 4
            && upper.as_bytes()[3].is_ascii_digit())
}

/// A single, plain path component: no separators, no drive/root prefix, no
/// `..`, no control or Windows-reserved characters, no trailing dot or space.
fn validate_path_component(value: &str, label: &str, max_length: usize) -> AppResult<()> {
    if value.is_empty() || value.len() > max_length {
        return Err(AppError::handler(format!("{label} 長度不正確")));
    }
    if value == "." || value == ".." || value.contains("..") {
        return Err(AppError::handler(format!("{label} 不可包含路徑穿越")));
    }
    if value.chars().any(|ch| {
        ch.is_control() || matches!(ch, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*')
    }) {
        return Err(AppError::handler(format!("{label} 包含不合法字元")));
    }
    if value.starts_with('.') || value.ends_with('.') || value.ends_with(' ') {
        return Err(AppError::handler(format!("{label} 開頭或結尾不正確")));
    }
    let path = Path::new(value);
    let mut components = path.components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(component)), None) if component == value => {}
        _ => return Err(AppError::handler(format!("{label} 必須是單一檔名"))),
    }
    if is_windows_reserved_name(value) {
        return Err(AppError::handler(format!("{label} 使用了系統保留名稱")));
    }
    Ok(())
}

fn validate_manifest(manifest: &ModelPackManifest) -> AppResult<()> {
    validate_path_component(&manifest.id, "模型 id", MAX_ID_LENGTH)?;
    if manifest.files.is_empty() {
        return Err(AppError::handler("模型 manifest 沒有列出任何檔案"));
    }
    let mut names = HashSet::new();
    for file in &manifest.files {
        validate_path_component(&file.name, "模型檔名", MAX_FILE_NAME_LENGTH)?;
        if !names.insert(file.name.as_str()) {
            return Err(AppError::handler(format!(
                "模型 manifest 重複列出檔案 {}",
                file.name
            )));
        }
        if file.size_bytes <= 0 {
            return Err(AppError::handler(format!(
                "模型 manifest 中 {} 的大小不正確",
                file.name
            )));
        }
        let valid_hash = file.sha256.len() == 64
            && file
                .sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        if !valid_hash {
            return Err(AppError::handler(format!(
                "模型 manifest 中 {} 的 SHA-256 格式不正確",
                file.name
            )));
        }
    }
    Ok(())
}

fn read_registry(directory: &Path) -> Vec<ModelPackManifest> {
    let manifest_path = directory.join("manifest.json");
    if !manifest_path.is_file() {
        return Vec::new();
    }
    let Ok(text) = std::fs::read_to_string(manifest_path) else {
        return Vec::new();
    };
    let Ok(parsed) = serde_json::from_str::<RegistryFile>(&text) else {
        return Vec::new();
    };
    parsed
        .models
        .into_iter()
        .filter(|model| validate_manifest(model).is_ok())
        .collect()
}

pub fn inspect_model_directory(
    manifest: &ModelPackManifest,
    directory: &Path,
) -> Vec<ModelFileStatus> {
    manifest
        .files
        .iter()
        .map(|file| {
            if validate_path_component(&file.name, "模型檔名", MAX_FILE_NAME_LENGTH).is_err() {
                return ModelFileStatus::Missing;
            }
            let file_path = directory.join(&file.name);
            let Ok(metadata) = std::fs::metadata(file_path) else {
                return ModelFileStatus::Missing;
            };
            if metadata.len() as i64 == file.size_bytes {
                ModelFileStatus::Present
            } else {
                ModelFileStatus::SizeMismatch
            }
        })
        .collect()
}

#[derive(Clone)]
pub struct OcrModelStore {
    bundled_dir: PathBuf,
    user_dir: PathBuf,
}

impl OcrModelStore {
    pub fn new(bundled_dir: PathBuf, user_dir: PathBuf) -> Self {
        Self {
            bundled_dir,
            user_dir,
        }
    }

    fn directories(&self) -> [&Path; 2] {
        [&self.user_dir, &self.bundled_dir]
    }

    pub fn list(&self) -> Vec<OcrModelInfo> {
        let mut seen: HashSet<String> = HashSet::new();
        let mut result: Vec<OcrModelInfo> = Vec::new();
        for directory in self.directories() {
            for manifest in read_registry(directory) {
                if !seen.insert(manifest.id.clone()) {
                    continue;
                }
                let model_dir = directory.join(&manifest.id);
                let statuses = inspect_model_directory(&manifest, &model_dir);
                let files: Vec<OcrModelFileInfo> = manifest
                    .files
                    .iter()
                    .zip(statuses.iter())
                    .map(|(file, status)| OcrModelFileInfo {
                        name: file.name.clone(),
                        size_bytes: file.size_bytes,
                        present: *status == ModelFileStatus::Present,
                    })
                    .collect();
                result.push(OcrModelInfo {
                    id: manifest.id.clone(),
                    name: manifest.name.clone(),
                    version: manifest.version.clone(),
                    installed: files.iter().all(|file| file.present),
                    directory: model_dir.to_string_lossy().into_owned(),
                    total_size_bytes: files.iter().map(|file| file.size_bytes).sum(),
                    description: manifest.description.clone(),
                    files,
                });
            }
        }
        result
    }

    pub fn resolve(&self, id: &str) -> Option<ResolvedModel> {
        for directory in self.directories() {
            let Some(manifest) = read_registry(directory)
                .into_iter()
                .find(|model| model.id == id)
            else {
                continue;
            };
            let model_dir = directory.join(id);
            let statuses = inspect_model_directory(&manifest, &model_dir);
            if statuses
                .iter()
                .all(|status| *status == ModelFileStatus::Present)
            {
                return Some(ResolvedModel {
                    manifest,
                    directory: model_dir,
                });
            }
        }
        None
    }

    pub fn verify(&self, id: &str) -> AppResult<(bool, Vec<String>)> {
        let Some(resolved) = self.resolve(id) else {
            return Ok((false, vec!["模型未安裝或檔案不完整".into()]));
        };
        let mut problems = Vec::new();
        for file in &resolved.manifest.files {
            let actual = sha256_file(&resolved.directory.join(&file.name))?;
            if actual != file.sha256 {
                problems.push(format!("{} 檔案內容驗證失敗", file.name));
            }
        }
        Ok((problems.is_empty(), problems))
    }

    pub fn import_from_folder(&self, folder: &Path) -> AppResult<OcrModelInfo> {
        let canonical_folder = folder
            .canonicalize()
            .map_err(|_| AppError::handler("找不到模型資料夾"))?;
        if !canonical_folder.is_dir() {
            return Err(AppError::handler("模型來源必須是資料夾"));
        }
        let manifest_path = canonical_folder.join("manifest.json");
        if !manifest_path.is_file() {
            return Err(AppError::handler("模型資料夾中找不到 manifest.json"));
        }
        let parsed: RegistryFile = serde_json::from_str(&std::fs::read_to_string(manifest_path)?)?;
        let manifest = parsed
            .models
            .into_iter()
            .next()
            .ok_or_else(|| AppError::handler("manifest.json 中沒有模型資訊"))?;
        validate_manifest(&manifest)?;

        let mut problems: Vec<String> = Vec::new();
        let mut source_files: Vec<(String, PathBuf)> = Vec::new();
        for file in &manifest.files {
            let file_path = canonical_folder.join(&file.name);
            let canonical_file = match file_path.canonicalize() {
                Ok(path) => path,
                Err(_) => {
                    problems.push(format!("缺少檔案 {}", file.name));
                    continue;
                }
            };
            if canonical_file.parent() != Some(canonical_folder.as_path()) {
                problems.push(format!("{} 不在模型資料夾內", file.name));
                continue;
            }
            if !canonical_file.is_file() {
                problems.push(format!("缺少檔案 {}", file.name));
                continue;
            }
            let metadata = std::fs::metadata(&canonical_file)?;
            if metadata.len() as i64 != file.size_bytes {
                problems.push(format!("{} 檔案大小不符", file.name));
                continue;
            }
            if sha256_file(&canonical_file)? != file.sha256 {
                problems.push(format!("{} 檔案驗證失敗", file.name));
                continue;
            }
            source_files.push((file.name.clone(), canonical_file));
        }
        if !problems.is_empty() {
            return Err(AppError::handler(format!(
                "模型驗證失敗：{}",
                problems.join("、")
            )));
        }

        let canonical_user_dir = {
            std::fs::create_dir_all(&self.user_dir)?;
            self.user_dir.canonicalize()?
        };
        let target_dir = canonical_user_dir.join(&manifest.id);
        if !target_dir.starts_with(&canonical_user_dir) {
            return Err(AppError::handler("模型安裝路徑不合法"));
        }
        std::fs::create_dir_all(&target_dir)?;
        let canonical_target = target_dir.canonicalize()?;
        if !canonical_target.starts_with(&canonical_user_dir) {
            return Err(AppError::handler("模型安裝路徑不合法"));
        }
        for (name, source) in &source_files {
            let destination = canonical_target.join(name);
            if destination
                .symlink_metadata()
                .map(|metadata| metadata.file_type().is_symlink())
                .unwrap_or(false)
            {
                std::fs::remove_file(&destination)?;
            }
            std::fs::copy(source, &destination)?;
        }

        let registry_path = canonical_user_dir.join("manifest.json");
        let mut registry: RegistryFile = if registry_path.is_file() {
            serde_json::from_str(&std::fs::read_to_string(&registry_path)?).unwrap_or(
                RegistryFile {
                    schema_version: 1,
                    models: Vec::new(),
                },
            )
        } else {
            RegistryFile {
                schema_version: 1,
                models: Vec::new(),
            }
        };
        registry.models.retain(|model| model.id != manifest.id);
        registry.models.push(manifest.clone());
        let serialized = serde_json::to_string_pretty(&registry)?;
        let temp_path = canonical_user_dir.join(format!(".manifest-{}.tmp", uuid::Uuid::new_v4()));
        std::fs::write(&temp_path, serialized)?;
        if std::fs::rename(&temp_path, &registry_path).is_err() {
            let _ = std::fs::remove_file(&registry_path);
            std::fs::rename(&temp_path, &registry_path)?;
        }

        self.list()
            .into_iter()
            .find(|model| model.id == manifest.id)
            .ok_or_else(|| AppError::handler("模型匯入後無法讀取"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> ModelPackManifest {
        ModelPackManifest {
            id: "test-model".into(),
            name: "Test".into(),
            version: "1.0.0".into(),
            description: "test".into(),
            license: "MIT".into(),
            config: None,
            files: vec![ModelFileSpec {
                name: "model.onnx".into(),
                sha256: "a".repeat(64),
                size_bytes: 3,
            }],
        }
    }

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("quiz-model-{label}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn inspects_missing_and_present_files() {
        let dir = temp_dir("inspect");
        let statuses = inspect_model_directory(&manifest(), &dir);
        assert_eq!(statuses, vec![ModelFileStatus::Missing]);
        std::fs::write(dir.join("model.onnx"), b"abc").unwrap();
        let statuses = inspect_model_directory(&manifest(), &dir);
        assert_eq!(statuses, vec![ModelFileStatus::Present]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn accepts_a_plain_manifest() {
        assert!(validate_manifest(&manifest()).is_ok());
    }

    #[test]
    fn rejects_unsafe_model_ids() {
        for id in [
            "",
            ".",
            "..",
            "../escape",
            "..\\escape",
            "nested/model",
            "nested\\model",
            "C:\\model",
            "/absolute",
            ".hidden",
            "trailing.",
            "trailing ",
            "bad:name",
            "bad\u{0}name",
            "CON",
            &"a".repeat(65),
        ] {
            let mut candidate = manifest();
            candidate.id = id.to_string();
            assert!(
                validate_manifest(&candidate).is_err(),
                "id should be rejected: {id:?}"
            );
        }
    }

    #[test]
    fn rejects_unsafe_file_names() {
        for name in [
            "",
            ".",
            "..",
            "../model.onnx",
            "..\\model.onnx",
            "sub/model.onnx",
            "sub\\model.onnx",
            "C:\\model.onnx",
            "/model.onnx",
            ".hidden.onnx",
            "model.onnx.",
            "CON.onnx",
            "lpt1",
            "bad|name.onnx",
        ] {
            let mut candidate = manifest();
            candidate.files[0].name = name.to_string();
            assert!(
                validate_manifest(&candidate).is_err(),
                "file name should be rejected: {name:?}"
            );
        }
    }

    #[test]
    fn rejects_duplicate_or_invalid_file_specs() {
        let mut duplicate = manifest();
        duplicate.files.push(duplicate.files[0].clone());
        assert!(validate_manifest(&duplicate).is_err());

        let mut bad_hash = manifest();
        bad_hash.files[0].sha256 = "not-a-hash".into();
        assert!(validate_manifest(&bad_hash).is_err());

        let mut zero_size = manifest();
        zero_size.files[0].size_bytes = 0;
        assert!(validate_manifest(&zero_size).is_err());
    }

    #[test]
    fn registry_skips_malicious_entries() {
        let dir = temp_dir("registry");
        let mut malicious = manifest();
        malicious.id = "../escape".into();
        let registry = RegistryFile {
            schema_version: 1,
            models: vec![malicious, manifest()],
        };
        std::fs::write(
            dir.join("manifest.json"),
            serde_json::to_string(&registry).unwrap(),
        )
        .unwrap();
        let models = read_registry(&dir);
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "test-model");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn import_rejects_manifest_that_escapes_the_folder() {
        let root = temp_dir("import");
        let source = root.join("source");
        let models = root.join("models");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(root.join("outside.bin"), b"abc").unwrap();

        let mut malicious = manifest();
        malicious.files[0].name = "../outside.bin".into();
        malicious.files[0].sha256 = hex::encode(Sha256::digest(b"abc"));
        let registry = RegistryFile {
            schema_version: 1,
            models: vec![malicious],
        };
        std::fs::write(
            source.join("manifest.json"),
            serde_json::to_string(&registry).unwrap(),
        )
        .unwrap();

        let store = OcrModelStore::new(root.join("bundled"), models.clone());
        assert!(store.import_from_folder(&source).is_err());
        assert!(!models.join("test-model").exists());
        assert!(root.join("outside.bin").is_file());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn import_copies_only_validated_files() {
        let root = temp_dir("valid-import");
        let source = root.join("source");
        let models = root.join("models");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("model.onnx"), b"abc").unwrap();

        let mut valid = manifest();
        valid.files[0].sha256 = hex::encode(Sha256::digest(b"abc"));
        let registry = RegistryFile {
            schema_version: 1,
            models: vec![valid],
        };
        std::fs::write(
            source.join("manifest.json"),
            serde_json::to_string(&registry).unwrap(),
        )
        .unwrap();

        let store = OcrModelStore::new(root.join("bundled"), models.clone());
        let info = store.import_from_folder(&source).unwrap();
        assert_eq!(info.id, "test-model");
        assert!(info.installed);
        assert_eq!(
            std::fs::read(models.join("test-model").join("model.onnx")).unwrap(),
            b"abc"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
