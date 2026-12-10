import { Route, Routes } from "react-router";

import { Shell } from "./Shell.tsx";

export function App() {
  return (
    <Shell>
      <Routes>
        <Route path="/" element={<h1 className="display-hero">Plan your build</h1>} />
      </Routes>
    </Shell>
  );
}
