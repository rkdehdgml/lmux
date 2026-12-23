//! 봇의 에이전트 프로세스. 작업 개체(Job)에 넣어, 멈추거나 앱이 꺼지면 자손까지 함께 끝난다.

use std::ffi::c_void;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// 멈춘 채로 만든다. 작업 개체에 넣기 전에 자손을 띄우지 못하게 한다.
const CREATE_SUSPENDED: u32 = 0x0000_0004;
/// 답을 마친 뒤 스스로 끝나기를 기다리는 시간.
const EXIT_WAIT: Duration = Duration::from_secs(5);
const MAX_STDERR: usize = 4000;
/// 에이전트가 한 줄로 낼 수 있는 가장 긴 출력. 큰 파일을 읽은 결과도 한 줄에 담겨 온다.
const MAX_LINE: u64 = 64 * 1024 * 1024;

pub struct Launch {
    pub exe: PathBuf,
    pub args: Vec<String>,
    pub folder: PathBuf,
    /// 처음 보낼 글
    pub first: String,
    /// 글을 보낸 뒤에도 입력을 열어 둘지(Claude는 허락 여부를 입력으로 받는다)
    pub keep_input: bool,
}

struct Job(HANDLE);
// SAFETY: 작업 개체 핸들은 어느 스레드에서 써도 되고, 닫기는 Drop에서 한 번만 한다.
unsafe impl Send for Job {}
// SAFETY: 위와 같다. 여러 스레드가 동시에 끝내기를 불러도 운영체제가 안전하게 처리한다.
unsafe impl Sync for Job {}

impl Job {
    fn new() -> Result<Job, String> {
        // SAFETY: 이름과 보안 설정 없이 새 개체를 만든다. 실패하면 null을 돌려준다.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err("에이전트를 관리할 준비를 하지 못했어요".into());
        }
        let job = Job(handle);
        // SAFETY: 모든 필드가 정수·포인터라 0으로 채운 값이 올바르다.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: 구조체의 주소와 크기가 종류(ExtendedLimitInformation)와 맞고, 호출이 끝날 때까지 살아 있다.
        let ok = unsafe { SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, (&raw const info).cast::<c_void>(), size_of_val(&info) as u32) };
        if ok == 0 { Err("에이전트를 관리할 준비를 하지 못했어요".into()) } else { Ok(job) }
    }

    fn end(&self) {
        // SAFETY: 핸들은 이 개체가 살아 있는 동안 유효하다.
        unsafe { TerminateJobObject(self.0, 1) };
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: 만든 핸들을 한 번만 닫는다.
        unsafe { CloseHandle(self.0) };
    }
}

fn guard<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 실행 중인 에이전트. 다른 스레드가 멈추거나 허락 여부를 보낼 수 있다.
pub struct Proc {
    job: Job,
    input: Mutex<Option<ChildStdin>>,
}

impl Proc {
    pub fn kill(&self) {
        self.job.end();
    }

    pub fn send(&self, line: &str) -> Result<(), String> {
        let gone = || "에이전트가 이미 끝났어요".to_string();
        let mut input = guard(&self.input);
        let pipe = input.as_mut().ok_or_else(gone)?;
        pipe.write_all(line.as_bytes()).and_then(|()| pipe.flush()).map_err(|_| gone())
    }

    fn close_input(&self) {
        guard(&self.input).take();
    }
}

