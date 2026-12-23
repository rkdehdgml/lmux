//! `lmux-cli` 스킬 설치. Claude가 Lmux 안의 다른 에이전트 세션을 다룰 수 있게 해 주는 스킬 파일 하나
//! (`<설정 폴더>/skills/lmux-cli/SKILL.md`)만 Windows·WSL 설정 폴더에 각각 넣고 뺀다.
//! 같은 이름의 다른 내용이 있으면 사용자가 확인하기 전에는 덮어쓰지 않는다.

use crate::account::ClaudeDirs;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, State};

/// 앱에 포함된 배포용 스킬 원본.
const SKILL: &str = include_str!("../skill/lmux-cli/SKILL.md");

/// 첫 실행 안내를 이미 했는지 기억하는 표시 파일.
pub struct PromptMarker(pub PathBuf);

#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum SkillState {
    /// 없다.
    Missing,
    /// Lmux가 넣는 내용과 같다(= 설치됨).
    Same,
    /// 같은 이름의 파일이 있는데 내용이 다르다.
    Different,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInfo {
    scope: String,
    state: Option<SkillState>,
    /// 스킬 파일 위치(안내용).
    path: String,
    /// 상태를 읽지 못했을 때의 이유.
    error: Option<String>,
}

fn norm(s: &str) -> String {
    s.replace("\r\n", "\n")
}

fn skill_file(config_dir: &Path) -> PathBuf {
    config_dir.join("skills").join("lmux-cli").join("SKILL.md")
}

fn state_of(config_dir: &Path) -> Result<SkillState, String> {
    let file = skill_file(config_dir);
    match std::fs::read_to_string(&file) {
        Ok(text) => Ok(if norm(&text) == norm(SKILL) { SkillState::Same } else { SkillState::Different }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(SkillState::Missing),
        // 글자로 읽을 수 없는 파일도 우리 것이 아니니 다른 내용으로 본다.
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => Ok(SkillState::Different),
        Err(e) => Err(format!("스킬 파일을 읽지 못했어요: {e}")),
    }
}

fn install_into(config_dir: &Path, overwrite: bool) -> Result<(), String> {
    let state = state_of(config_dir)?;
    match state {
        SkillState::Same => return Ok(()),
        SkillState::Different if !overwrite => {
            return Err("같은 이름의 다른 스킬이 이미 있어요. 덮어쓸지 확인해 주세요".into());
        }
        _ => {}
    }
    let file = skill_file(config_dir);
    let dir = file.parent().ok_or("스킬 폴더를 정하지 못했어요")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("스킬 폴더를 만들지 못했어요: {e}"))?;
    if state == SkillState::Different {
        // 덮어쓰기 전의 파일은 되돌릴 수 있게 남긴다.
        std::fs::copy(&file, dir.join("SKILL.md.bak")).map_err(|e| format!("기존 스킬을 백업하지 못했어요: {e}"))?;
    }
    let tmp = dir.join("SKILL.md.tmp");
    std::fs::write(&tmp, SKILL).map_err(|e| format!("스킬을 쓰지 못했어요: {e}"))?;
    std::fs::rename(&tmp, &file).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("스킬을 설치하지 못했어요: {e}")
    })
}

/// Lmux가 넣은 것(내용이 같은 것)만 지운다.
fn uninstall_from(config_dir: &Path) -> Result<(), String> {
    match state_of(config_dir)? {
        SkillState::Missing => Ok(()),
        SkillState::Different => Err("Lmux가 설치한 것이 아니라 지우지 않았어요".into()),
        SkillState::Same => {
            let file = skill_file(config_dir);
            std::fs::remove_file(&file).map_err(|e| format!("스킬을 지우지 못했어요: {e}"))?;
            // 비어 있을 때만 폴더도 지운다(백업 등 다른 파일이 있으면 남는다).
            if let Some(dir) = file.parent() {
                let _ = std::fs::remove_dir(dir);
            }
            Ok(())
        }
    }
}

