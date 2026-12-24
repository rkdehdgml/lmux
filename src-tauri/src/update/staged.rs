//! 내려받아 둔 업데이트(데이터 폴더의 `update/`). 설치 파일과 배포 정보를 함께 두고 다음에 켤 때 쓴다.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use semver::Version;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Staged {
    pub version: Version,
    /// 배포 정보(`latest.json`) 그대로. 설치 직전에 서명을 다시 확인하는 데 쓴다.
    pub release: serde_json::Value,
    /// 설치를 한 번 시작했는지. 켜져 있는데 버전이 그대로면 설치가 되지 않은 것이다.
    pub tried: bool,
}

/// 앱을 켤 때 내려받아 둔 업데이트로 할 일.
#[derive(Debug, PartialEq)]
pub enum OnStart {
    Nothing,
    Install,
    /// 방금 이 버전으로 바뀌었다.
    Updated(Version),
    /// 설치를 시작했지만 버전이 그대로다. 켤 때마다 되풀이하지 않는다.
    Failed(Version),
    /// 이미 더 새 버전을 쓰고 있다.
    Outdated,
}

pub fn on_start(staged: Option<&Staged>, current: &Version) -> OnStart {
    let Some(staged) = staged else { return OnStart::Nothing };
    match (staged.version.cmp(current), staged.tried) {
        (Ordering::Greater, false) => OnStart::Install,
        (Ordering::Greater, true) => OnStart::Failed(staged.version.clone()),
        (Ordering::Equal, true) => OnStart::Updated(staged.version.clone()),
        _ => OnStart::Outdated,
    }
}

/// `update` 폴더. `release.json`이 있어야 내려받기가 끝난 것이다.
pub struct Shelf(PathBuf);

impl Shelf {
    pub fn new(data_dir: &Path) -> Self {
        Shelf(data_dir.join("update"))
    }

    fn release_file(&self) -> PathBuf {
        self.0.join("release.json")
    }

    fn setup_file(&self) -> PathBuf {
        self.0.join("setup.exe")
    }

    /// 정보 파일을 먼저 지우고 마지막에 쓴다. 중간에 끊기면 내려받지 않은 것으로 본다.
    pub fn save(&self, version: &Version, release: &serde_json::Value, installer: &[u8]) -> std::io::Result<()> {
        self.clear();
        std::fs::create_dir_all(&self.0)?;
        std::fs::write(self.setup_file(), installer)?;
        self.write(&Staged { version: version.clone(), release: release.clone(), tried: false })
    }

    pub fn load(&self) -> Option<Staged> {
        let text = std::fs::read(self.release_file()).ok()?;
        let staged = serde_json::from_slice(&text).ok()?;
        self.setup_file().is_file().then_some(staged)
    }

    pub fn installer(&self) -> std::io::Result<Vec<u8>> {
        std::fs::read(self.setup_file())
    }

    pub fn mark_tried(&self) -> std::io::Result<()> {
        let staged = self.load().ok_or(std::io::ErrorKind::NotFound)?;
        self.write(&Staged { tried: true, ..staged })
    }

    /// 지우지 못해도 다음에 다시 지운다(버전이 같거나 낮으면 설치하지 않는다).
    pub fn clear(&self) {
        let _ = std::fs::remove_file(self.release_file());
        let _ = std::fs::remove_dir_all(&self.0);
    }

    fn write(&self, staged: &Staged) -> std::io::Result<()> {
        let part = self.0.join("release.json.part");
        std::fs::write(&part, serde_json::to_vec(staged)?)?;
        std::fs::rename(part, self.release_file())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    fn staged(version: &str, tried: bool) -> Staged {
        Staged { version: v(version), release: json!({}), tried }
    }

    #[test]
    fn nothing_downloaded_means_nothing_to_do() {
        assert_eq!(on_start(None, &v("0.3.2")), OnStart::Nothing);
    }

    #[test]
    fn a_newer_download_is_installed_once() {
        assert_eq!(on_start(Some(&staged("0.3.3", false)), &v("0.3.2")), OnStart::Install);
        // 한 번 시작했는데 버전이 그대로면 켤 때마다 되풀이하지 않는다.
        assert_eq!(on_start(Some(&staged("0.3.3", true)), &v("0.3.2")), OnStart::Failed(v("0.3.3")));
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert_eq!(on_start(Some(&staged("0.10.0", false)), &v("0.9.9")), OnStart::Install);
    }

    #[test]
    fn the_installed_download_is_reported() {
        assert_eq!(on_start(Some(&staged("0.3.3", true)), &v("0.3.3")), OnStart::Updated(v("0.3.3")));
    }

    #[test]
    fn a_download_overtaken_by_a_manual_install_is_not_reported() {
        // 내려받아 두기만 했는데 사용자가 직접 같은 버전이나 더 새 버전을 설치했다.
        assert_eq!(on_start(Some(&staged("0.3.3", false)), &v("0.3.3")), OnStart::Outdated);
        assert_eq!(on_start(Some(&staged("0.3.3", true)), &v("0.4.0")), OnStart::Outdated);
    }

    #[test]
    fn a_saved_download_is_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = Shelf::new(dir.path());
        assert_eq!(shelf.load(), None);

        let release = json!({"version": "0.3.3", "platforms": {}});
        shelf.save(&v("0.3.3"), &release, b"setup").unwrap();

        let again = Shelf::new(dir.path());
        assert_eq!(again.load(), Some(Staged { version: v("0.3.3"), release, tried: false }));
        assert_eq!(again.installer().unwrap(), b"setup");
    }

    #[test]
    fn marking_a_try_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = Shelf::new(dir.path());
        shelf.save(&v("0.3.3"), &json!({}), b"setup").unwrap();
        shelf.mark_tried().unwrap();
        assert!(Shelf::new(dir.path()).load().unwrap().tried);
        assert_eq!(shelf.installer().unwrap(), b"setup");
    }

    #[test]
    fn marking_without_a_download_is_an_error() {
        // 표시를 남기지 못한 채 설치하면 실패했을 때 켤 때마다 되풀이한다.
        let dir = tempfile::tempdir().unwrap();
        assert!(Shelf::new(dir.path()).mark_tried().is_err());
    }

    #[test]
    fn a_newer_download_replaces_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = Shelf::new(dir.path());
        shelf.save(&v("0.3.3"), &json!({}), b"old").unwrap();
        shelf.mark_tried().unwrap();
        shelf.save(&v("0.3.4"), &json!({}), b"new").unwrap();
        assert_eq!(shelf.load(), Some(staged("0.3.4", false)));
        assert_eq!(shelf.installer().unwrap(), b"new");
    }

    #[test]
    fn a_broken_or_half_written_download_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = Shelf::new(dir.path());
        std::fs::create_dir_all(dir.path().join("update")).unwrap();
        std::fs::write(dir.path().join("update/release.json"), "{\"version\":").unwrap();
        assert_eq!(shelf.load(), None);

        shelf.save(&v("0.3.3"), &json!({}), b"setup").unwrap();
        std::fs::remove_file(dir.path().join("update/setup.exe")).unwrap();
        assert_eq!(shelf.load(), None);
    }

    #[test]
    fn clearing_removes_the_files_and_can_be_repeated() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = Shelf::new(dir.path());
        shelf.save(&v("0.3.3"), &json!({}), b"setup").unwrap();
        shelf.clear();
        shelf.clear();
        assert_eq!(shelf.load(), None);
        assert!(!dir.path().join("update").exists());
    }
}
