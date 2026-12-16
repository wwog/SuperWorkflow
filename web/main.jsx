import { createRoot } from "react-dom/client";
import { App } from "./app/App";
import { Guard } from "./access/Guard";
import "@xyflow/react/dist/style.css";
import "./style.css";
createRoot(document.getElementById("root")).render(
  <Guard>
    <App />
  </Guard>,
);
