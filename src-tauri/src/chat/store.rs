//! 대화 저장: 앱 데이터 폴더의 `chat/bots.json`, `chat/rooms.json`, 방마다 `chat/<방>/messages.jsonl`.
//! 글은 한 줄씩 덧붙이고, 상태가 바뀐 글은 같은 번호로 다시 덧붙인다(읽을 때 마지막 줄이 이긴다).

use super::types::{Bot, Message, Room};
use crate::wf_store;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const BOTS: &str = "bots.json";
const ROOMS: &str = "rooms.json";
const MESSAGES: &str = "messages.jsonl";

pub struct ChatStore {
    dir: PathBuf,
}

/// 폴더 이름으로 쓰는 방 번호. 손으로 고친 파일이 데이터 폴더 밖을 가리키지 못하게 한다.
fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

impl ChatStore {
    pub fn new(data_dir: &Path) -> Self {
        ChatStore { dir: data_dir.join("chat") }
    }

    /// 폴더 없이 대화만 하는 봇이 머무는 빈 폴더.
    pub fn empty_folder(&self) -> Result<PathBuf, String> {
        self.make(&self.dir.join("no-folder"))
    }

    pub fn room_dir(&self, room: &str) -> Result<PathBuf, String> {
        if !safe_id(room) {
            return Err("대화방 번호가 잘못됐어요".into());
        }
        self.make(&self.dir.join(room))
    }

    fn make(&self, dir: &Path) -> Result<PathBuf, String> {
        std::fs::create_dir_all(dir).map_err(|_| "대화를 저장할 폴더를 만들지 못했어요".to_string())?;
        Ok(dir.to_path_buf())
    }

    pub fn bots(&self) -> Result<Vec<Bot>, String> {
        wf_store::load(&self.dir, BOTS)
    }

    pub fn save_bots(&self, bots: &[Bot]) -> Result<(), String> {
        wf_store::save(&self.dir, BOTS, bots)
    }

    pub fn rooms(&self) -> Result<Vec<Room>, String> {
        let mut rooms: Vec<Room> = wf_store::load(&self.dir, ROOMS)?;
        rooms.retain(|r| safe_id(&r.id));
        Ok(rooms)
    }

    pub fn save_rooms(&self, rooms: &[Room]) -> Result<(), String> {
        wf_store::save(&self.dir, ROOMS, rooms)
    }

    pub fn append(&self, room: &str, message: &Message) -> Result<(), String> {
        let fail = |_| "대화를 저장하지 못했어요".to_string();
        let path = self.room_dir(room)?.join(MESSAGES);
        let mut file = std::fs::OpenOptions::new().create(true).read(true).append(true).open(path).map_err(fail)?;
        let mut line = serde_json::to_string(message).map_err(|_| "대화를 저장하지 못했어요".to_string())?;
        line.push('\n');
        // 지난번에 쓰다 끊긴 줄이 있으면 새 줄까지 망가지지 않게 줄을 바꾼다.
        if file.metadata().map_err(fail)?.len() > 0 {
            let mut last = [0u8; 1];
            file.seek(SeekFrom::End(-1)).map_err(fail)?;
            file.read_exact(&mut last).map_err(fail)?;
            if last != *b"\n" {
                line.insert(0, '\n');
            }
        }
        file.write_all(line.as_bytes()).map_err(fail)
    }

    /// 번호 순서의 글 목록. 쓰다 끊긴 줄은 건너뛴다.
    pub fn messages(&self, room: &str) -> Result<Vec<Message>, String> {
        let bytes = match std::fs::read(self.room_dir(room)?.join(MESSAGES)) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err("대화를 읽지 못했어요".into()),
        };
        let mut all = std::collections::BTreeMap::new();
        for line in bytes.split(|b| *b == b'\n') {
            if let Ok(message) = serde_json::from_slice::<Message>(line) {
                all.insert(message.seq, message);
            }
        }
        Ok(all.into_values().collect())
    }

    pub fn remove_room(&self, room: &str) -> Result<(), String> {
        std::fs::remove_dir_all(self.room_dir(room)?).map_err(|_| "대화 파일을 지우지 못했어요".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::super::types::Kind;
    use super::*;

    fn text(seq: u64, text: &str) -> Message {
        Message { seq, ..Message::new(Kind::User, text) }
    }

    #[test]
    fn messages_survive_a_line_cut_off_mid_write() {
        let tmp = tempfile::tempdir().unwrap();
        let store = ChatStore::new(tmp.path());
        store.append("r1", &text(1, "첫 글")).unwrap();
        let path = tmp.path().join("chat").join("r1").join(MESSAGES);
        let mut file = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all("{\"seq\":2,\"at\":1,\"kind\":\"us".as_bytes()).unwrap();
        drop(file);
        store.append("r1", &text(3, "다음 글")).unwrap();
        let got: Vec<_> = store.messages("r1").unwrap().into_iter().map(|m| m.text).collect();
        assert_eq!(got, ["첫 글", "다음 글"]);
    }

    #[test]
    fn the_last_line_with_the_same_number_wins() {
        let tmp = tempfile::tempdir().unwrap();
        let store = ChatStore::new(tmp.path());
        let ask = Message { seq: 1, ..Message::new(Kind::Ask, "실행할까요?").waiting() };
        store.append("r1", &ask).unwrap();
        store.append("r1", &text(2, "그 뒤의 글")).unwrap();
        store.append("r1", &Message { state: "denied".into(), ..ask }).unwrap();
        let got = store.messages("r1").unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].state, "denied");
    }

    #[test]
    fn a_room_number_can_not_point_outside_the_data_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let store = ChatStore::new(tmp.path());
        for bad in ["..", "a/b", r"a\b", "", "C:", "R1"] {
            assert!(store.room_dir(bad).is_err(), "{bad}");
            assert!(store.remove_room(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_broken_file_is_reported_and_left_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let store = ChatStore::new(tmp.path());
        assert!(store.bots().unwrap().is_empty(), "없으면 빈 목록");
        std::fs::create_dir_all(tmp.path().join("chat")).unwrap();
        std::fs::write(tmp.path().join("chat").join(BOTS), "{깨짐").unwrap();
        assert!(store.bots().is_err());
    }
}
