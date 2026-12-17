import { lazy, Suspense } from "react";
import { useApp } from "./context";
import { Security } from "../access/Security";
import { names } from "../applications/catalog";
import { Applications } from "../applications/Applications";
import { SelfCheck } from "../runs/SelfCheck";
import { Projects } from "../projects/Projects";
import { Binding } from "../applications/Binding";
import { WorkflowEditor } from "../workflow/WorkflowEditor";
import { NodeEditor } from "../workflow/NodeEditor";
import { Agents, Agent, Approvals } from "../runtime/Runtime";
const Ssh = lazy(() =>
  import("../access/Ssh").then((module) => ({ default: module.Ssh })),
);
export function Panel({ view, selected }) {
  const { toast } = useApp();
  if (view === "agents") return <Agents />;
  if (view === "agent") return <Agent key={selected} id={selected} />;
  if (view === "approvals") return <Approvals />;
  if (view === "settings")
    return <Security toast={toast} selected={selected} />;
  if (view === "ssh")
    return (
      <Suspense fallback={<p className="empty">正在加载 SSH…</p>}>
        <Ssh />
      </Suspense>
    );
  if (view === "apps") return <Applications />;
  if (view === "check") return <SelfCheck />;
  if (names[view]) return <Binding view={view} />;
  if (view === "projects")
    return (
      <Projects
        key={view + (selected?.source || selected?.key || "")}
        view={view}
        selected={selected}
      />
    );
  if (view === "edit")
    return <NodeEditor key={selected?.id} selected={selected} />;
  return <WorkflowEditor view={view} selected={selected} />;
}
