import { useEffect, useState } from "react";
import { ipc } from "../../lib/ipc";
import { useI18n } from "../../i18n/I18nContext";
import { ProgressRing } from "../ui/Production";

type Action = "install" | "repair" | "remove";
type Plan = Awaited<ReturnType<typeof ipc.remotionPlan>>;

export function RemotionRuntime({ installed, refresh }: {
  installed: boolean;
  refresh: () => Promise<void>;
}) {
  const vi = useI18n().lang === "vi";
  const [plan, setPlan] = useState<Plan>();
  const [pending, setPending] = useState<Action>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const report = (e: unknown) => setError(String((e as {message?:string})?.message ?? e));

  useEffect(() => {
    let disposed = false;
    let timer: number | undefined;
    async function check() {
      try {
        const next = await ipc.remotionPlan();
        if (disposed) return;
        setPlan(next);
        if (next.installing) timer = window.setTimeout(check, 1500);
        else if (timer) await refresh();
      } catch (e) { if (!disposed) report(e); }
    }
    void check();
    return () => { disposed = true; window.clearTimeout(timer); };
  }, [refresh]);

  async function apply(action: Action) {
    setBusy(true);
    setPending(undefined);
    setError("");
    try {
      await ipc.manageRemotion(action);
      setPlan(await ipc.remotionPlan());
      await refresh();
    } catch (e) { report(e); }
    finally { setBusy(false); }
  }

  const labels = vi
    ? {install:"Cài Remotion", repair:"Sửa cài đặt", remove:"Gỡ runtime"}
    : {install:"Install Remotion", repair:"Repair installation", remove:"Remove runtime"};
  const ready = plan?.node && plan.npm && plan.browser && plan.available >= 1024 ** 3;
  return <div className="runtime-actions">
    {plan && <>
      <div className="muted">Node.js {plan.node ? "✓" : "×"} · npm {plan.npm ? "✓" : "×"} · Chromium {plan.browser ? "✓" : "×"}</div>
      <div className="muted">
        {(plan.available / 1024 ** 3).toFixed(1)} GiB {vi ? "trống" : "free"}
        {typeof plan.sizeBytes === "number"
          ? ` · ${(plan.sizeBytes / (1024 * 1024)).toFixed(1)} MiB`
          : ""}
      </div>
      {busy || plan.installing ? <div className="row" role="status">
        <ProgressRing status="running" /> {vi ? "Đang xử lý" : "Working"}
        <button className="secondary" onClick={() => void ipc.cancelRemotionInstall().catch(report)}>{vi ? "Hủy" : "Cancel"}</button>
      </div> : pending ? <>
        {pending === "remove" ? <p>{vi ? "Chỉ gỡ runtime do FrameBridge cài. Giữ nguyên các dự án." : "Remove the FrameBridge-managed runtime and retain all projects."}</p> :
          <p>{vi ? "Tải từ" : "Download from"} registry.npmjs.org · @remotion/cli {plan.version} · React 19.2.4.
            {" "}{vi ? "Chưa rõ dung lượng tải. Cần trống ít nhất 1 GiB. Kiểm tra điều kiện giấy phép tại" : "Download size unknown. Requires 1 GiB free. Check licensing at"} www.remotion.dev/docs/license</p>}
        <div className="row">
          <button className="secondary" onClick={() => setPending(undefined)}>{vi ? "Quay lại" : "Back"}</button>
          <button className={pending === "remove" ? "danger" : "primary"} onClick={() => void apply(pending)}>{vi ? "Xác nhận" : "Confirm"}</button>
        </div>
      </> : <div className="row">
        {(!installed || plan.managed) && <button className="secondary" disabled={!ready}
          onClick={() => setPending(plan.managed ? "repair" : "install")}>{plan.managed ? labels.repair : labels.install}</button>}
        {plan.managed && <button className="secondary" onClick={() => setPending("remove")}>{labels.remove}</button>}
      </div>}
    </>}
    {error && <div role="alert">{error}</div>}
  </div>;
}
