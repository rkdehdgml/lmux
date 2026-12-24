import { type FormEvent, type ReactNode, useEffect, useId, useRef, useState } from "react";
import { CloseIcon } from "./icons";
import { useHeldFocus } from "./useHeldFocus";

type Props = {
  title: string;
  description?: ReactNode;
  submit: string;
  /** 닫는 단추의 글. `null`이면 두지 않는다(알리기만 하는 창). */
  cancel?: string | null;
  danger?: boolean;
  /** 큰 편집 창(노드 편집기 등). */
  wide?: boolean;
  /** 화면을 거의 꽉 채우는 창(워크플로 편집기). */
  full?: boolean;
  /** 오류를 던지면 창을 닫지 않고 보여 준다. */
  onSubmit: () => Promise<void>;
  onClose: () => void;
  /** 저장할 내용. 오류가 난 뒤 이 값이 바뀌면 지난 오류를 거둔다(글칸이 아닌 단추로 고치는 창에 쓴다. 글칸은 입력만 해도 거둔다). */
  subject?: unknown;
  children?: ReactNode;
};

/** 포커스 가두기와 Esc 닫기는 `<dialog>`가 처리한다. 처음 포커스는 `data-autofocus`로 정한다. */
export function Dialog(props: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<{ text: string; subject: unknown }>();
  const holdFocus = useHeldFocus(ref, failure);
  const error = failure && failure.subject === props.subject ? failure.text : undefined;

  useEffect(() => {
    const dialog = ref.current!;
    if (!dialog.open) dialog.showModal();
    // showModal은 첫 단추로 포커스를 옮기고 React의 autoFocus는 그 전에 실행된다.
    dialog.querySelector<HTMLElement>("[data-autofocus]")?.focus();
    return () => dialog.close();
  }, []);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    // 창 안에서 띄운 창(포털)의 제출은 React 트리를 따라 바깥 창까지 올라간다. 막지 않으면 바깥 창도 저장된다.
    event.stopPropagation();
    holdFocus();
    setBusy(true);
    setFailure(undefined);
    try {
      await props.onSubmit();
    } catch (e) {
      setFailure({ text: e instanceof Error ? e.message : String(e), subject: props.subject });
      setBusy(false);
    }
  };

  return (
    <dialog
      ref={ref}
      className={`dialog${props.wide ? " wide" : ""}${props.full ? " full" : ""}`}
      aria-labelledby={titleId}
      onCancel={(e) => {
        // 안에서 띄운 창의 Esc나 파일 고르기 취소도 여기까지 올라온다. 이 창의 것만 받는다.
        if (e.target !== e.currentTarget) return;
        e.preventDefault();
        if (!busy) props.onClose();
      }}
    >
      <form onSubmit={submit}>
        <div className="dialog-head">
          <div>
            <h2 id={titleId}>{props.title}</h2>
            {props.description && <p className="muted">{props.description}</p>}
          </div>
          <button
            type="button"
            className="btn ghost icon-btn"
            aria-label="닫기"
            onClick={props.onClose}
            disabled={busy}
          >
            <CloseIcon />
          </button>
        </div>
        {/* 저장하는 동안 고친 내용은 저장되지 않으므로 받지 않는다 */}
        {props.children && <div className="dialog-body" inert={busy} onInput={() => setFailure(undefined)}>{props.children}</div>}
        {error && (
          <div className="dialog-error" role="alert">
            {error}
          </div>
        )}
        <div className="dialog-foot">
          {props.cancel !== null && (
            <button type="button" className="btn" onClick={props.onClose} disabled={busy}>
              {props.cancel ?? "취소"}
            </button>
          )}
          <button type="submit" className={`btn ${props.danger ? "danger" : "primary"}`} disabled={busy}>
            {props.submit}
          </button>
        </div>
      </form>
    </dialog>
  );
}
