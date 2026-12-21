//! 에이전트 제어: Claude가 다른 에이전트 세션을 찾아 지시하고 화면을 읽게 한다.
pub mod api;
pub mod app_api;
pub mod delegate;
pub mod discovery;
pub mod env;
pub mod host;
pub mod log;
pub mod patterns;
pub mod screen;
pub mod send;
pub mod server;
pub mod state;
mod wf_api;

use std::path::PathBuf;

/// 데이터 폴더. 접속 파일·기록 파일이 여기에 놓인다.
pub struct DataDir(pub PathBuf);

/// 제어 서버의 인증 토큰: 무작위 32바이트의 hex(64자).
pub fn new_token() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_64_hex_chars_and_differ() {
        let (a, b) = (new_token(), new_token());
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }
}
