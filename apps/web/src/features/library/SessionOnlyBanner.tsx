import { useLibraryStore } from "../../stores/library.tsx";
import { Banner } from "../../ui/Banner.tsx";

export function SessionOnlyBanner() {
  const storage = useLibraryStore((s) => s.storage);
  if (storage !== "session") return null;
  return (
    <Banner tone="info" title="This browser isn't letting us save builds">
      They&apos;ll be gone when you close the tab. Export the code to keep it.
    </Banner>
  );
}
