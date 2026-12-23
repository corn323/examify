use std::path::{Path, PathBuf};

pub const DATABASE_FILE_NAME: &str = "quiz_generator.db";
pub const LEGACY_DATABASE_FILE_NAME: &str = "quiz-studio.db";

/// Application data folder names used by previous releases (the Examify
/// productName era, the Electron era and the earlier Quiz Studio product).
/// The current data directory derives from the Tauri identifier
/// (quiz-generator, deliberately unchanged), so the Examify Studio
/// productName rename does not move existing data; these entries are a
/// safety net for installs that ever used a productName-based folder.
pub const LEGACY_DIR_NAMES: [&str; 7] = [
    "Examify",
    "examify",
    "quiz-app-nuxt",
    "Quiz Studio",
    "quiz-studio",
    "quiz_generator",
    "quiz-studio-app",
];

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub user_data: PathBuf,
    pub app_data_dir: PathBuf,
    pub search_roots: Vec<PathBuf>,
    pub database_file: PathBuf,
    pub assets_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub ocr_models_user_dir: PathBuf,
    pub ocr_models_bundled_dir: PathBuf,
}

fn has_current_database(directory: &Path) -> bool {
    [DATABASE_FILE_NAME, LEGACY_DATABASE_FILE_NAME]
        .iter()
        .any(|name| directory.join(name).is_file())
}

pub fn find_existing_user_data_directory(
    current_user_data: &Path,
    search_roots: &[PathBuf],
) -> Option<PathBuf> {
    if has_current_database(current_user_data) {
        return None;
    }
    for root in search_roots {
        for name in LEGACY_DIR_NAMES {
            let candidate = root.join(name);
            if candidate == current_user_data {
                continue;
            }
            if has_current_database(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn find_old_question_databases(search_roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for root in search_roots {
        for name in LEGACY_DIR_NAMES {
            let file = root.join(name).join("questions.db");
            if file.is_file() && !found.contains(&file) {
                found.push(file);
            }
        }
    }
    found
}

pub fn resolve_database_file(user_data: &Path) -> PathBuf {
    let preferred = user_data.join(DATABASE_FILE_NAME);
    if preferred.exists() {
        return preferred;
    }
    let legacy = user_data.join(LEGACY_DATABASE_FILE_NAME);
    if legacy.exists() {
        return legacy;
    }
    preferred
}

pub fn resolve_app_paths(
    user_data: PathBuf,
    app_data_dir: PathBuf,
    search_roots: Vec<PathBuf>,
    bundled_models: PathBuf,
) -> AppPaths {
    AppPaths {
        database_file: resolve_database_file(&user_data),
        assets_dir: user_data.join("assets"),
        backups_dir: user_data.join("backups"),
        ocr_models_user_dir: user_data.join("ocr-models"),
        ocr_models_bundled_dir: bundled_models,
        user_data,
        app_data_dir,
        search_roots,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("quiz-paths-{label}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn adopts_legacy_directory_when_current_is_empty() {
        let app_data = temp_dir("adopt");
        let legacy = app_data.join("Quiz Studio");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("quiz-studio.db"), b"").unwrap();
        let current = app_data.join("quiz_generator");
        assert_eq!(
            find_existing_user_data_directory(&current, std::slice::from_ref(&app_data)),
            Some(legacy)
        );
        std::fs::remove_dir_all(app_data).unwrap();
    }

    #[test]
    fn adopts_electron_data_directory() {
        let app_data = temp_dir("electron");
        let legacy = app_data.join("quiz-app-nuxt");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("quiz_generator.db"), b"").unwrap();
        let current = app_data.join("quiz_generator");
        assert_eq!(
            find_existing_user_data_directory(&current, std::slice::from_ref(&app_data)),
            Some(legacy)
        );
        std::fs::remove_dir_all(app_data).unwrap();
    }

    #[test]
    fn does_not_adopt_when_current_has_database() {
        let app_data = temp_dir("keep");
        let legacy = app_data.join("Quiz Studio");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("quiz-studio.db"), b"").unwrap();
        let current = app_data.join("quiz-app-nuxt");
        std::fs::create_dir_all(&current).unwrap();
        std::fs::write(current.join("quiz_generator.db"), b"").unwrap();
        assert_eq!(
            find_existing_user_data_directory(&current, std::slice::from_ref(&app_data)),
            None
        );
        std::fs::remove_dir_all(app_data).unwrap();
    }

    #[test]
    fn prefers_new_database_name_but_keeps_legacy_one() {
        let user_data = temp_dir("dbname");
        std::fs::write(user_data.join("quiz-studio.db"), b"").unwrap();
        assert_eq!(
            resolve_database_file(&user_data),
            user_data.join("quiz-studio.db")
        );
        std::fs::write(user_data.join("quiz_generator.db"), b"").unwrap();
        assert_eq!(
            resolve_database_file(&user_data),
            user_data.join("quiz_generator.db")
        );
        std::fs::remove_dir_all(user_data).unwrap();
    }
}
