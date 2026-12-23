//! 워크플로 제어: `lmuxctl step`·`guide`·`lessons`의 서버 쪽 규칙.
//! 대상은 호출 세션(`X-Lmux-Session`)이 구성원(`sessions`)인 Run 중 가장 최근에 시작한 것이고, 없을 때만 묶음·단독 키로 찾는다(`workflow::run_index`). 다른 묶음·프로젝트를 고르는 인자는 없다.
//! 노트 원문·지시문 본문은 응답 문구와 로그에 쓰지 않는다(`log_send` 경로를 거치지 않는다).

use super::api::ApiError;
use super::app_api::{Control, Host, SessionRow};
use crate::workflow::{Run, apply_step, context_text, guide_text, run_index};
use crate::{vault, wf_store};
use std::path::PathBuf;

const NOT_MEMBER: &str = "이 세션은 이 워크플로를 시작할 때의 구성원이 아니에요";

/// 같은 Run인지 구별하는 값(같은 키로 다시 시작하면 시작 시각이 다르다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RunIdentity {
    key: String,
    started_at: u64,
    workflow_id: String,
}

/// 호출 세션이 속한 Run. `None`이면 워크플로 제한이 없다.
pub(super) type HandoffScope = Option<RunIdentity>;

struct HandoffView {
    scope: HandoffScope,
    allowed: bool,
    target_present: bool,
    /// 본문 앞에 붙일 인계 표시(같은 Run 구성원끼리일 때만).
    mark: Option<String>,
}

fn outside_run() -> ApiError {
    ApiError::new(403, "이 워크플로의 구성원이 아닌 세션에는 handoff할 수 없어요. `context`가 알려 준 세션 id로 넘기세요")
}

impl<H: Host> Control<H> {
    fn wf_dir(&self) -> Result<PathBuf, ApiError> {
        self.host.data_dir().ok_or_else(|| ApiError::new(503, "워크플로 저장소를 쓸 수 없어요"))
    }

    fn wf_caller(&self, caller: Option<&str>) -> Result<SessionRow, ApiError> {
        let id = caller.ok_or_else(|| ApiError::new(400, "이 명령은 Lmux 세션 안에서만 쓸 수 있어요"))?;
        self.host
            .rows()
            .into_iter()
            .find(|r| r.id == id)
            .ok_or_else(|| ApiError::new(404, "호출한 세션을 찾을 수 없어요"))
    }

    /// 호출 세션의 Run: 시작 구성원인 Run을 먼저(묶음 밖 5~8번째 세션 포함), 없으면 묶음·단독 키(`workflow::run_index`).
    fn wf_find(&self, dir: &std::path::Path, row: &SessionRow) -> Result<Option<Run>, ApiError> {
        let runs = wf_store::run_list(dir, |_| true, false).map_err(|m| ApiError::new(500, m))?;
        Ok(run_index(&runs, row.group.as_deref(), &row.id).map(|i| runs[i].clone()))
    }

    /// 호출 세션의 범위와 대상 상태. 세션 목록과 Run 목록을 한 번씩만 읽어 같은 모습에서 본다.
    fn wf_handoff_view(&self, caller: Option<&str>, target_id: &str) -> Result<HandoffView, ApiError> {
        let rows = self.host.rows();
        let target = rows.iter().find(|r| r.id == target_id);
        let free = HandoffView { scope: None, allowed: true, target_present: target.is_some(), mark: None };
        let (Some(c), Some(dir)) = (caller, self.host.data_dir()) else { return Ok(free) };
        let Some(row) = rows.iter().find(|r| r.id == c) else { return Ok(free) };
        let runs = wf_store::run_list(&dir, |_| true, false).map_err(|m| ApiError::new(500, m))?;
        let Some(i) = run_index(&runs, row.group.as_deref(), &row.id) else { return Ok(free) };
        let run = &runs[i];
        if !run.sessions.contains(&row.id) {
            return Ok(free);
        }
        // 대상도 같은 Run 구성원이어야 하고, 대상의 `context`가 해석하는 Run(여러 Run에 겹치면 최신)도 이 Run이어야 한다.
        let target_group = target.and_then(|r| r.group.as_deref());
        let allowed = run.sessions.iter().any(|s| s == target_id) && run_index(&runs, target_group, target_id) == Some(i);
        let scope = Some(RunIdentity { key: run.key.clone(), started_at: run.started_at, workflow_id: run.workflow.id.clone() });
        let mark = allowed.then(|| crate::workflow::handoff_mark(run, &row.id, target_id)).flatten();
        Ok(HandoffView { scope, allowed, mark, ..free })
    }

