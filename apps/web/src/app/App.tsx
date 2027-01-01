import { Navigate, Route, Routes } from "react-router";

import { AboutPage } from "../features/about/AboutPage.tsx";
import { BuildPage } from "../features/build/BuildPage.tsx";
import { ComingLaterPage } from "../features/build/ComingLaterPage.tsx";
import { CalcsPage } from "../features/calcs/CalcsPage.tsx";
import { ConfigPage } from "../features/config/ConfigPage.tsx";
import { ImportPage } from "../features/import/ImportPage.tsx";
import { ItemsPage } from "../features/items/ItemsPage.tsx";
import { NewBuildFlow } from "../features/new-build/NewBuildFlow.tsx";
import { ScoreboardPage } from "../features/scoreboard/ScoreboardPage.tsx";
import { StartPage } from "../features/start/StartPage.tsx";
import { Shell } from "./Shell.tsx";
import { StatusBar } from "./StatusBar.tsx";

export function App() {
  return (
    <Shell status={<StatusBar />}>
      <Routes>
        <Route path="/" element={<StartPage />} />
        <Route path="/import" element={<ImportPage />} />
        <Route path="/new" element={<Navigate to="/new/class" replace />} />
        <Route path="/new/:step" element={<NewBuildFlow />} />
        <Route path="/b/:buildId/config" element={<ConfigPage />} />
        <Route path="/b/:buildId/items" element={<ItemsPage />} />
        <Route path="/b/:buildId/:section" element={<ComingLaterPage />} />
        <Route path="/about" element={<AboutPage />} />
        <Route path="/scoreboard" element={<ScoreboardPage />} />
        <Route path="/b/:buildId" element={<BuildPage />} />
        <Route path="/b/:buildId/calcs" element={<CalcsPage />} />
        <Route path="*" element={<Navigate to="/" replace />} />
      </Routes>
    </Shell>
  );
}
