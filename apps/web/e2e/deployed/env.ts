function required(name: string): string {
  const value = process.env[name];
  if (value === undefined || value === "") throw new Error(`${name} must be set`);
  return value;
}

/**
 * The deployed site's base URL from `TC_DEPLOYED_URL`, with a trailing slash so relative paths
 * resolve under the base path. Throws when the variable is unset, empty or not a URL.
 */
export function deployedUrl(): string {
  return withTrailingSlash(required("TC_DEPLOYED_URL"));
}

function withTrailingSlash(value: string): string {
  const url = new URL(value);
  if (!url.pathname.endsWith("/")) url.pathname = `${url.pathname}/`;
  return url.href;
}

export function siteUrl(): string | undefined {
  const value = process.env.TC_SITE_URL;
  return value === undefined || value === "" ? undefined : withTrailingSlash(value);
}

/**
 * The first 8 hex digits of `TC_EXPECT_COMMIT`, the commit the deployed site must report on its
 * About page. Throws when the variable is unset, empty or not an 8- to 40-digit hex SHA.
 */
export function expectedCommit(): string {
  const commit = required("TC_EXPECT_COMMIT");
  if (!/^[0-9a-f]{8,40}$/.test(commit)) {
    throw new Error(`TC_EXPECT_COMMIT ${commit} is not a commit SHA`);
  }
  return commit.slice(0, 8);
}
