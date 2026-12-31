import { QueryClientProvider } from "@tanstack/react-query";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./app";
import { client } from "./data";
import "./main.css";

document.documentElement.dataset.stage =
  localStorage.getItem("stage") ?? "dark";

// 일하는 동안 잠긴 단추는 초점을 잃는다. 다시 풀리면 돌려주어 누르던 자리에서 이어 간다.
let last: EventTarget | null = null;
document.addEventListener("focusin", (e) => {
  last = e.target;
});
new MutationObserver((changes) => {
  if (document.activeElement !== document.body) return;
  if (!(last instanceof HTMLElement) || last.matches(":disabled")) return;
  if (changes.some((c) => c.target === last))
    last.focus({ preventScroll: true });
}).observe(document.body, { attributeFilter: ["disabled"], subtree: true });

const root = document.getElementById("root");
if (!root) throw new Error("#root 요소가 없습니다");
createRoot(root).render(
  <StrictMode>
    <QueryClientProvider client={client}>
      <App />
    </QueryClientProvider>
  </StrictMode>,
);