    /// handoff 검사: 호출 세션이 어떤 Run의 구성원이면 대상은 같은 Run 구성원이어야 한다(다른 Run의 같은 번호 세션으로 오발송 방지).
    /// 호출 세션이 워크플로 구성원이 아니면 제한하지 않는다. 통과하면 호출 세션의 지금 범위와 본문 앞에 붙일 인계 표시를 돌려준다.
    pub(super) fn wf_check_handoff(&self, caller: Option<&str>, target_id: &str) -> Result<(HandoffScope, Option<String>), ApiError> {
        let view = self.wf_handoff_view(caller, target_id)?;
        if !view.allowed {
            return Err(outside_run());
        }
        Ok((view.scope, view.mark))
    }

    /// 기다린 뒤 다시 확인한다. 속한 Run이 생겼거나 사라졌거나 달라졌으면(대상 조건보다 먼저) 409,
    /// 대상이 없어졌으면 409, 지금 범위의 대상 제한을 어기면 403.
    pub(super) fn wf_recheck_handoff(&self, caller: Option<&str>, target_id: &str, initial: &HandoffScope) -> Result<(), ApiError> {
        let view = self.wf_handoff_view(caller, target_id)?;
        if view.scope != *initial {
            return Err(ApiError::new(409, "기다리는 동안 워크플로가 바뀌어 보내지 않았어요. `context`를 다시 확인하세요"));
        }
        if !view.target_present {
            return Err(ApiError::new(409, "기다리는 동안 대상 세션이 없어져 보내지 않았어요"));
        }
        if !view.allowed {
            return Err(outside_run());
        }
        Ok(())
    }

    pub(super) fn wf_step(&self, caller: Option<&str>, no: usize, done: bool) -> Result<serde_json::Value, ApiError> {
        let row = self.wf_caller(caller)?;
        let dir = self.wf_dir()?;
        let now = wf_store::now_ms();
        // 구성원 Run이 있으면 그것, 없으면 묶음·단독 키 Run. 찾는 것부터 고치기까지 한 잠금 안에서 한다.
        let outcome = wf_store::with_runs(&dir, |runs| {
            let Some(i) = run_index(runs, row.group.as_deref(), &row.id) else {
                return Ok(None);
            };
            let run = &mut runs[i];
            // 묶음 구성이 바뀐 뒤 시작 때의 구성원이 아닌 세션은 진행을 고칠 수 없다.
            if !run.sessions.contains(&row.id) {
                return Ok(Some(Err(NOT_MEMBER.to_string())));
            }
            Ok(Some(apply_step(run, no, done, now)))
        })
        .map_err(|m| ApiError::new(500, m))?;
        let outcome = match outcome {
            None => return Err(ApiError::new(404, "이 세션에는 워크플로가 없어요")),
            Some(Err(m)) if m == NOT_MEMBER => return Err(ApiError::new(403, m)),
            Some(Err(m)) => return Err(ApiError::new(400, m)),
            Some(Ok(o)) => o,
        };
        self.host.runs_changed();
        if outcome.rejected {
            return Err(ApiError::new(409, outcome.message()));
        }
        let mut v = serde_json::to_value(&outcome).unwrap_or_default();
        v["ok"] = serde_json::json!(true);
        v["message"] = serde_json::json!(outcome.message());
        Ok(v)
    }

    pub(super) fn wf_guide(&self, caller: Option<&str>) -> Result<String, ApiError> {
        // 호출 세션이 없거나 Run이 없어도 정적 안내는 준다.
        let run = match (caller, self.host.data_dir()) {
            (Some(_), Some(dir)) => {
                let row = self.wf_caller(caller)?;
                // 구성원이 아니면 Run 요약을 주지 않는다(정적 안내만).
                self.wf_find(&dir, &row)?.filter(|r| r.sessions.contains(&row.id))
            }
            _ => None,
        };
        Ok(guide_text(run.as_ref()))
    }

    /// `lmuxctl context`: 호출 세션이 맡은 현재 단계의 지시만 준다(구성원이 아니면 거절).
    pub(super) fn wf_context(&self, caller: Option<&str>) -> Result<String, ApiError> {
        let row = self.wf_caller(caller)?;
        let dir = self.wf_dir()?;
        let run = self.wf_find(&dir, &row)?.ok_or_else(|| ApiError::new(404, "이 세션에는 워크플로가 없어요"))?;
        if !run.sessions.contains(&row.id) {
            return Err(ApiError::new(403, NOT_MEMBER));
        }
        Ok(context_text(&run, &row.id))
    }

