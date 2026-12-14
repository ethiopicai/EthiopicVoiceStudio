//! User-selected tools and download profile. These choices never grant download permission.
use resource_packs::studio::Hardware;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Options {
    pub profile: Profile,
    pub recognition: bool,
    pub speech: bool,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Profile {
    Compact,
    Hardware,
}
impl Options {
    pub fn validate(&self) -> Result<(), String> {
        if !self.recognition && !self.speech {
            return Err("Choose at least one voice tool, or leave setup for later.".into());
        }
        Ok(())
    }
    pub fn readiness(&self, recognition: bool, speech: bool) -> (bool, bool) {
        (!self.recognition || recognition, !self.speech || speech)
    }
    pub fn title(&self) -> String {
        let tools = match (self.recognition, self.speech) {
            (true, true) => "Transcription, Dictation and Text to Speech",
            (true, false) => "Transcription and Dictation",
            _ => "Text to Speech",
        };
        format!(
            "{tools} · {}",
            if self.profile == Profile::Compact {
                "Smaller download"
            } else {
                "Hardware optimized"
            }
        )
    }
}
pub fn load(root: &Path) -> Options {
    if let Some(saved) = fs::read(root.join("voice-setup-options.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Options>(&bytes).ok())
        .filter(|options| options.validate().is_ok())
    {
        return saved;
    }
    // Upgrades keep their existing GPU/model choices. Barebones installs start small.
    let existing = [
        "voice-tools-approval.json",
        "voice-setup-progress.json",
        "asr/active/installation.json",
        "tts-runtime/active/installation.json",
        "studio-runtime/active/installation.json",
    ]
    .iter()
    .any(|path| root.join(path).is_file());
    Options {
        profile: if existing {
            Profile::Hardware
        } else {
            Profile::Compact
        },
        recognition: true,
        speech: existing,
    }
}
pub fn save(root: &Path, options: &Options) -> Result<(), String> {
    options.validate()?;
    let path = root.join("voice-setup-options.json");
    let pending = root.join("voice-setup-options.pending");
    if root.is_symlink() || path.is_symlink() || pending.is_symlink() {
        return Err("Setup preference storage is redirected".into());
    }
    fs::create_dir_all(root).map_err(|_| "Could not save setup choices")?;
    fs::write(
        &pending,
        serde_json::to_vec(options).map_err(|_| "Invalid setup choices")?,
    )
    .and_then(|_| fs::rename(pending, path))
    .map_err(|_| "Could not save setup choices".into())
}
pub fn recognition_hardware(root: &Path, hardware: &Hardware) -> Hardware {
    let mut selected = hardware.clone();
    if load(root).profile == Profile::Compact {
        selected.nvidia.clear();
    }
    selected
}
pub fn compact_speech(voice_root: &Path) -> bool {
    voice_root
        .parent()
        .is_some_and(|root| load(root).profile == Profile::Compact)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fresh_install_is_small_and_upgrade_keeps_previous_choices() {
        let root = std::env::temp_dir().join(format!("setup-options-{}", uuid::Uuid::new_v4()));
        let fresh = load(&root);
        assert_eq!(fresh.profile, Profile::Compact);
        assert!(fresh.recognition && !fresh.speech);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("voice-tools-approval.json"), "[]").unwrap();
        assert_eq!(load(&root).profile, Profile::Hardware);
        assert!(load(&root).speech);
        save(&root, &fresh).unwrap();
        assert_eq!(
            load(&root),
            fresh,
            "choices survive restarts and legacy markers"
        );
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn invalid_or_unknown_choices_are_rejected() {
        assert!(Options {
            profile: Profile::Compact,
            recognition: false,
            speech: false
        }
        .validate()
        .is_err());
        assert!(serde_json::from_str::<Options>(
            r#"{"profile":"fp16","recognition":true,"speech":false}"#
        )
        .is_err());
        let mut options = Options {
            profile: Profile::Compact,
            recognition: true,
            speech: false,
        };
        let before = options.title();
        options.speech = true;
        assert_ne!(
            before,
            options.title(),
            "download approval binds selected tools"
        );
        let before = options.title();
        options.profile = Profile::Hardware;
        assert_ne!(
            before,
            options.title(),
            "download approval binds profile too"
        );
        let compact =
            crate::download_setup::Plan::new("voice-tools", &before, true, String::new(), vec![])
                .unwrap();
        let hardware = crate::download_setup::Plan::new(
            "voice-tools",
            &options.title(),
            true,
            String::new(),
            vec![],
        )
        .unwrap();
        assert!(
            hardware.approve(&compact.id).is_err(),
            "changing the profile needs a fresh approval even with cached files"
        );
    }
    #[test]
    fn omitted_tools_are_not_missing_at_startup_or_after_a_retry() {
        let mut options = Options {
            profile: Profile::Compact,
            recognition: true,
            speech: false,
        };
        assert_eq!(options.readiness(true, false), (true, true));
        assert_eq!(options.readiness(false, true), (false, true));
        options.recognition = false;
        options.speech = true;
        assert_eq!(options.readiness(false, true), (true, true));
        assert_eq!(options.readiness(true, false), (true, false));
        options.recognition = true;
        assert_eq!(options.readiness(true, false), (true, false));
    }
}