#[tauri::command(async)]
pub fn skill_status(dirs: State<'_, ClaudeDirs>) -> Vec<SkillInfo> {
    dirs.wait_scan();
    dirs.keys()
        .into_iter()
        .filter_map(|scope| {
            let dir = dirs.dir(&scope)?;
            let (state, error) = match state_of(&dir) {
                Ok(s) => (Some(s), None),
                Err(e) => (None, Some(e)),
            };
            Some(SkillInfo { path: skill_file(&dir).display().to_string(), scope, state, error })
        })
        .collect()
}

fn dir_of(dirs: &ClaudeDirs, scope: &str) -> Result<PathBuf, String> {
    dirs.dir(scope).ok_or_else(|| "그 위치의 Claude 설정 폴더를 찾지 못했어요".to_string())
}

#[tauri::command(async)]
pub fn skill_install(scope: String, overwrite: Option<bool>, dirs: State<'_, ClaudeDirs>) -> Result<(), String> {
    install_into(&dir_of(&dirs, &scope)?, overwrite == Some(true))
}

#[tauri::command(async)]
pub fn skill_uninstall(scope: String, dirs: State<'_, ClaudeDirs>) -> Result<(), String> {
    uninstall_from(&dir_of(&dirs, &scope)?)
}

/// 설치 뒤 첫 실행 안내를 보일지: 아직 안 했고, 설치되지 않은 위치가 있을 때만.
#[tauri::command(async)]
pub async fn skill_prompt_pending(app: AppHandle, dirs: State<'_, ClaudeDirs>, marker: State<'_, PromptMarker>) -> Result<bool, String> {
    if marker.0.exists() {
        return Ok(false);
    }
    crate::account::scanned(&app).await;
    Ok(dirs.keys().into_iter().filter_map(|s| dirs.dir(&s)).any(|d| state_of(&d) == Ok(SkillState::Missing)))
}

#[tauri::command(async)]
pub fn skill_prompt_done(marker: State<'_, PromptMarker>) {
    let _ = std::fs::write(&marker.0, "done");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let c = t.path().join(".claude");
        std::fs::create_dir_all(&c).unwrap();
        (t, c)
    }

    #[test]
    fn a_missing_skill_is_installed_and_then_reported_as_same() {
        let (_t, c) = cfg();
        assert_eq!(state_of(&c), Ok(SkillState::Missing));
        install_into(&c, false).unwrap();
        assert_eq!(state_of(&c), Ok(SkillState::Same));
        install_into(&c, false).unwrap(); // 이미 같으면 아무 일도 없다
    }

    #[test]
    fn crlf_line_endings_still_count_as_the_same_skill() {
        let (_t, c) = cfg();
        install_into(&c, false).unwrap();
        std::fs::write(skill_file(&c), SKILL.replace('\n', "\r\n")).unwrap();
        assert_eq!(state_of(&c), Ok(SkillState::Same));
    }

    #[test]
    fn a_different_skill_is_not_overwritten_without_confirmation_and_is_backed_up_when_confirmed() {
        let (_t, c) = cfg();
        let file = skill_file(&c);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "내가 고친 스킬").unwrap();
        assert_eq!(state_of(&c), Ok(SkillState::Different));
        assert!(install_into(&c, false).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "내가 고친 스킬");
        install_into(&c, true).unwrap();
        assert_eq!(state_of(&c), Ok(SkillState::Same));
        assert_eq!(std::fs::read_to_string(file.parent().unwrap().join("SKILL.md.bak")).unwrap(), "내가 고친 스킬");
    }

    #[test]
    fn only_what_lmux_installed_is_removed() {
        let (_t, c) = cfg();
        install_into(&c, false).unwrap();
        uninstall_from(&c).unwrap();
        assert_eq!(state_of(&c), Ok(SkillState::Missing));
        let file = skill_file(&c);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "남의 스킬").unwrap();
        assert!(uninstall_from(&c).is_err());
        assert!(file.exists());
    }

    #[test]
    fn the_bundled_skill_has_no_personal_or_machine_specific_details() {
        // 특정 이름 대신 일반 패턴으로 확인한다(이 시험 자체에 개인 식별 정보를 남기지 않는다).
        for word in ["orca", "c:\\users", "/home/", "@"] {
            assert!(!SKILL.to_lowercase().contains(&word.to_lowercase()), "{word}");
        }
        assert!(SKILL.starts_with("---\nname: lmux-cli\n"));
    }
}
