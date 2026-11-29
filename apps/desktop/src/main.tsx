import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { Ambient } from "./Ambient";
import "./styles/app.css";

// The floating Ambient Assistant window loads the same page with ?ambient=1.
const ambient = new URLSearchParams(location.search).has("ambient");

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {ambient ? <Ambient /> : <App />}
  </StrictMode>,
);
