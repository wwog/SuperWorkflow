import { useApp } from "./context";
import { Security } from "../access/Security";
import { Ssh } from "../access/Ssh";
import { names } from "../applications/catalog";
import { Applications } from "../applications/Applications";
import { CommunicationTest } from "../cards/CommunicationTest";
import { SelfCheck } from "../runs/SelfCheck";
import { TaskDetails } from "../runs/TaskDetails";
import { Runs } from "../runs/Runs";
import { Archives } from "../runs/Archives";
import { Projects } from "../projects/Projects";
import { Binding } from "../applications/Binding";
import { WorkflowEditor } from "../workflow/WorkflowEditor";
import { NodeEditor } from "../workflow/NodeEditor";
import { Agents, Agent, Approvals } from "../runtime/Runtime";
export function Panel({ view, selected }) {
  const { toast, w } = useApp();
  if (view === "agents") return <Agents />;
  if (view === "agent") return <Agent key={selected} id={selected} />;
  if (view === "approvals") return <Approvals />;
  if (view === "settings") return <Security toast={toast} />;
  if (view === "ssh") return <Ssh />;
  if (view === "test") return <CommunicationTest />;
  if (view === "apps") return <Applications />;
  if (view === "check") return <SelfCheck />;
  if (view === "task") return <TaskDetails key={selected} id={selected} />;
  if (names[view]) return <Binding view={view} />;
  if (view === "runs")
    return w ? (
      <>
        <Runs />
        <Archives collapsible />
      </>
    ) : (
      <Archives />
    );
  if (view === "projects" || view === "project")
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