/// 멈춘 채로 만든 프로세스의 스레드를 움직이게 한다.
fn resume(pid: u32) -> bool {
    // SAFETY: 받은 핸들은 확인한 뒤 쓰고 한 번만 닫는다. 구조체는 정수뿐이라 0으로 채워도 되고 크기를 적어 넘긴다.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut woke = false;
        let mut more = Thread32First(snap, &mut entry) != 0;
        while more {
            if entry.th32OwnerProcessID == pid {
                let thread = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                if !thread.is_null() {
                    woke |= ResumeThread(thread) != u32::MAX;
                    CloseHandle(thread);
                }
            }
            more = Thread32Next(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
        woke
    }
}

/// 실행하고 출력 한 줄마다 `on_line`을 부른다. `on_line`이 참을 돌려주면 답이 끝난 것이다.
/// `ready`는 멈출 수 있게 프로세스를 넘긴다. 돌려주는 값은 오류 출력의 끝부분.
pub fn run(launch: Launch, ready: impl FnOnce(&Arc<Proc>), mut on_line: impl FnMut(&Proc, &str) -> bool) -> Result<String, String> {
    let job = Job::new()?;
    let mut command = Command::new(&launch.exe);
    command.args(&launch.args).current_dir(&launch.folder).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
    crate::shell::prepare_bot_env(&mut command);
    let mut child = command.spawn().map_err(|e| format!("에이전트를 실행하지 못했어요: {e}"))?;
    // SAFETY: 두 핸들 모두 살아 있다. 멈춘 채로 만들어 아직 아무 일도 하지 않았다.
    let held = unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle().cast()) } != 0;
    if !held || !resume(child.id()) {
        let _ = child.kill();
        let _ = child.wait();
        return Err("에이전트를 멈출 수 있게 준비하지 못해 시작하지 않았어요".into());
    }
    let (Some(stdin), Some(stdout), Some(mut stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
        job.end();
        return Err("에이전트와 연결하지 못했어요".into());
    };
    let proc = Arc::new(Proc { job, input: Mutex::new(Some(stdin)) });
    ready(&proc);

    let errors = std::thread::spawn(move || {
        let mut tail: Vec<u8> = Vec::new();
        let mut buf = [0u8; 4096];
        while let Ok(n) = stderr.read(&mut buf) {
            if n == 0 {
                break;
            }
            tail.extend_from_slice(&buf[..n]);
            let extra = tail.len().saturating_sub(MAX_STDERR);
            tail.drain(..extra);
        }
        String::from_utf8_lossy(&tail).trim().to_string()
    });
    // 긴 글은 상대가 읽는 동안 막힐 수 있어 출력 읽기와 따로 보낸다.
    let writer = Arc::clone(&proc);
    let (first, keep) = (launch.first, launch.keep_input);
    std::thread::spawn(move || {
        let _ = writer.send(&first);
        if !keep {
            writer.close_input();
        }
    });
    // 본체가 끝났는데 자손이 출력을 붙잡고 있으면 영영 기다리게 되므로 잠시 뒤 함께 끝낸다.
    let watcher = Arc::clone(&proc);
    let waiting = std::thread::spawn(move || {
        let _ = child.wait();
        std::thread::sleep(Duration::from_millis(500));
        watcher.kill();
    });

    let mut out = BufReader::new(stdout);
    let mut line = Vec::new();
    loop {
        line.clear();
        match (&mut out).take(MAX_LINE).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            // 끝나지 않는 한 줄이 메모리를 채우지 않게 한다.
            Ok(n) if n as u64 == MAX_LINE => {
                proc.kill();
                break;
            }
            Ok(_) => {
                if on_line(&proc, String::from_utf8_lossy(&line).trim()) {
                    break;
                }
            }
        }
    }
    proc.close_input();
    // 대화 기록을 마저 저장하도록 잠시 기다린다. 출력은 계속 비워 막히지 않게 한다.
    let drain = std::thread::spawn(move || {
        let _ = std::io::copy(&mut out, &mut std::io::sink());
    });
    let until = std::time::Instant::now() + EXIT_WAIT;
    while !waiting.is_finished() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(30));
    }
    proc.kill();
    let _ = waiting.join();
    let _ = drain.join();
    Ok(errors.join().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(script: &str, first: &str) -> Launch {
        Launch { exe: PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\cmd.exe"), args: vec!["/d".into(), "/c".into(), script.into()], folder: std::env::temp_dir(), first: first.into(), keep_input: false }
    }

    #[test]
    fn passes_the_text_in_and_the_lines_out() {
        let mut got = Vec::new();
        run(cmd("findstr x", "ax\nbx\n"), |_| {}, |_, l| {
            got.push(l.to_string());
            false
        })
        .unwrap();
        assert_eq!(got, ["ax", "bx"]);
    }

    #[test]
    fn stopping_ends_the_whole_family_at_once() {
        let start = std::time::Instant::now();
        let mut lines = 0;
        run(cmd("ping -n 60 127.0.0.1", ""), |p| {
            let p = Arc::clone(p);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(700));
                p.kill();
            });
        }, |_, _| {
            lines += 1;
            false
        })
        .unwrap();
        assert!(start.elapsed() < Duration::from_secs(10), "{:?}", start.elapsed());
        assert!(lines > 0);
    }

    #[test]
    fn a_missing_agent_is_an_error_not_a_crash() {
        let l = Launch { exe: PathBuf::from(r"C:\없는 폴더\claude.exe"), ..cmd("", "") };
        assert!(run(l, |_| {}, |_, _| false).is_err());
    }
}
