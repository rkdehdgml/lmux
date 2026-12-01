//! 접속 파일 `control.json`: 앱이 켜져 있는 동안 CLI가 서버 주소와 토큰을 찾는 곳.
//! CLI가 `#[path]`로 이 파일을 직접 포함하므로 `std`·`serde_json`·`windows-sys`만 쓴다(`crate::` 금지).

// 앱은 쓰기·삭제만, CLI는 읽기만 쓴다. 한쪽에서 안 쓰는 함수는 경고하지 않는다.
#![allow(dead_code)]

use std::io;
use std::path::{Path, PathBuf};

pub const FILE: &str = "control.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

pub fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// 이 프로세스의 주소와 토큰을 기록한다.
pub fn write(dir: &Path, port: u16, token: &str) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let json = serde_json::json!({"port": port, "token": token, "pid": std::process::id()});
    // 쓰는 도중에 CLI가 읽어 반쯤 쓴 파일을 보지 않도록 임시 파일에 쓴 뒤 교체한다.
    let temp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&temp, json.to_string())?;
    std::fs::rename(&temp, path(dir))
}

/// 앱을 끌 때 지운다. 없어도 오류가 아니다.
pub fn remove(dir: &Path) {
    let _ = std::fs::remove_file(path(dir));
}

/// 파일이 있고, 형식이 맞고, 그 프로세스가 살아 있을 때만 돌려준다(낡은 파일은 무시).
pub fn read_live(dir: &Path) -> Option<Info> {
    let text = std::fs::read_to_string(path(dir)).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let port = u16::try_from(value.get("port")?.as_u64()?).ok()?;
    let token = value.get("token")?.as_str()?.to_string();
    let pid = u32::try_from(value.get("pid")?.as_u64()?).ok()?;
    pid_alive(pid).then_some(Info { port, token, pid })
}

pub fn pid_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    if pid == 0 {
        return false;
    }
    // SAFETY: 핸들은 이 함수 안에서만 쓰고 반드시 닫는다.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(handle, &mut code) != 0;
        CloseHandle(handle);
        ok && code == STILL_ACTIVE as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Temp {
            let dir = std::env::temp_dir().join(format!("lmux-discovery-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// 이미 끝난 프로세스의 번호.
    fn dead_pid() -> u32 {
        let mut child = std::process::Command::new("cmd").args(["/c", "exit"]).spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        pid
    }

    #[test]
    fn discovery_roundtrip() {
        let t = Temp::new("rt");
        write(&t.0, 4242, "tok-abc").unwrap();
        assert_eq!(
            read_live(&t.0),
            Some(Info { port: 4242, token: "tok-abc".into(), pid: std::process::id() })
        );
    }

    #[test]
    fn write_replaces_atomically_and_leaves_no_temp_file() {
        let t = Temp::new("atomic");
        write(&t.0, 1, "old").unwrap();
        write(&t.0, 2, "new").unwrap();
        assert_eq!(read_live(&t.0).unwrap().token, "new");
        let names: Vec<String> = std::fs::read_dir(&t.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec![FILE.to_string()], "임시 파일이 남으면 안 된다: {names:?}");
    }

    #[test]
    fn read_live_ignores_a_dead_pid() {
        let t = Temp::new("dead");
        let json = format!(r#"{{"port":1,"token":"t","pid":{}}}"#, dead_pid());
        std::fs::write(path(&t.0), json).unwrap();
        assert_eq!(read_live(&t.0), None);
    }

    #[test]
    fn read_live_ignores_missing_garbage_and_incomplete_files() {
        let t = Temp::new("bad");
        assert_eq!(read_live(&t.0), None, "파일 없음");
        for bad in ["", "not json", r#"{"port":1}"#, r#"{"port":99999999,"token":"t","pid":1}"#] {
            std::fs::write(path(&t.0), bad).unwrap();
            assert_eq!(read_live(&t.0), None, "{bad:?}");
        }
    }

    #[test]
    fn remove_deletes_the_file_and_is_idempotent() {
        let t = Temp::new("rm");
        write(&t.0, 1, "t").unwrap();
        remove(&t.0);
        assert!(!path(&t.0).exists());
        remove(&t.0);
    }

    #[test]
    fn pid_alive_knows_this_process_and_a_dead_one() {
        assert!(pid_alive(std::process::id()));
        assert!(!pid_alive(dead_pid()));
        assert!(!pid_alive(0));
    }
}
