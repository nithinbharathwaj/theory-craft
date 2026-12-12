function required(name: string): string {
  const value = process.env[name];
  if (value === undefined || value === "") throw new Error(`${name} must be set`);
  return value;
}

export function deployedUrl(): string {
  const url = new URL(required("TC_DEPLOYED_URL"));
  if (!url.pathname.endsWith("/")) url.pathname = `${url.pathname}/`;
  return url.href;
}

export function expectedCommit(): string {
  const commit = required("TC_EXPECT_COMMIT");
  if (!/^[0-9a-f]{8,40}$/.test(commit)) {
    throw new Error(`TC_EXPECT_COMMIT ${commit} is not a commit SHA`);
  }
  return commit.slice(0, 8);
}
