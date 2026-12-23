//! 세션이 쓸 Claude Code의 버전. 옛 버전이 모르는 훅을 넣으면 세션을 열 때마다 "Settings Warning"에서 멈추므로,
//! 훅 설정을 만들기 전에 본다. 알 수 없으면 옛 버전으로 여긴다(새 훅을 넣지 않는다).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};

pub type Version = (u32, u32, u32);

/// `Interrupt` 훅이 생긴 버전.
const INTERRUPT_SINCE: Version = (2, 1, 335);

/// 배포판마다 한 번만 알아본다(`wsl.exe`를 부르는 일이라 느리다).
static WSL: LazyLock<Mutex<HashMap<String, Option<Version>>>> = LazyLock::new(Default::default);

/// 설치 위치에서 버전을 읽는다. `claude --version`은 1초가 넘게 걸려 쓰지 않는다.
const WSL_SCRIPT: &str = r#"p=$(command -v claude || ls -d "$HOME/.local/bin/claude" "$HOME"/.nvm/versions/node/*/bin/claude 2>/dev/null | tail -n 1)
[ -n "$p" ] || exit 0
r=$(readlink -f "$p")
case "$r" in
  */claude/versions/*) echo "${r##*/claude/versions/}" ;;
  *) grep -m1 '"version"' "$(dirname "$r")/package.json" 2>/dev/null ;;
esac
exit 0"#;

/// 글에서 처음 나오는 `1.2.3`.
fn parse(text: &str) -> Option<Version> {
    text.split(|c: char| !c.is_ascii_digit() && c != '.').find_map(|word| {
        let mut parts = word.split('.').map(|n| n.parse().ok());
        Some((parts.next()??, parts.next()??, parts.next()??))
    })
}

/// 이 셸에서 도는 Claude가 `Interrupt` 훅을 아는지. WSL은 `wsl.exe`를 부르므로 작업 공간 잠금 밖에서 부른다.
pub fn knows_interrupt(shell: &str) -> bool {
    let version = match shell.strip_prefix("wsl:") {
        Some(distro) => in_wsl(distro),
        None => crate::chat::installed_claude().and_then(|exe| of_file(&exe)),
    };
    version.is_some_and(|v| v >= INTERRUPT_SINCE)
}

fn in_wsl(distro: &str) -> Option<Version> {
    if let Some(known) = WSL.lock().ok()?.get(distro) {
        return *known;
    }
    // 응답이 없었으면 적어 두지 않고 다음에 다시 본다.
    let out = crate::wsl_tmux::exec(distro, "bash", &["-lc".into(), WSL_SCRIPT.into()], None).ok()?;
    let version = parse(&out);
    WSL.lock().ok()?.insert(distro.into(), version);
    version
}

/// 실행 파일의 버전. npm으로 설치한 `claude.cmd`는 옆 패키지의 `package.json`에서 읽는다.
fn of_file(exe: &Path) -> Option<Version> {
    if exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return file_version(exe);
    }
    let package = exe.parent()?.join(r"node_modules\@anthropic-ai\claude-code\package.json");
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(package).ok()?).ok()?;
    parse(json["version"].as_str()?)
}

fn file_version(exe: &Path) -> Option<Version> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW};
    let path: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `path`는 0으로 끝나고 호출 동안 살아 있다. 두 번째 인수는 쓰이지 않아 null이어도 된다.
    let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut()) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    // SAFETY: `data`는 `size` 바이트이고 `path`는 위와 같다.
    if unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) } == 0 {
        return None;
    }
    let mut info: *mut core::ffi::c_void = std::ptr::null_mut();
    let mut len = 0u32;
    let root = [u16::from(b'\\'), 0];
    // SAFETY: `data`는 위에서 채운 버전 정보이고 `root`는 0으로 끝난다. 결과는 `data` 안을 가리킨다.
    let found = unsafe { VerQueryValueW(data.as_ptr().cast(), root.as_ptr(), &mut info, &mut len) };
    if found == 0 || info.is_null() || (len as usize) < size_of::<VS_FIXEDFILEINFO>() {
        return None;
    }
    // SAFETY: 길이를 확인했고 `data`가 아직 살아 있다. 정렬을 가정하지 않고 복사한다.
    let fixed = unsafe { info.cast::<VS_FIXEDFILEINFO>().read_unaligned() };
    Some((fixed.dwFileVersionMS >> 16, fixed.dwFileVersionMS & 0xffff, fixed.dwFileVersionLS >> 16))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_version_out_of_any_of_the_places_it_is_written() {
        assert_eq!(parse("2.1.335\n"), Some((2, 1, 335)));
        assert_eq!(parse("  \"version\": \"2.0.9\",\n"), Some((2, 0, 9)));
        assert_eq!(parse("2.1.178 (Claude Code)"), Some((2, 1, 178)));
        assert_eq!(parse(""), None);
        assert_eq!(parse("2.1"), None);
    }

    #[test]
    fn an_npm_install_is_read_from_its_package() {
        let tmp = tempfile::tempdir().unwrap();
        let package = tmp.path().join(r"node_modules\@anthropic-ai\claude-code");
        std::fs::create_dir_all(&package).unwrap();
        let exe = tmp.path().join("claude.cmd");
        assert_eq!(of_file(&exe), None, "읽지 못하면 모르는 버전이다");
        std::fs::write(package.join("package.json"), r#"{"version":"2.1.400"}"#).unwrap();
        assert_eq!(of_file(&exe), Some((2, 1, 400)));
    }

    #[test]
    fn a_windows_program_tells_its_own_version() {
        let (major, ..) = of_file(&crate::shell::system32("cmd.exe")).unwrap();
        assert!(major >= 6);
        assert_eq!(of_file(Path::new(r"C:\없는\claude.exe")), None);
    }
}
