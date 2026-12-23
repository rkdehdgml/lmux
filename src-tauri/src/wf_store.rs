//! 워크플로·Run 저장(`workflows.json`, `runs.json`). 앱 데이터 폴더에 원자적으로(tmp→rename) 쓴다.
//! 묶음 저장소(state.json)나 프로젝트 폴더에는 아무것도 쓰지 않는다.

use crate::workflow::{Run, Workflow, validate};
use std::path::Path;
use std::sync::Mutex;

const WORKFLOWS: &str = "workflows.json";
const RUNS: &str = "runs.json";

/// 읽기-고치기-쓰기를 한 번에 하나씩(화면 명령과 제어 서버 스레드가 함께 쓴다).
static LOCK: Mutex<()> = Mutex::new(());

pub(crate) fn lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// 같은 폴더의 임시 파일에 쓰고 이름을 바꿔 덮어쓴다(쓰다 끊겨도 옛 파일이 남는다).
pub fn atomic_write(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    // 동시에 쓰는 쪽끼리 임시 파일을 공유하지 않게 이름을 고유하게 한다.
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("json.{}.{n}.tmp", std::process::id()));
    let res = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    res.inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp); // 어느 단계에서 실패해도 임시 파일을 남기지 않는다
    })
}

/// 파일이 없을 때만 빈 목록(신규). 비었거나 읽지 못하거나 깨졌으면 오류(그 위에 덮어쓰지 않도록 호출자가 중단한다).
pub(crate) fn load<T: serde::de::DeserializeOwned>(dir: &Path, name: &str) -> Result<Vec<T>, String> {
    match std::fs::read_to_string(dir.join(name)) {
        Ok(text) if text.trim().is_empty() => Err(format!("{name}이 비어 있어요(손상으로 봤어요). 파일은 그대로 두었어요")),
        Ok(text) => serde_json::from_str(&text).map_err(|_| format!("{name}을 읽지 못했어요(형식이 깨졌어요). 파일은 그대로 두었어요")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(format!("{name}을 읽지 못했어요")),
    }
}

pub(crate) fn save<T: serde::Serialize>(dir: &Path, name: &str, items: &[T]) -> Result<(), String> {
    let text = serde_json::to_string_pretty(items).map_err(|_| "저장 형식을 만들지 못했어요".to_string())?;
    std::fs::create_dir_all(dir).map_err(|_| "데이터 폴더를 만들지 못했어요".to_string())?;
    atomic_write(&dir.join(name), &text).map_err(|_| format!("{name}을 저장하지 못했어요"))
}

pub fn workflow_list(dir: &Path) -> Result<Vec<Workflow>, String> {
    let _g = lock();
    load(dir, WORKFLOWS)
}

/// 검증 후 없으면 추가, 있으면 교체한다.
pub fn workflow_save(dir: &Path, wf: Workflow) -> Result<Vec<Workflow>, String> {
    validate(&wf)?;
    let _g = lock();
    let mut all: Vec<Workflow> = load(dir, WORKFLOWS)?;
    match all.iter_mut().find(|w| w.id == wf.id) {
        Some(slot) => *slot = wf,
        None => all.push(wf),
    }
    save(dir, WORKFLOWS, &all)?;
    Ok(all)
}

/// 진행 중인 Run은 스냅샷이라 영향이 없다.
pub fn workflow_delete(dir: &Path, id: &str) -> Result<Vec<Workflow>, String> {
    let _g = lock();
    let mut all: Vec<Workflow> = load(dir, WORKFLOWS)?;
    all.retain(|w| w.id != id);
    save(dir, WORKFLOWS, &all)?;
    Ok(all)
}

/// Run 목록을 읽어 `f`로 고치고, `f`가 성공하면 저장한다.
pub fn with_runs<T>(dir: &Path, f: impl FnOnce(&mut Vec<Run>) -> Result<T, String>) -> Result<T, String> {
    let _g = lock();
    let mut runs: Vec<Run> = load(dir, RUNS)?;
    let before = runs.clone();
    let out = f(&mut runs)?;
    if runs != before {
        save(dir, RUNS, &runs)?;
    }
    Ok(out)
}

/// 살아 있는 키의 Run만 돌려준다. `prune`이고 생존 키가 하나라도 있을 때만 죽은 Run을 디스크에서 지운다
/// (손상 복구로 생존 키가 빈 경우 등 판단이 의심스러우면 지우지 않고 목록에서만 뺀다).
pub fn run_list(dir: &Path, exists: impl Fn(&str) -> bool, prune: bool) -> Result<Vec<Run>, String> {
    if !prune {
        let _g = lock();
        let mut runs: Vec<Run> = load(dir, RUNS)?;
        runs.retain(|r| exists(&r.key));
        return Ok(runs);
    }
    with_runs(dir, |runs| {
        runs.retain(|r| exists(&r.key));
        Ok(runs.clone())
    })
}

/// runs.json의 Run 키(`s:s2`·`g:g9`)·세션 id·projectId(`p3`)에 쓰인 순차 id의 최대 숫자. 읽지 못하면 0.
/// 이보다 큰 숫자는 손상·악의 값으로 보고 무시한다(id 카운터 오버플로 방지).
const MAX_SANE_ID: u64 = 1_000_000_000;

pub fn max_run_id(dir: &Path) -> u64 {
    let Ok(runs) = run_list(dir, |_| true, false) else { return 0 };
    let num = |t: &str| {
        let t = t.rsplit(':').next().unwrap_or("");
        t.trim_start_matches(|c: char| c.is_ascii_alphabetic()).parse::<u64>().ok().filter(|n| *n <= MAX_SANE_ID).unwrap_or(0)
    };
    runs.iter()
        .flat_map(|r| [r.key.as_str(), r.project_id.as_str()].into_iter().chain(r.sessions.iter().map(String::as_str)))
        .map(num)
        .max()
        .unwrap_or(0)
}

/// 검증을 마친 진행을 저장한다. 같은 키의 진행이 있으면 거절한다.
pub fn run_add(dir: &Path, run: Run) -> Result<Run, String> {
    with_runs(dir, |runs| {
        if runs.iter().any(|r| r.key == run.key) {
            return Err("이미 워크플로가 진행 중이에요".into());
        }
        runs.push(run.clone());
        Ok(run)
    })
}

/// 진행을 만들어 바로 저장한다(시험용).
#[cfg(test)]
pub fn run_start(dir: &Path, key: &str, wf: &Workflow, project_id: &str, sessions: Vec<String>, lessons_on: bool) -> Result<Run, String> {
    run_add(dir, crate::workflow::new_run(key, wf, project_id, sessions, lessons_on, now_ms())?)
}

pub fn run_remove(dir: &Path, key: &str) -> Result<(), String> {
    with_runs(dir, |runs| {
        runs.retain(|r| r.key != key);
        Ok(())
    })
}

pub fn find_run(dir: &Path, key: &str) -> Result<Option<Run>, String> {
    let _g = lock();
    Ok(load::<Run>(dir, RUNS)?.into_iter().find(|r| r.key == key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::{Edge, Node, apply_step};

    fn wf(id: &str) -> Workflow {
        let n = |id: &str, a: &str| Node {
            id: id.into(),
            title: id.into(),
            agent: a.into(),
            model: String::new(),
            account: String::new(),
            skills: vec![],
            readonly: false,
            guide: String::new(),
            prompt: String::new(),
            x: 0.0,
            y: 0.0,
        };
        Workflow {
            id: id.into(),
            name: "w".into(),
            env: "WSL".into(),
            max_rounds: 3,
            nodes: vec![n("a", "claude"), n("b", "user")],
            edges: vec![Edge { from: "a".into(), to: "b".into(), is_loop: false }],
            imported: false,
        }
    }

    #[test]
    fn save_adds_replaces_deletes_and_validates() {
        let d = tempfile::tempdir().unwrap();
        assert!(workflow_list(d.path()).unwrap().is_empty());
        assert_eq!(workflow_save(d.path(), wf("w1")).unwrap().len(), 1);
        let mut w = wf("w1");
        w.name = "바뀜".into();
        let all = workflow_save(d.path(), w).unwrap();
        assert_eq!((all.len(), all[0].name.as_str()), (1, "바뀜"));
        workflow_save(d.path(), wf("w2")).unwrap();
        let mut bad = wf("w3");
        bad.name = String::new();
        assert!(workflow_save(d.path(), bad).is_err());
        assert_eq!(workflow_list(d.path()).unwrap().len(), 2);
        assert_eq!(workflow_delete(d.path(), "w1").unwrap().len(), 1);
        assert!(!d.path().join("workflows.json.tmp").exists(), "임시 파일이 남지 않는다");
    }

    #[test]
    fn an_empty_file_is_corrupt_only_a_missing_file_is_new() {
        let d = tempfile::tempdir().unwrap();
        for body in ["", "  \n"] {
            std::fs::write(d.path().join("workflows.json"), body).unwrap();
            assert!(workflow_list(d.path()).is_err(), "{body:?}");
            assert!(workflow_save(d.path(), wf("w1")).is_err());
            assert_eq!(std::fs::read_to_string(d.path().join("workflows.json")).unwrap(), body);
        }
        assert!(run_list(d.path(), |_| true, false).unwrap().is_empty(), "runs.json 없음은 신규");
    }

    #[test]
    fn atomic_write_uses_unique_temp_names_and_leaves_none_behind() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.json");
        std::thread::scope(|s| {
            for i in 0..8 {
                let p = p.clone();
                s.spawn(move || {
                    let _ = atomic_write(&p, &format!("{i}")); // Windows는 겹친 이름 바꾸기가 실패할 수 있다(임시 파일이 남지 않는지만 본다)
                });
            }
        });
        atomic_write(&p, "9").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "9");
        let left: Vec<_> = std::fs::read_dir(d.path()).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 1, "{left:?}");
    }

    #[test]
    fn a_corrupt_file_is_not_overwritten() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("workflows.json"), "{깨짐").unwrap();
        assert!(workflow_list(d.path()).is_err());
        assert!(workflow_save(d.path(), wf("w1")).is_err());
        assert_eq!(std::fs::read_to_string(d.path().join("workflows.json")).unwrap(), "{깨짐");
    }

    #[test]
    fn run_start_copies_the_workflow_and_is_unaffected_by_later_edits() {
        let d = tempfile::tempdir().unwrap();
        workflow_save(d.path(), wf("w1")).unwrap();
        let run = run_start(d.path(), "g:g1", &wf("w1"), "p1", vec!["s1".into()], true).unwrap();
        assert_eq!(run.node_state["a"], "run");
        assert!(run_start(d.path(), "g:g1", &wf("w1"), "p1", vec!["s1".into()], true).unwrap_err().contains("이미"));
        // 저장된 것과 다른 스냅샷이 넘어오면 그 스냅샷으로 Run을 만든다(저장 시 재조회하지 않는다).
        let mut snap = wf("w1");
        snap.name = "스냅샷".into();
        let r2 = run_start(d.path(), "g:g2", &snap, "p1", vec!["s1".into()], true).unwrap();
        assert_eq!(r2.workflow.name, "스냅샷");
        run_remove(d.path(), "g:g2").unwrap();
        let mut edited = wf("w1");
        edited.name = "새 이름".into();
        workflow_save(d.path(), edited).unwrap();
        workflow_delete(d.path(), "w1").unwrap();
        let got = find_run(d.path(), "g:g1").unwrap().unwrap();
        assert_eq!(got.workflow.name, "w");
    }

    #[test]
    fn with_runs_persists_step_changes_and_run_list_prunes_dead_keys() {
        let d = tempfile::tempdir().unwrap();
        workflow_save(d.path(), wf("w1")).unwrap();
        run_start(d.path(), "g:g1", &wf("w1"), "p", vec!["s1".into()], false).unwrap();
        run_start(d.path(), "s:s9", &wf("w1"), "p", vec!["s9".into()], false).unwrap();
        with_runs(d.path(), |runs| {
            apply_step(&mut runs[0], 1, true, 5).map(|_| ())
        })
        .unwrap();
        assert_eq!(find_run(d.path(), "g:g1").unwrap().unwrap().node_state["a"], "done");
        let alive = run_list(d.path(), |k| k == "g:g1", false).unwrap();
        assert_eq!(alive.len(), 1);
        assert!(find_run(d.path(), "s:s9").unwrap().is_some(), "prune 안 하면 디스크에는 남는다");
        run_list(d.path(), |k| k == "g:g1", true).unwrap();
        assert_eq!(find_run(d.path(), "s:s9").unwrap(), None, "없어진 세션의 Run은 지워진다");
        run_remove(d.path(), "g:g1").unwrap();
        assert!(run_list(d.path(), |_| true, true).unwrap().is_empty());
    }

    #[test]
    fn runs_survive_repeated_listing_when_nothing_is_alive_and_pruning_is_off() {
        let d = tempfile::tempdir().unwrap();
        run_start(d.path(), "g:g1", &wf("w1"), "p", vec!["s1".into()], false).unwrap();
        for _ in 0..2 {
            assert!(run_list(d.path(), |_| false, false).unwrap().is_empty(), "죽은 키는 목록에서 빠진다");
            assert!(find_run(d.path(), "g:g1").unwrap().is_some(), "디스크에는 남는다");
        }
    }

    #[test]
    fn a_failing_closure_saves_nothing() {
        let d = tempfile::tempdir().unwrap();
        workflow_save(d.path(), wf("w1")).unwrap();
        run_start(d.path(), "g:g1", &wf("w1"), "p", vec!["s1".into()], false).unwrap();
        let r: Result<(), String> = with_runs(d.path(), |runs| {
            runs.clear();
            Err("실패".into())
        });
        assert!(r.is_err());
        assert!(find_run(d.path(), "g:g1").unwrap().is_some());
    }

    #[test]
    fn atomic_write_failure_leaves_no_temp_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("dir.json");
        std::fs::create_dir(&p).unwrap(); // 폴더 위로는 이름을 바꿀 수 없다
        assert!(atomic_write(&p, "x").is_err());
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
    }
}
