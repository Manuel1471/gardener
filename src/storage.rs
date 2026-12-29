use crate::model::{ACCENT_COLORS, GitProfile, GitProvider, ProfileStore, slugify};
use crate::ssh::DiscoveredSshAccount;
use std::fs;
use std::path::PathBuf;

pub fn home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

pub fn gardener_config_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let base = dirs::config_dir().unwrap_or_else(|| home_dir().join(".config"));
        base.join("gardener")
    }
    #[cfg(not(target_os = "windows"))]
    {
        // Use ~/.config/gardener on macOS & Linux to avoid macOS TCC
        // restrictions and spaces in ~/Library/Application Support/.
        home_dir().join(".config").join("gardener")
    }
}

#[cfg(target_os = "macos")]
fn legacy_macos_profiles_path() -> Option<PathBuf> {
    let legacy = dirs::config_dir()?.join("gardener").join("profiles.json");
    if legacy != profiles_json_path() && legacy.exists() {
        Some(legacy)
    } else {
        None
    }
}

pub fn profiles_json_path() -> PathBuf {
    gardener_config_dir().join("profiles.json")
}

pub fn profiles_gitconfig_dir() -> PathBuf {
    gardener_config_dir().join("profiles")
}

pub fn gardener_gitconfig_inc_path() -> PathBuf {
    gardener_config_dir().join("gitconfig.inc")
}

pub fn gardener_ssh_dir() -> PathBuf {
    home_dir().join(".ssh").join("gardener")
}

pub fn default_key_path_for_slug(slug: &str) -> PathBuf {
    gardener_ssh_dir().join(format!("id_ed25519_{}", slug))
}

pub fn load_store() -> Result<ProfileStore, String> {
    let path = profiles_json_path();
    if !path.exists() {
        #[cfg(target_os = "macos")]
        if let Some(legacy) = legacy_macos_profiles_path() {
            if let Ok(raw) = fs::read_to_string(&legacy) {
                if let Ok(store) = serde_json::from_str::<ProfileStore>(&raw) {
                    let _ = save_store(&store);
                    return Ok(store);
                }
            }
        }
        return Ok(ProfileStore::default());
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("No se pudo leer {}: {}", path.display(), e))?;
    serde_json::from_str(&raw)
        .map_err(|e| format!("Error al parsear {}: {}", path.display(), e))
}

pub fn save_store(store: &ProfileStore) -> Result<(), String> {
    let dir = gardener_config_dir();
    fs::create_dir_all(&dir)
        .map_err(|e| format!("No se pudo crear {}: {}", dir.display(), e))?;
    let path = profiles_json_path();
    let json = serde_json::to_string_pretty(store)
        .map_err(|e| format!("Error al serializar perfiles: {}", e))?;
    fs::write(&path, json)
        .map_err(|e| format!("No se pudo escribir {}: {}", path.display(), e))
}

pub fn make_unique_id(existing: &[GitProfile], base_label: &str) -> String {
    let base = slugify(base_label);
    if !existing.iter().any(|p| p.id == base) {
        return base;
    }
    for i in 2..1000 {
        let candidate = format!("{}-{}", base, i);
        if !existing.iter().any(|p| p.id == candidate) {
            return candidate;
        }
    }
    format!("{}-alt", base)
}

pub fn build_profile(
    existing: &[GitProfile],
    label: String,
    git_name: String,
    git_email: String,
    provider: GitProvider,
    ssh_host_alias: String,
    color: String,
    signing_enabled: bool,
) -> GitProfile {
    let id = make_unique_id(existing, &label);
    let alias = if ssh_host_alias.trim().is_empty() {
        format!("{}-{}", provider.default_alias_prefix(), id)
    } else {
        ssh_host_alias.trim().to_string()
    };
    let ssh_key_path = default_key_path_for_slug(&id);
    GitProfile {
        id,
        label: label.trim().to_string(),
        git_name: git_name.trim().to_string(),
        git_email: git_email.trim().to_string(),
        provider,
        ssh_host_alias: alias,
        ssh_key_path,
        directories: Vec::new(),
        signing_enabled,
        color,
    }
}

pub fn build_profile_from_discovered(
    existing: &[GitProfile],
    item: &DiscoveredSshAccount,
) -> GitProfile {
    let id = make_unique_id(existing, &item.label);
    let color = ACCENT_COLORS[existing.len() % ACCENT_COLORS.len()].to_string();
    GitProfile {
        id,
        label: item.label.clone(),
        git_name: item.git_name.clone(),
        git_email: item.git_email.clone(),
        provider: item.provider.clone(),
        ssh_host_alias: item.ssh_host_alias.clone(),
        ssh_key_path: item.ssh_key_path.clone(),
        directories: Vec::new(),
        signing_enabled: false,
        color,
    }
}
