import { Navigate, Route, Routes } from "react-router";

import { AboutPage } from "../features/about/AboutPage.tsx";
import { BuildPage } from "../features/build/BuildPage.tsx";
import { ImportPage } from "../features/import/ImportPage.tsx";
import { StartPage } from "../features/start/StartPage.tsx";
import { Shell } from "./Shell.tsx";
import { StatusBar } from "./StatusBar.tsx";

export function App() {
  return (
    <Shell status={<StatusBar />}>
      <Routes>
        <Route path="/" element={<StartPage />} />
        <Route path="/import" element={<ImportPage />} />
        <Route path="/about" element={<AboutPage />} />
        <Route path="/b/:buildId" element={<BuildPage />} />
        <Route path="*" element={<Navigate to="/" replace />} />
      </Routes>
    </Shell>
  );
}
