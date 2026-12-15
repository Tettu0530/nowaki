import { useState } from "preact/hooks";
import { navigate } from "@nowaki-dev/runtime/navigation";

// navigate() from island code: a client navigation (push or replace), and a refused URL scheme.
export default function NavButtons() {
  const [error, setError] = useState("");
  const refused = () => {
    try {
      void navigate("javascript:alert(1)");
    } catch (err) {
      setError((err as Error).name);
    }
  };
  return (
    <p>
      <button id="nav-push" onClick={() => void navigate("/about")}>
        to /about
      </button>{" "}
      <button id="nav-replace" onClick={() => void navigate("/about", { replace: true })}>
        to /about (replace)
      </button>{" "}
      <button id="nav-js" onClick={refused}>
        javascript: URL
      </button>{" "}
      <output id="nav-error">{error}</output>
    </p>
  );
}
