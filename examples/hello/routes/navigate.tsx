// navigate() from @nowaki-dev/runtime/navigation, called in an island (scripts/router-browser-test.mjs).
import NavButtons from "../islands/NavButtons.tsx";

export const title = "navigate() — Nowaki";

export default function Navigate() {
  return (
    <main>
      <h1 id="nav-page">navigate()</h1>
      <NavButtons />
    </main>
  );
}
