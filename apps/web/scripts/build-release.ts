import { writeRelease } from "./release.ts";

function required(name: string): string {
  const value = process.env[name];
  if (value === undefined || value === "") throw new Error(`${name} must be set`);
  return value;
}

const site = new URL(required("TC_SITE_URL"));
if (!site.pathname.endsWith("/")) site.pathname = `${site.pathname}/`;

const release = await writeRelease({
  dist: new URL("../dist/", import.meta.url),
  site,
  commit: required("TC_COMMIT"),
  fetchIndex: (url) => fetch(url, { cache: "no-store", signal: AbortSignal.timeout(30_000) }),
});
if (release.previous === null) {
  console.log(
    `::warning title=No previous release::${site.href}release.json was not found, so this deploy keeps no previous release`,
  );
}
const kept =
  release.previous === null
    ? "no previous release"
    : `${String(Object.keys(release.previous.files).length)} files of release ${release.previous.commit}`;
console.log(
  `release ${release.commit}: ${String(Object.keys(release.files).length)} versioned files, keeps ${kept}`,
);