    pub(super) fn wf_lessons(&self, caller: Option<&str>) -> Result<serde_json::Value, ApiError> {
        let row = self.wf_caller(caller)?;
        let dir = self.wf_dir()?;
        let run = self.wf_find(&dir, &row)?;
        let reply = |enabled: bool, note: Option<&str>, rules: Vec<String>| {
            serde_json::json!({"enabled": enabled, "note": note, "count": rules.len(), "rules": rules})
        };
        // Run이 없으면(묶음이 해체됐거나 워크플로 없이 시작한 세션) 전달 여부를 알 수 없다. 끈 설정이 풀리지 않게 규칙은 주지 않는다.
        let Some(run) = run else {
            return Ok(reply(false, Some("소속 워크플로가 없어 실수 기록 전달 여부를 확인할 수 없어요. 규칙은 전달하지 않아요"), Vec::new()));
        };
        if !run.sessions.contains(&row.id) {
            return Err(ApiError::new(403, NOT_MEMBER));
        }
        if !run.lessons_on {
            return Ok(reply(false, Some("이 묶음은 실수 기록 전달을 껐어요"), Vec::new()));
        }
        let Some(root) = vault::get_root(&dir) else {
            return Ok(reply(true, Some("보관함 경로가 지정돼 있지 않아요(홈 > 옵시디언. 워크플로를 꺼 뒀다면 설정에서 먼저 켜세요)"), Vec::new()));
        };
        // 프로젝트는 이름이 아니라 id로 찾는다. 못 찾으면 전달하지 않고, 이름이 겹치면 전체 범위 규칙만 준다.
        let projects: Vec<(String, String)> = self.host.projects().into_iter().map(|p| (p.id, p.name)).collect();
        let scope = match vault::delivery_scope(&projects, &row.project_id) {
            Ok(scope) => scope,
            Err(m) => return Ok(reply(false, Some(&format!("{m}. 규칙은 전달하지 않아요")), Vec::new())),
        };
        let lessons = vault::lessons_for_delivery(&dir, &root, scope.as_deref()).map_err(|m| ApiError::new(500, m))?;
        let note = scope.is_none().then_some("같은 이름의 프로젝트가 여럿이라 전체 범위 규칙만 보여 드려요");
        Ok(reply(true, note, lessons.iter().map(vault::rule_line).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::super::app_api::ProjectRow;
    use super::super::app_api::test_support::{Fake, FakeHost, IDLE_SCREEN, control};
    use super::*;
    use crate::workflow::{Edge, Node, Workflow};

    fn node(id: &str, agent: &str) -> Node {
        Node { id: id.into(), title: id.into(), agent: agent.into(), model: String::new(), account: String::new(), skills: vec![], readonly: false, prompt: String::new(), guide: String::new(), x: 0.0, y: 0.0 }
    }

    /// s1·s2는 묶음 g1의 시작 구성원, s3도 g1에 들어 있지만 Run의 구성원은 아니다.
    fn setup(lessons_on: bool) -> (tempfile::TempDir, FakeHost) {
        let d = tempfile::tempdir().unwrap();
        let wf = Workflow {
            id: "w".into(),
            name: "w".into(),
            env: "WSL".into(),
            max_rounds: 3,
            nodes: vec![node("a", "claude"), node("b", "codex")],
            edges: vec![Edge { from: "a".into(), to: "b".into(), is_loop: false }],
            imported: false,
        };
        wf_store::workflow_save(d.path(), wf.clone()).unwrap();
        wf_store::run_start(d.path(), "g:g1", &wf, "p1", vec!["s1".into(), "s2".into()], lessons_on).unwrap();
        let host = FakeHost::with(&[("s1", Fake::codex(IDLE_SCREEN)), ("s2", Fake::codex(IDLE_SCREEN)), ("s3", Fake::codex(IDLE_SCREEN))]);
        for id in ["s1", "s2", "s3"] {
            host.set(id, |f| f.group = Some("g1".into()));
        }
        host.0.lock().unwrap().data_dir = Some(d.path().to_path_buf());
        (d, host)
    }

    /// 승인된 규칙 둘(프로젝트 `lmux` 범위, 전체 범위)이 있는 보관함을 지정한다.
    fn approved_vault(d: &std::path::Path) {
        let root = d.join("vault");
        let base = root.join("AI작업법/실수기록");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("p.md"), "---\n범위: 프로젝트\n프로젝트: lmux\n하지 말 것: 프로젝트규칙\n---\n").unwrap();
        std::fs::write(base.join("g.md"), "---\n범위: 전체\n하지 말 것: 전체규칙\n---\n").unwrap();
        vault::set_root(d, &root.to_string_lossy()).unwrap();
        for n in ["p", "g"] {
            vault::approve_checked(d, &root, &format!("AI작업법/실수기록/{n}.md"), None).unwrap();
        }
    }

    fn rules(v: &serde_json::Value) -> Vec<String> {
        v["rules"].as_array().unwrap().iter().map(|r| r.as_str().unwrap().to_string()).collect()
    }

    #[test]
    fn only_start_members_may_report_steps_or_read_lessons() {
        let (d, host) = setup(true);
        approved_vault(d.path());
        let c = control(&host);
        assert!(c.wf_step(Some("s1"), 1, false).is_ok());
        assert_eq!(c.wf_step(Some("s3"), 1, true).unwrap_err().status, 403);
        assert_eq!(c.wf_lessons(Some("s3")).unwrap_err().status, 403);
        assert!(c.wf_guide(Some("s3")).unwrap().contains("워크플로가 없어요"), "구성원이 아니면 Run 요약 없음");
        assert!(c.wf_guide(Some("s1")).unwrap().contains("워크플로: w"));
        let after = wf_store::find_run(d.path(), "g:g1").unwrap().unwrap();
        assert_eq!(after.node_state["a"], "run", "구성원이 아닌 세션의 보고는 기록되지 않는다");
        assert_eq!(rules(&c.wf_lessons(Some("s2")).unwrap()).len(), 2);
    }

    #[test]
    fn the_guide_tells_workflow_members_to_hand_off_by_session_id() {
        let (_d, host) = setup(true);
        let c = control(&host);
        let hint = "lmuxctl handoff <세션 id> -";
        let member = c.wf_guide(Some("s1")).unwrap();
        assert!(member.contains(hint) && member.contains("lmuxctl context"), "{member}");
        for outside in [c.wf_guide(Some("s3")).unwrap(), c.wf_guide(None).unwrap()] {
            assert!(!outside.contains(hint) && outside.contains("lmuxctl handoff <codex|claude> -"), "{outside}");
        }
    }

    #[test]
    fn context_is_for_start_members_only_and_follows_progress() {
        let (_d, host) = setup(true);
        let c = control(&host);
        let s1 = c.wf_context(Some("s1")).unwrap();
        assert!(s1.contains("당신은 세션 [1]") && s1.contains("지금 할 단계: 1. a (claude)"), "{s1}");
        assert!(c.wf_context(Some("s2")).unwrap().contains("선행 단계 대기"));
        assert_eq!(c.wf_context(Some("s3")).unwrap_err().status, 403);
        assert_eq!(c.wf_context(None).unwrap_err().status, 400);
        c.wf_step(Some("s1"), 1, true).unwrap();
        assert!(c.wf_context(Some("s2")).unwrap().contains("지금 할 단계: 2. b (codex)"));
    }

    #[test]
    fn without_a_run_lessons_are_guidance_only_so_turning_them_off_cannot_be_bypassed() {
        let (d, host) = setup(false);
        approved_vault(d.path());
        let c = control(&host);
        let off = c.wf_lessons(Some("s1")).unwrap();
        assert_eq!((off["enabled"].as_bool(), rules(&off).len()), (Some(false), 0));
        // 묶음이 해체돼 Run이 사라진 뒤에도 규칙은 나오지 않는다
        wf_store::run_remove(d.path(), "g:g1").unwrap();
        let gone = c.wf_lessons(Some("s1")).unwrap();
        assert_eq!(rules(&gone).len(), 0);
        assert!(gone["note"].as_str().unwrap().contains("소속 워크플로가 없어"));
    }

    #[test]
    fn delivery_blocks_unknown_projects_and_limits_duplicate_names_to_global_rules() {
        let (d, host) = setup(true);
        approved_vault(d.path());
        let c = control(&host);
        assert_eq!(rules(&c.wf_lessons(Some("s1")).unwrap()).len(), 2, "프로젝트 하나뿐이면 둘 다");
        let row = |id: &str, name: &str| ProjectRow { id: id.into(), name: name.into(), path: String::new() };
        host.0.lock().unwrap().projects = Some(vec![row("p1", "lmux"), row("p9", "LMUX")]);
        let dup = c.wf_lessons(Some("s1")).unwrap();
        assert_eq!(rules(&dup), vec!["[전체] 전체규칙".to_string()], "{dup}");
        host.0.lock().unwrap().projects = Some(vec![row("p2", "other")]);
        let none = c.wf_lessons(Some("s1")).unwrap();
        assert_eq!((rules(&none).len(), none["enabled"].as_bool()), (0, Some(false)), "프로젝트를 못 찾으면 차단");
        host.0.lock().unwrap().projects = Some(vec![row("p1", "")]);
        assert_eq!(rules(&c.wf_lessons(Some("s1")).unwrap()).len(), 0, "빈 이름은 전체 조회가 아니다");
    }

    /// 묶음 밖 세션(5~8번째)도 구성원이면 context·step이 되고, handoff는 같은 Run 구성원에게만 간다.
    #[test]
    fn sessions_outside_the_group_are_found_by_membership_and_handoff_is_limited_to_the_run() {
        let (d, host) = setup(true);
        let wf = wf_store::workflow_list(d.path()).unwrap().remove(0);
        // 다른 Run(s8·s9)과, 묶음이 없는 구성원 s5를 가진 Run
        wf_store::run_start(d.path(), "g:g2", &wf, "p1", vec!["s5".into(), "s6".into()], true).unwrap();
        wf_store::run_start(d.path(), "s:s8", &wf, "p1", vec!["s8".into(), "s9".into()], true).unwrap();
        for id in ["s5", "s6", "s8", "s9"] {
            host.0.lock().unwrap().sessions.insert(id.to_string(), Fake::codex(IDLE_SCREEN));
        }
        let c = control(&host);
        assert!(c.wf_context(Some("s5")).unwrap().contains("지금 할 단계: 1."));
        assert!(c.wf_step(Some("s5"), 1, true).is_ok());
        assert_eq!(wf_store::find_run(d.path(), "g:g2").unwrap().unwrap().node_state["a"], "done");
        assert_eq!(wf_store::find_run(d.path(), "g:g1").unwrap().unwrap().node_state["a"], "run");
        // handoff: 같은 Run 구성원은 되고, 다른 Run·밖의 세션은 거절
        assert!(c.wf_check_handoff(Some("s5"), "s6").is_ok());
        assert_eq!(c.wf_check_handoff(Some("s5"), "s2").unwrap_err().status, 403);
        assert_eq!(c.wf_check_handoff(Some("s1"), "s6").unwrap_err().status, 403);
        assert!(c.wf_check_handoff(None, "s6").is_ok(), "호출 세션이 없으면(홈 전송) 검사하지 않는다");
    }

    /// s2가 두 Run(A: s1·s2, B: s2·s9)에 겹치면 최근 Run B가 유효하다. 보내는 쪽과 받는 쪽의 유효 Run이 같아야 handoff된다.
    #[test]
    fn handoff_requires_the_same_effective_run_for_sender_and_recipient() {
        let (d, host) = setup(true);
        let wf = wf_store::workflow_list(d.path()).unwrap().remove(0);
        wf_store::run_start(d.path(), "g:b", &wf, "p1", vec!["s2".into(), "s9".into()], true).unwrap();
        host.0.lock().unwrap().sessions.insert("s9".into(), Fake::codex(IDLE_SCREEN));
        // 시작 시각을 고정하고 B를 앞에 둔다(저장 순서가 아니라 started_at으로 골라야 한다).
        wf_store::with_runs(d.path(), |runs| {
            for r in runs.iter_mut() {
                r.started_at = if r.key == "g:b" { 20 } else { 10 };
            }
            runs.sort_by_key(|r| std::cmp::Reverse(r.started_at));
            Ok(())
        })
        .unwrap();
        let runs = wf_store::run_list(d.path(), |_| true, false).unwrap();
        let effective = |id: &str| run_index(&runs, Some("g1"), id).map(|i| runs[i].key.as_str());
        assert_eq!((effective("s1"), effective("s2"), effective("s9")), (Some("g:g1"), Some("g:b"), Some("g:b")));

        let c = control(&host);
        assert_eq!(c.wf_check_handoff(Some("s1"), "s2").unwrap_err().status, 403);
        assert!(c.wf_check_handoff(Some("s9"), "s2").is_ok());
        assert_eq!(c.wf_check_handoff(Some("s2"), "s1").unwrap_err().status, 403);
        assert_eq!(c.wf_check_handoff(Some("s1"), "s3").unwrap_err().status, 403, "s3은 어느 Run의 구성원도 아니다");
    }
}
